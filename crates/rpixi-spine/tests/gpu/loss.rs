//! A new device must know the material and upload each atlas page again.

use rpixi_core::interface::Renderer;
use rpixi_render::wgpu::Backends;
use rpixi_spine::{Spine, SpineData};

use crate::{Stage, common, on_all_backends};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(module = "/tests/gpu/loss.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = loseAndRestore)]
    async fn lose_and_restore(canvas: &web_sys::OffscreenCanvas) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = nextTurn)]
    async fn next_turn();
}

async fn a_skeleton_survives_device_loss(backend: Backends) {
    #[cfg(target_arch = "wasm32")]
    let canvas = (backend == Backends::GL).then(|| web_sys::OffscreenCanvas::new(32, 40).unwrap());
    #[cfg(target_arch = "wasm32")]
    let screen = canvas
        .clone()
        .map(rpixi_render::gpu::Screen::OffscreenCanvas);
    #[cfg(not(target_arch = "wasm32"))]
    let screen = None;
    let mut stage = Stage::on(backend, screen).await;
    let pages = [
        stage.texture(64, 64, &[[255; 4]; 64 * 64]),
        stage.texture(32, 32, &[[0, 0, 0, 255]; 32 * 32]),
    ];
    let atlas = common::atlas().with_textures(pages.to_vec()).unwrap();
    let data = SpineData::from_json(common::SKELETON, &atlas).unwrap();
    let node = stage.scene.create_view(Spine::new(&data));
    stage.scene.add_child(stage.root, node).unwrap();
    stage.scene.set_position(node, (8.0, 32.0)).unwrap();
    let before = stage.capture(32, 40).await;
    // A black texel takes the dark color, so this also checks that the material is there.
    assert_eq!(before[32 * 32 + 8], [32.0, 64.0, 96.0, 255.0]);

    #[cfg(target_arch = "wasm32")]
    let screen = if let Some(canvas) = canvas {
        lose_and_restore(&canvas).await.unwrap();
        Some(rpixi_render::gpu::Screen::OffscreenCanvas(canvas))
    } else {
        stage.renderer.gpu().device().destroy();
        for _ in 0..200 {
            if stage.renderer.lost().is_some() {
                break;
            }
            next_turn().await;
        }
        None
    };
    #[cfg(not(target_arch = "wasm32"))]
    let screen = {
        let device = stage.renderer.gpu().device();
        device.destroy();
        _ = device.poll(rpixi_render::wgpu::PollType::wait_indefinitely());
        None
    };
    assert!(stage.renderer.lost().is_some());
    stage.renderer.reopen(screen).await.unwrap();
    assert!(stage.renderer.lost().is_none());
    assert_eq!(stage.capture(32, 40).await, before);
    assert_eq!(stage.renderer.stats().texture_uploads, 2);
    let live = stage.renderer.stats().live_textures;

    // The caller owns the atlas pages. Removing the node must leave them usable.
    stage.scene.destroy(node).unwrap();
    for page in pages {
        assert!(stage.scene.textures.contains(page));
        stage.scene.textures.destroy(page);
    }
    assert!(
        stage
            .capture(32, 40)
            .await
            .iter()
            .all(|pixel| *pixel == [0.0; 4])
    );
    assert!(stage.renderer.stats().live_textures + 2 <= live);
}

on_all_backends!(a_skeleton_survives_device_loss);

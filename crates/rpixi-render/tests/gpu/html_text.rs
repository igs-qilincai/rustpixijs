// Based on PixiJS v8.24.0 src/scene/text-html/__tests__/HTMLText.test.ts,
// src/scene/__tests__/{roundPixels,secondRenderer}.test.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi_core::interface::{CapturedImage, Renderer, TextureRegion};
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};
use rpixi_text::atlas::GlyphAtlas;
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::html_text::{
    HtmlText, default_auto_generate_mipmaps, set_default_auto_generate_mipmaps,
};
use rpixi_text::style::{FillStyle, TextAlign, TextStyle};

use crate::graphics::Play;
use crate::harness::*;
use crate::loss::Device;
#[cfg(target_arch = "wasm32")]
use crate::loss::restore;

fn fonts(play: &mut Play) {
    let mut fonts = FontLibrary::new();
    let file = include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestSans.ttf");
    fonts
        .add(file.to_vec(), &FontDescriptor::default())
        .unwrap();
    play.scene.resources.insert(fonts);
    play.scene.resources.insert(GlyphAtlas::new());
}

fn view(markup: &str) -> HtmlText {
    let style = TextStyle {
        font_family: vec!["Rpixi Test Sans".into()],
        font_size: 24.,
        fill: FillStyle::default(),
        ..TextStyle::default()
    };
    HtmlText::new(markup, style)
}

fn visible(image: &CapturedImage) -> bool {
    image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|rgba| rgba[3] > 128)
}

async fn renderer_rounding_overrides_the_view(backend: Backends) {
    for round_pixels in [false, true] {
        let opts = RendererOptions {
            round_pixels,
            ..options(backend)
        };
        let mut play = Play::with(WgpuRenderer::new(opts).await.unwrap());
        fonts(&mut play);
        let node = play.add(view("<b>R</b>ound"));
        play.scene.set_round_pixels(node, false).unwrap();
        play.scene.set_position(node, [6., 7.]).unwrap();
        let whole = play.capture().await;
        assert!(visible(&whole));
        play.scene.set_position(node, [6.3, 6.7]).unwrap();
        assert_eq!(whole.pixels == play.capture().await.pixels, round_pixels);
    }
}

async fn a_second_renderer_draws_the_same_view(backend: Backends) {
    let mut play = Play::new(backend).await;
    fonts(&mut play);
    play.add(view("<u>First</u><br><i>Next</i>"));
    let before = play.capture().await;
    assert!(visible(&before));
    play.renderer = open(backend).await;
    let after = play.capture().await;
    assert!(play.renderer.stats().texture_uploads > 0);
    assert!(before.pixels == after.pixels);
}

async fn mipmaps_contain_the_painted_text(backend: Backends) {
    let mut play = Play::new(backend).await;
    fonts(&mut play);
    let baseline = play.stats().await.live_textures;
    assert!(!default_auto_generate_mipmaps());
    for (default, override_) in [
        (false, None),
        (true, None),
        (false, Some(true)),
        (true, Some(false)),
    ] {
        set_default_auto_generate_mipmaps(default);
        let mut text = view("<u>R</u>");
        set_default_auto_generate_mipmaps(false);
        if let Some(value) = override_ {
            text = text.with_auto_generate_mipmaps(value);
        }
        let enabled = override_.unwrap_or(default);
        assert_eq!(text.auto_generate_mipmaps(), enabled);
        text.set_texture_style(NEAREST);
        let node = play.add(text);
        let shown = play.capture().await;
        assert!(visible(&shown));
        assert_eq!(play.renderer.stats().live_textures, baseline + 1);
        play.scene.set_position(node, [0.3, 0.3]).unwrap();
        assert!(
            shown.pixels == play.capture().await.pixels,
            "nearest sampling"
        );
        let library = &play.scene.textures;
        assert_eq!(library.len(), 1);
        let (id, source) = library.iter().next().unwrap();
        let d = source.descriptor();
        let texture = play.renderer.texture(library, id).unwrap();
        assert_eq!(texture.mip_level_count() > 1, enabled);
        if enabled {
            let region = TextureRegion {
                mip_level: 1,
                layer: 0,
                x: 0,
                y: 0,
                width: d.width / 2,
                height: d.height / 2,
            };
            let full = play
                .renderer
                .read_texture(library, id, None, TIMEOUT)
                .await
                .unwrap();
            let half = play
                .renderer
                .read_texture(library, id, Some(region), TIMEOUT)
                .await
                .unwrap();
            assert!(visible(&half));
            for y in 0..region.height {
                for x in 0..region.width {
                    let sum: u16 = [(0, 0), (0, 1), (1, 0), (1, 1)]
                        .map(|(dx, dy)| u16::from(pixel(&full, 2 * x + dx, 2 * y + dy)[3]))
                        .iter()
                        .sum();
                    let alpha = u16::from(pixel(&half, x, y)[3]);
                    assert!(
                        alpha.abs_diff((sum + 2) / 4) <= 2,
                        "pixel ({x},{y}) {alpha} vs {sum}/4"
                    );
                }
            }
        }
        play.renderer.resize(200., 200., 1.);
        play.scene.destroy(node).unwrap();
        for _ in 0..3 {
            assert_eq!(play.stats().await.draw_calls, 0);
        }
        assert_eq!(play.renderer.stats().live_textures, baseline);
    }
}

async fn padding_and_wrap_width_stay_out_of_bounds(backend: Backends) {
    let mut play = Play::new(backend).await;
    fonts(&mut play);
    let text = view("Test");
    assert_eq!(text.text(), "Test");
    let node = play.add(text);
    let measured = play.scene.local_bounds(node).unwrap();
    assert!(measured.max_x > 0. && measured.max_x < 100. && measured.max_y > 0.);
    let before = play.capture().await;
    assert!(visible(&before));
    for align in [TextAlign::Center, TextAlign::Right, TextAlign::Left] {
        let style = play.scene.view_mut::<HtmlText>(node).unwrap().style_mut();
        style.align = align;
        style.padding = 100.;
        style.word_wrap = true;
        style.word_wrap_width = 400.;
        assert_eq!(play.scene.local_bounds(node).unwrap(), measured);
        assert!(play.capture().await.pixels == before.pixels);
    }
}

async fn a_view_removed_after_upload_never_draws(backend: Backends) {
    let mut play = Play::new(backend).await;
    fonts(&mut play);
    let empty = play.capture().await;
    let baseline = play.renderer.stats().live_textures;
    let node = play.add(view("Gone").with_auto_generate_mipmaps(true));
    play.update();
    {
        let mut frame = play.scene.render_frame().unwrap();
        play.renderer.upload(&mut frame).unwrap();
    }
    assert!(play.renderer.stats().texture_uploads > 0);
    play.scene.destroy(node).unwrap();
    play.renderer.resize(100., 100., 2.);
    assert!(empty.pixels == play.capture().await.pixels);
    assert_eq!(play.renderer.stats().live_textures, baseline);
}

async fn distinct_pictures_survive_temporary_storage_reuse_and_loss(backend: Backends) {
    let device = Device::new();
    let opts = RendererOptions {
        screen: device.screen(),
        width: 4.,
        height: 4.,
        ..options(backend)
    };
    let mut play = Play::with(WgpuRenderer::new(opts).await.unwrap());
    fonts(&mut play);
    let red = play.add(view(r#"<span style="color:red">Red</span>"#));
    let first = play.capture().await;
    assert!(visible(&first));
    let blue = play.add(view(r#"<span style="color:blue">Blue</span>"#));
    play.scene.set_position(blue, [0., 40.]).unwrap();
    let both = play.capture().await;
    let top = 100 * 40 * 4;
    assert!(first.pixels[..top] == both.pixels[..top]);
    for (pixels, channel) in [(&both.pixels[..top], 0), (&both.pixels[top..], 2)] {
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[channel] > 240 && p[3] > 128)
        );
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[2 - channel] == 0)
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    device.lose(&play.renderer);
    #[cfg(target_arch = "wasm32")]
    restore(device.lose(&play.renderer).await).await;
    play.renderer.reopen(device.screen()).await.unwrap();
    assert!(play.capture().await.pixels == both.pixels);
    play.scene.destroy(red).unwrap();
    let last = play.capture().await;
    assert!(last.pixels[top..] == both.pixels[top..]);
    assert!(last.pixels[..top].iter().all(|c| *c == 0));
}

on_all_backends!(
    renderer_rounding_overrides_the_view,
    a_second_renderer_draws_the_same_view,
    a_view_removed_after_upload_never_draws,
    mipmaps_contain_the_painted_text,
    padding_and_wrap_width_stay_out_of_bounds,
    distinct_pictures_survive_temporary_storage_reuse_and_loss,
);

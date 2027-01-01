// Ported from PixiJS v8.24.0 examples/shared/setup.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::Context;
use rpixi::assets::{LoadedAssets, UnresolvedAsset};
use rpixi_core::interface::{Effects, FilterAntialias, FilterResolution, NodeId, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::{Scene, Sprite};
use rpixi_core::shapes::Rectangle;

use super::{DropShadowFilter, DustMotesFilter, DustMotesOptions};
use crate::demo::{DemoApp, DemoResult, Setup, report};

pub const ASSET_BASE: &str = "https://pixijs.com/assets/standard";
pub const DESIGN_W: f64 = 1280.;
pub const DESIGN_H: f64 = 720.;

/// Pass to `Demo::with_setup`. The gradient behind the canvas belongs to
/// the web page, so the canvas itself stays transparent.
pub const STANDARD_SETUP: Setup = Setup {
    background_alpha: 0.,
    antialias: true,
    ..Setup::DEFAULT
};

/// URL of an image such as `circle-blue-fill`.
pub fn get_asset_url(name: &str) -> String {
    let shape = name.split_once('-').map_or(name, |(prefix, _)| prefix);
    format!("{ASSET_BASE}/{shape}/{name}.png")
}

/// Load the common background and any other assets, then run the rest of
/// the demo in a centered coordinate system of 1280 by 720 logical units.
/// Use an empty array for `extra` if only the background is needed.
pub fn setup(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    extra: impl IntoIterator<Item = UnresolvedAsset>,
    ready: impl FnOnce(&mut Context<'_>, &DemoApp, LoadedAssets) -> DemoResult + 'static,
) -> DemoResult {
    let background =
        UnresolvedAsset::new(format!("{ASSET_BASE}/bg-3.png")).with_alias("background");
    let assets = std::iter::once(background).chain(extra);
    let loading = cx.app.assets.load_all(assets, Default::default());
    let app = demo.clone();
    demo.wait_for(cx, loading, move |cx, loaded| {
        let image: Texture = loaded.get("background")?;
        let mut sprite = Sprite::new(image);
        sprite.set_anchor(Point::splat(0.5));
        let node = cx.scene.create(sprite);
        cx.scene.set_scale(node, Point::splat(1.5))?;
        cx.scene
            .set_position(node, [(DESIGN_W * 0.5) as f32, (DESIGN_H * 0.5) as f32])?;
        scenery(cx.scene, node, Rc::clone(&app.now_ms))?;
        let stage = app.stage();
        cx.scene.add_child(stage, node)?;
        fit(cx.scene, stage, app.screen())?;
        cx.app
            .on_resize(move |cx| report(fit(cx.scene, stage, cx.app.screen())));
        ready(cx, &app, loaded)
    });
    Ok(())
}

fn fit(scene: &mut Scene, stage: NodeId, screen: Rectangle) -> DemoResult {
    let (w, h) = (f64::from(screen.width), f64::from(screen.height));
    let scale = (w / DESIGN_W).min(h / DESIGN_H);
    scene.set_scale(stage, Point::splat(scale as f32))?;
    scene.set_position(
        stage,
        [
            ((w - DESIGN_W * scale) * 0.5) as f32,
            ((h - DESIGN_H * scale) * 0.5) as f32,
        ],
    )?;
    Ok(())
}

fn scenery(scene: &mut Scene, node: NodeId, clock: Rc<dyn Fn() -> f64>) -> DemoResult {
    let dust = DustMotesFilter::new(DustMotesOptions {
        size: 0.006,
        ..Default::default()
    });
    let shadow = DropShadowFilter {
        blur: 4.,
        quality: 10,
        ..Default::default()
    };
    // Apply the defaults from setup.ts to this sprite only. The drop
    // shadow specifies its own fixed resolution of one.
    let mut dust_filter = dust.filter();
    dust_filter.resolution = FilterResolution::Inherit;
    dust_filter.antialias = FilterAntialias::On;
    let mut shadow_filter = shadow.filter();
    shadow_filter.antialias = FilterAntialias::On;
    scene.set_effects(
        node,
        Effects {
            filters: Some([dust_filter, shadow_filter].into()),
            ..Default::default()
        },
    )?;
    let start = clock();
    scene.set_on_render(
        node,
        Some(Box::new(move |_, _| {
            if let Err(error) = dust.set_time((clock() - start) / 1000.) {
                log::error!("{error}");
            }
        })),
    )?;
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::cell::Cell;

    use rpixi_core::interface::{CapturedImage, FilterProgram, ShaderResource, UniformValue};
    use rpixi_render::encode_png;

    use super::*;
    use crate::player::tests::{open, step};

    thread_local! {
        static READY: Cell<Option<NodeId>> = const { Cell::new(None) };
    }

    fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let png = encode_png(&CapturedImage {
            width: 1,
            height: 1,
            pixels: vec![255; 4],
        })
        .unwrap();
        cx.app
            .assets
            .add_file(&format!("{ASSET_BASE}/bg-3.png"), png.clone());
        cx.app
            .assets
            .add_file(&format!("{ASSET_BASE}/circle/circle-blue-fill.png"), png);
        let dot = UnresolvedAsset::new(get_asset_url("circle-blue-fill")).with_alias("dot");
        setup(cx, demo, [dot], |cx, demo, loaded| {
            let _: Texture = loaded.get("dot")?;
            assert!(cx.app.assets.has("dot"));
            assert!(cx.app.assets.has("background"));
            assert_eq!(cx.scene.children(demo.stage()).len(), 1);
            READY.set(Some(demo.stage()));
            Ok(())
        })
    }

    #[test]
    fn standard_stage_fits_both_axes_and_runs_on_the_demo_clock() {
        let mut player = open(start, 1, Vec::new());
        let stage = READY.take().expect("on ready");
        let group = {
            let mut cx = player.app().context();
            let node = cx.scene.children(stage)[0];
            assert_eq!(
                cx.scene.view::<Sprite>(node).unwrap().anchor(),
                Point::splat(0.5)
            );
            assert_eq!(cx.scene.position(node), Point::new(640., 360.));
            assert_eq!(cx.scene.scale(node), Point::splat(1.5));
            assert_eq!(cx.scene.scale(stage), Point::splat(0.625));
            assert_eq!(cx.scene.position(stage), Point::new(0., 75.));
            cx.resize(1600., 720., 2.);
            assert_eq!(cx.scene.scale(stage), Point::splat(1.));
            assert_eq!(cx.scene.position(stage), Point::new(160., 0.));

            let filters = cx.scene.effects(node).unwrap().filters.as_deref().unwrap();
            let [dust, shadow] = filters else {
                panic!("expected two filters")
            };
            assert_eq!(dust.antialias, FilterAntialias::On);
            assert_eq!(shadow.antialias, FilterAntialias::On);
            assert_eq!(dust.resolution, FilterResolution::Inherit);
            assert_eq!(shadow.resolution, FilterResolution::Fixed(1.));
            assert_eq!(shadow.padding, 52.);
            let FilterProgram::Shader(shader) = &dust.program else {
                panic!("missing dust shader")
            };
            let Some(ShaderResource::Uniforms(group)) = shader.get("dustMotesUniforms") else {
                panic!("missing dust uniforms")
            };
            group.clone()
        };
        assert_eq!(group.get("uCount"), Some(UniformValue::F32(60.)));
        assert_eq!(group.get("uSize"), Some(UniformValue::F32(0.006)));
        assert_eq!(group.get("uTime"), Some(UniformValue::F32(0.)));
        for frame in 1..=2 {
            step(&mut player, frame);
            assert_eq!(
                group.get("uTime"),
                Some(UniformValue::F32(frame as f32 / 60.))
            );
        }
    }
}

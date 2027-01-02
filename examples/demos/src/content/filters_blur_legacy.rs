// Recreated from the appearance and behavior of the pixijs-site filters_blur-legacy demo.

use std::f64::consts::TAU;

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::{LoadedAssets, UnresolvedAsset};
use rpixi_core::interface::{
    Effects, FilterAntialias, FilterResolution, NodeId, NodeKind, Texture,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::filter::{BlurFilter, BlurOptions};
use rpixi_text::text::Text;

use super::events_visible_changed::white;
use super::graphics_svg_export::caption;
use crate::common::{ASSET_BASE, Ease, Repeat, STANDARD_SETUP, Timing, get_asset_url, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("filters_blur-legacy", start).with_setup(STANDARD_SETUP);

pub(super) const SHAPES: [&str; 8] = [
    "star-purple-fill",
    "circle-blue-fill",
    "triangle-orange-fill",
    "pentagon-green-fill",
    "square-pink-fill",
    "star-blue-stroke",
    "circle-pink-stroke",
    "triangle-green-stroke",
];

pub(super) fn art() -> [UnresolvedAsset; 8] {
    SHAPES.map(|name| UnresolvedAsset::new(get_asset_url(name)).with_alias(name))
}

pub(super) fn centered(texture: impl Into<Texture>) -> Sprite {
    let mut sprite = Sprite::new(texture);
    sprite.set_anchor(Point::splat(0.5));
    sprite
}

fn panel(
    cx: &mut Context<'_>,
    stage: NodeId,
    loaded: &LoadedAssets,
    x: f32,
    blur: &BlurFilter,
) -> DemoResult {
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(stage, group)?;
    let mut shape = SHAPES.iter().cycle();
    for (count, radius, scale) in [(6, 55., 0.48), (10, 110., 0.39), (14, 165., 0.3)] {
        for index in 0..count {
            let angle = TAU * f64::from(index) / f64::from(count);
            let texture = loaded.get::<Texture>(shape.next().unwrap())?;
            let node = cx.scene.create(centered(texture));
            cx.scene.set_position(
                node,
                [
                    x + (radius * angle.cos()) as f32,
                    385. + (radius * angle.sin()) as f32,
                ],
            )?;
            cx.scene.set_scale(node, [scale; 2])?;
            cx.scene.add_child(group, node)?;
        }
    }
    let center = cx.scene.create(centered(loaded.get::<Texture>("ring")?));
    cx.scene.set_position(center, [x, 385.])?;
    cx.scene.set_scale(center, [0.66; 2])?;
    cx.scene.add_child(group, center)?;
    let mut filter = blur.filter();
    filter.resolution = FilterResolution::Inherit;
    filter.antialias = FilterAntialias::On;
    cx.scene.set_effects(
        group,
        Effects {
            filters: Some([filter].into()),
            ..Default::default()
        },
    )?;
    Ok(())
}

fn strength(elapsed: f64) -> f64 {
    let cycle = Timing {
        repeat: Repeat::Forever,
        yoyo: true,
        ..Timing::new(2.5)
    };
    Ease::Power2InOut.value(0., 30., cycle.at(elapsed).unwrap().progress)
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let ring = UnresolvedAsset::new(format!("{ASSET_BASE}/ring.png")).with_alias("ring");
    setup(
        cx,
        demo,
        art().into_iter().chain([ring]),
        |cx, app, loaded| {
            let stage = cx.scene.create(NodeKind::Container);
            cx.scene.set_position(stage, [100., 0.])?;
            cx.scene.add_child(app.stage(), stage)?;
            let legacy = BlurFilter::with_options(
                0.,
                BlurOptions {
                    legacy: true,
                    ..Default::default()
                },
            );
            let optimized = BlurFilter::new(0.);
            panel(cx, stage, &loaded, 270., &legacy)?;
            panel(cx, stage, &loaded, 810., &optimized)?;
            // This divider has an empty texture, so it draws no pixels.
            let divider = cx.scene.create(NodeKind::Container);
            cx.scene.add_child(stage, divider)?;
            let empty = cx.scene.create(Sprite::default());
            cx.scene.set_position(empty, [539., 0.])?;
            cx.scene.set_size(empty, [2., 720.])?;
            cx.scene.set_alpha(empty, 0.5)?;
            cx.scene.set_tint(empty, [0x33, 0x44, 0x55])?;
            cx.scene.add_child(divider, empty)?;
            for (x, label) in [(270., "Legacy"), (810., "Optimized")] {
                caption(cx, stage, [x, 135.], label, white(28., 700))?;
            }
            let value = caption(cx, stage, [540., 585.], "strength: 0.0", white(20., 400))?;
            let mut elapsed = 0.;
            app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
                elapsed += tick.delta_ms / 1000.;
                let amount = strength(elapsed);
                legacy.set_strength(amount as f32);
                optimized.set_strength(amount as f32);
                cx.scene
                    .view_mut::<Text>(value)
                    .ok_or("missing blur strength")?
                    .set_text(format!("strength: {amount:.1}"));
                Ok(())
            });
            Ok(())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blur_returns_to_zero_after_both_legs() {
        assert_eq!(strength(0.), 0.);
        assert_eq!(strength(2.5), 30.);
        assert_eq!(strength(5.), 0.);
        for t in [0.5, 1., 2.] {
            assert_eq!(strength(t), strength(5. - t));
        }
    }
}

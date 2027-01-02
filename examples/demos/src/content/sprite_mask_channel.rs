// Recreated from the appearance and behavior of the pixijs-site sprite_mask-channel demo.

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::LoadedAssets;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Mask, MaskChannel, NodeId, NodeKind, StrokeStyle, Texture, TextureId};
use rpixi_core::math::Point;
use rpixi_render::GenerateTextureOptions;

use super::filters_blur_legacy::{SHAPES, art, centered};
use super::graphics_svg_export::{caption, sono};
use crate::common::{Ease, Repeat, STANDARD_SETUP, Timing, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("sprite_mask-channel", start).with_setup(STANDARD_SETUP);

// The nominal radius also sets the outline around the texture preview.
// Keep the fractional geometry until generate_texture truncates the extent.
const RADIUS: f32 = 76.;
const PREVIEW_SCALE: f32 = 0.38;

fn texture(cx: &mut Context<'_>) -> Result<TextureId, Box<dyn std::error::Error>> {
    let g = Graphics::new();
    g.circle(0., 0., RADIUS * 0.82).fill(0x000000);
    g.star(0., 0., 6, RADIUS * 0.75, RADIUS * 0.38, 0.)
        .fill(0xdd2200);
    let node = cx.scene.create(g);
    let region = cx.scene.local_bounds(node)?.rectangle();
    let image = cx.generate_texture(
        node,
        &GenerateTextureOptions {
            resolution: Some(2.),
            ..GenerateTextureOptions::new(region)
        },
    )?;
    cx.scene.destroy(node)?;
    Ok(image)
}

fn card(
    cx: &mut Context<'_>,
    stage: NodeId,
    assets: &LoadedAssets,
    image: TextureId,
    channel: MaskChannel,
    x: f32,
) -> Result<NodeId, Box<dyn std::error::Error>> {
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(stage, group)?;
    let bg = Graphics::new();
    bg.circle(x, 362., 58.).fill(0x07121e);
    let bg = cx.scene.create(bg);
    cx.scene.add_child(group, bg)?;
    for (i, &name) in SHAPES.iter().enumerate() {
        let sprite = cx.scene.create(centered(assets.get::<Texture>(name)?));
        let a = std::f64::consts::TAU * i as f64 / SHAPES.len() as f64;
        let (radius, scale) = if i % 2 == 0 {
            (116., 0.72)
        } else {
            (74., 0.56)
        };
        cx.scene.set_position(
            sprite,
            [
                x + (radius * a.cos()) as f32,
                362. + (radius * a.sin()) as f32,
            ],
        )?;
        cx.scene.set_scale(sprite, Point::splat(scale))?;
        cx.scene.set_rotation(sprite, (a * 0.35) as f32)?;
        cx.scene.add_child(group, sprite)?;
    }
    caption(cx, group, [x, 354.], "MASK", sono(34., 700, 0xffffff))?;
    caption(
        cx,
        group,
        [x, 394.],
        "same mask sprite",
        sono(14., 600, 0xa7c8de),
    )?;
    let mask = cx.scene.create(centered(image));
    cx.scene.set_position(mask, [x, 362.])?;
    cx.scene.set_mask(
        group,
        Some(Mask {
            channel,
            ..Mask::new(mask)
        }),
    )?;
    Ok(mask)
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    setup(cx, demo, art(), |cx, app, assets| {
        let stage = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(app.stage(), stage)?;
        let image = texture(cx)?;
        caption(
            cx,
            stage,
            [355., 206.],
            "channel: 'red'",
            sono(20., 600, 0xffb9c8),
        )?;
        caption(
            cx,
            stage,
            [925., 206.],
            "channel: 'alpha'",
            sono(20., 600, 0xb1fff8),
        )?;
        let preview = cx.scene.create(centered(image));
        cx.scene.set_position(preview, [640., 362.])?;
        cx.scene.set_scale(preview, Point::splat(PREVIEW_SCALE))?;
        let outline = Graphics::new();
        outline
            .circle(640., 362., RADIUS * PREVIEW_SCALE + 6.)
            .stroke(StrokeStyle::new(1., 0x313d4e));
        let outline = cx.scene.create(outline);
        cx.scene.add_child(stage, outline)?;
        cx.scene.add_child(stage, preview)?;
        caption(
            cx,
            stage,
            [640., 414.],
            "mask texture",
            sono(12., 600, 0xcfd9e5),
        )?;
        let red = card(cx, stage, &assets, image, MaskChannel::Red, 355.)?;
        let alpha = card(cx, stage, &assets, image, MaskChannel::Alpha, 925.)?;
        caption(
            cx,
            stage,
            [355., 530.],
            "red channel reveals the star",
            sono(14., 600, 0xffcbd4),
        )?;
        caption(
            cx,
            stage,
            [925., 530.],
            "alpha channel reveals the full circle",
            sono(14., 600, 0xc2fff9),
        )?;
        cx.scene.add_child(stage, red)?;
        cx.scene.add_child(stage, alpha)?;

        let mut elapsed = 0.;
        app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            elapsed += tick.delta_ms / 1000.;
            let progress = slide(elapsed);
            let dx = (260. * progress - 130.) as f32;
            let y = 362. + (24. * (progress * std::f64::consts::TAU).sin()) as f32;
            for (mask, center) in [(red, 355.), (alpha, 925.)] {
                cx.scene.set_position(mask, [center + dx, y])?;
            }
            Ok(())
        });
        Ok(())
    })
}
fn slide(elapsed: f64) -> f64 {
    // One trip in each direction, then rest at the left until the next pass.
    let cycle = Timing {
        repeat: Repeat::Forever,
        repeat_delay: 0.45,
        ..Timing::new(2.7)
    };
    let trip = cycle.at(elapsed).unwrap().progress;
    Ease::SineInOut.value(0., 1., 2. * trip.min(1. - trip))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mask_pauses_after_returning_to_the_left() {
        assert_eq!(slide(1.35), 1.);
        assert_eq!(slide(2.7), 0.);
        assert_eq!(slide(3.), 0.);
        assert_eq!(slide(3.15 + 1.35), 1.);
    }
}

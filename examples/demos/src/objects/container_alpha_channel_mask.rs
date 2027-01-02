// Ported from PixiJS v8.24.0 examples/container_alpha-channel-mask.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    FillStyle, Mask, MaskChannel, NodeKind, StrokeStyle, Texture, TextureId,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::GenerateTextureOptions;
use rpixi_text::style::{TextAlign, TextStyle};
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("container_alpha-channel-mask", start).with_setup(Setup {
    background: "#0e0e2c",
    antialias: true,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx.app.assets.load("https://pixijs.com/assets/bg_grass.jpg");
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, photo| show(cx, &app, &photo));
    Ok(())
}

fn mask_graphics(radius: f32) -> Graphics {
    let shape = Graphics::new();
    // Only the star contributes red. Both the star and the blue rings contribute alpha.
    for i in (0..=24).rev() {
        let t = i as f32 / 24.0;
        let r = radius * (0.25 + 0.75 * t);
        shape
            .circle(0.0, 0.0, r)
            .fill(FillStyle::new(0x0055ee, 1.0 - t * t * 0.5));
    }
    shape.circle(0.0, 0.0, radius * 0.25).fill(0x0077cc);
    shape
        .star(0.0, 0.0, 6, radius * 0.75, radius * 0.38, 0.0)
        .fill(0xdd2200);
    shape
}

fn centered(texture: impl Into<Texture>) -> Sprite {
    let mut sprite = Sprite::new(texture);
    sprite.set_anchor(Point::splat(0.5));
    sprite
}

fn panel(
    cx: &mut Context<'_>,
    photo: &Texture,
    mask: TextureId,
    channel: MaskChannel,
    position: [f32; 2],
    size: f32,
) -> DemoResult {
    let stage = cx.app.stage();
    let card = Graphics::new();
    let side = size + 32.0;
    let edge = -side / 2.0;
    card.round_rect(edge, edge, side, side, 14.0)
        .fill(FillStyle::new(0x16163a, 0.9));
    card.round_rect(edge, edge, side, side, 14.0)
        .stroke(StrokeStyle::new(1.0, FillStyle::new(0x2a2a66, 0.6)));
    let card = cx.scene.create(card);
    let group = cx.scene.create(NodeKind::Container);
    let grass = cx.scene.create(centered(photo.clone()));
    cx.scene.set_size(grass, [size; 2])?;
    cx.scene.add_child(group, grass)?;
    let mask = cx.scene.create(centered(mask));
    for node in [card, group, mask] {
        cx.scene.set_position(node, position)?;
        cx.scene.add_child(stage, node)?;
    }
    cx.scene.set_mask(
        group,
        Some(Mask {
            channel,
            ..Mask::new(mask)
        }),
    )?;
    Ok(())
}

fn label(
    cx: &mut Context<'_>,
    text: &str,
    style: TextStyle,
    x: f32,
    y: f32,
    anchor_y: f32,
) -> DemoResult {
    let label = Text::new(text, style).with_anchor(Point::new(0.5, anchor_y));
    let label = cx.scene.create_view(label);
    cx.scene.set_position(label, [x, y])?;
    cx.scene.add_child(cx.app.stage(), label)?;
    Ok(())
}

fn style(size: f32) -> TextStyle {
    TextStyle {
        font_family: vec!["Arial".into(), "Helvetica".into(), "sans-serif".into()],
        font_size: size,
        fill: FillStyle::new("white", 1.0),
        ..TextStyle::default()
    }
}

fn show(cx: &mut Context<'_>, demo: &DemoApp, photo: &Texture) -> DemoResult {
    let screen = demo.screen();
    let size = (screen.width * 0.3).min(280.0);
    let radius = size * 0.48;
    let shape = cx.scene.create(mask_graphics(radius));
    let region = cx.scene.local_bounds(shape)?.rectangle();
    let mask = cx.generate_texture(shape, &GenerateTextureOptions::new(region))?;

    let center = screen.width / 2.0;
    let y = screen.height / 2.0 - 50.0;
    let top = y - size / 2.0;
    let title = TextStyle {
        font_weight: 700,
        letter_spacing: 1.0,
        ..style(28.0)
    };
    label(cx, "Alpha Channel Mask", title, center, top - 56.0, 1.0)?;
    label(
        cx,
        "Same mask texture, different channel reads",
        style(14.0),
        center,
        top - 32.0,
        1.0,
    )?;

    let offset = size / 2.0 + 30.0;
    let (left, right) = (center - offset, center + offset);
    panel(cx, photo, mask, MaskChannel::Red, [left, y], size)?;
    panel(cx, photo, mask, MaskChannel::Alpha, [right, y], size)?;
    let baseline = y + size / 2.0 + 32.0;
    let heading = TextStyle {
        font_weight: 700,
        align: TextAlign::Center,
        ..style(18.0)
    };
    let detail = TextStyle {
        align: TextAlign::Center,
        ..style(12.0)
    };
    for (x, name, description, result) in [
        (
            left,
            "channel: 'red'",
            "Reads the red component",
            "Star shape only (R > 0 there)",
        ),
        (
            right,
            "channel: 'alpha'",
            "Reads the alpha component",
            "Full circle (A > 0 everywhere)",
        ),
    ] {
        label(cx, name, heading.clone(), x, baseline, 0.0)?;
        label(cx, description, detail.clone(), x, baseline + 24.0, 0.0)?;
        label(cx, result, detail.clone(), x, baseline + 40.0, 0.0)?;
    }
    let preview_y = baseline + 20.0;
    let preview = cx.scene.create(centered(mask));
    cx.scene.set_scale(preview, [0.28; 2])?;
    let border = Graphics::new();
    border
        .circle(0.0, 0.0, radius * 0.28 + 3.0)
        .stroke(StrokeStyle::new(1.0, FillStyle::new(0x334466, 0.5)));
    let border = cx.scene.create(border);
    for node in [preview, border] {
        cx.scene.set_position(node, [center, preview_y])?;
        cx.scene.add_child(demo.stage(), node)?;
    }
    let caption = TextStyle {
        letter_spacing: 1.0,
        ..style(10.0)
    };
    label(
        cx,
        "mask texture",
        caption,
        center,
        preview_y + radius * 0.28 + 8.0,
        0.0,
    )
}

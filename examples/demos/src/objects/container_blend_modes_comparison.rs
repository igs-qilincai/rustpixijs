// Ported from PixiJS v8.24.0 examples/container_blend-modes_comparison.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::{BlendMode, NodeKind, Texture, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("container_blend-modes_comparison", start).with_setup(Setup {
    antialias: true,
    background: "white",
    ..Setup::DEFAULT
});

const PANDA: &str = "https://pixijs.com/assets/panda.png";
const GRADIENT: &str = "https://pixijs.com/assets/rainbow-gradient.png";
const CELL: f32 = 160.0;
const MODES: [(&str, BlendMode); 25] = [
    ("normal", BlendMode::Normal),
    ("add", BlendMode::Add),
    ("screen", BlendMode::Screen),
    ("darken", BlendMode::Darken),
    ("lighten", BlendMode::Lighten),
    ("color-dodge", BlendMode::ColorDodge),
    ("color-burn", BlendMode::ColorBurn),
    ("linear-burn", BlendMode::LinearBurn),
    ("linear-dodge", BlendMode::LinearDodge),
    ("linear-light", BlendMode::LinearLight),
    ("hard-light", BlendMode::HardLight),
    ("soft-light", BlendMode::SoftLight),
    ("pin-light", BlendMode::PinLight),
    ("difference", BlendMode::Difference),
    ("exclusion", BlendMode::Exclusion),
    ("overlay", BlendMode::Overlay),
    ("saturation", BlendMode::Saturation),
    ("color", BlendMode::Color),
    ("luminosity", BlendMode::Luminosity),
    // add-npm multiplies the source by alpha. This gradient is opaque.
    ("add-npm", BlendMode::Add),
    ("subtract", BlendMode::Subtract),
    ("divide", BlendMode::Divide),
    ("vivid-light", BlendMode::VividLight),
    ("hard-mix", BlendMode::HardMix),
    ("negation", BlendMode::Negation),
];

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let textures = cx
        .app
        .assets
        .load_all([PANDA, GRADIENT], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, textures, move |cx, textures| {
        let panda = textures.get(PANDA)?;
        let gradient = textures.get(GRADIENT)?;
        add_cells(cx, &app, &panda, &gradient)
    });
    Ok(())
}

fn add_cells(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    image: &Texture,
    gradient: &Texture,
) -> DemoResult {
    let white = cx
        .scene
        .textures
        .create(TextureDescriptor::new(1, 1), vec![255; 4])?;
    let mut pandas = Vec::with_capacity(MODES.len());
    for (index, (name, mode)) in MODES.into_iter().enumerate() {
        let cell = cx.scene.create(NodeKind::Container);
        let mut panda = Sprite::new(image.clone());
        panda.set_anchor(Point::splat(0.5));
        let panda = cx.scene.create(panda);
        cx.scene.set_position(panda, [CELL / 2.0; 2])?;
        cx.scene.set_size(panda, [100.0; 2])?;
        pandas.push(panda);

        let layer = cx.scene.create(Sprite::new(gradient.clone()));
        cx.scene.set_size(layer, [CELL; 2])?;
        cx.scene.set_blend(layer, mode)?;

        let style = TextStyle {
            font_size: 16.0,
            font_family: vec!["short-stack".into()],
            ..TextStyle::default()
        };
        // As in PixiJS, each label ends at its canvas boundary. Descenders
        // outside it would otherwise blend with the gradient in the next row.
        let mut label = Text::new(name, style);
        label.set_clip_to_canvas(true);
        let label = cx.scene.create_view(label);
        let size = cx.scene.size(label)?;
        let (x, y) = ((CELL - size.x) / 2.0, CELL - size.y);
        cx.scene.set_position(label, [x, y])?;
        let background = cx.scene.create(Sprite::new(white));
        cx.scene.set_position(background, [x - 2.0, y])?;
        cx.scene
            .set_size(background, [size.x + 4.0, size.y + 4.0])?;
        for node in [panda, layer, background, label] {
            cx.scene.add_child(cell, node)?;
        }
        cx.scene
            .set_position(cell, [(index % 5) as f32 * CELL, (index / 5) as f32 * CELL])?;
        cx.scene.add_child(demo.stage(), cell)?;
    }
    let mut rotation = 0.0_f64;
    demo.on_tick(cx, move |cx, _| {
        rotation += 0.01;
        for (index, &panda) in pandas.iter().enumerate() {
            let angle = if index % 2 == 0 { -rotation } else { rotation };
            cx.scene.set_rotation(panda, angle as f32)?;
        }
        Ok(())
    });
    Ok(())
}

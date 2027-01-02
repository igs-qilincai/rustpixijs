// Ported from PixiJS v8.24.0 examples/events_custom-hitarea.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{EventMode, FillStyle, HitArea, Mask, Texture};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Polygon;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("events_custom-hitarea", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let star = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/yellowstar.png");
    let app = demo.clone();
    demo.wait_for(cx, star, move |cx, texture| show(cx, &app, &texture));
    Ok(())
}

fn show(cx: &mut Context<'_>, demo: &DemoApp, texture: &Texture) -> DemoResult {
    let outline = Polygon::new([
        80., 0., 100., 50., 160., 55., 115., 95., 130., 150., 80., 120., 30., 150., 45., 95., 0.,
        55., 60., 50.,
    ]);
    let stage = demo.stage();
    let mut masks = Vec::new();
    for (x, polygon, masked) in [
        (250., true, false),
        (50., false, false),
        (450., false, true),
        (600., true, true),
    ] {
        let star = cx.scene.create(Sprite::new(texture.clone()));
        cx.scene.set_position(star, [x, 200.])?;
        cx.scene.set_cursor(star, "pointer")?;
        cx.scene.set_event_mode(star, EventMode::Static)?;
        if polygon {
            cx.scene
                .set_hit_area(star, Some(HitArea::Polygon(outline.clone())))?;
        }
        if masked {
            let area = Graphics::new();
            area.rect(x, 200., 75., 200.).fill(0xffffff);
            let mask = cx.scene.create(area);
            cx.scene.set_mask(star, Some(Mask::new(mask)))?;
            masks.push(mask);
        }
        for (event, shade) in [
            (EventType::PointerDown, 0x33),
            (EventType::PointerOver, 0x66),
            (EventType::PointerOut, 0xff),
        ] {
            demo.on_event(cx, star, event, move |cx, _| {
                cx.scene.set_tint(star, [shade; 3])?;
                Ok(())
            })?;
        }
        cx.scene.add_child(stage, star)?;
    }
    for mask in masks {
        cx.scene.add_child(stage, mask)?;
    }
    let style = TextStyle {
        fill: FillStyle::new(0xffffff, 1.),
        ..TextStyle::default()
    };
    for (text, x) in [
        ("Standard", 75.),
        ("Hit Area", 285.),
        ("Mask", 460.),
        ("Mask + Hit Area", 590.),
    ] {
        let label = cx.scene.create_view(Text::new(text, style.clone()));
        cx.scene.set_position(label, [x, 370.])?;
        cx.scene.add_child(stage, label)?;
    }
    Ok(())
}

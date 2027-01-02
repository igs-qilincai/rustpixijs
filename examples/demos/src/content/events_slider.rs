// Ported from PixiJS v8.24.0 examples/events_slider.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    EventMode, FillStyle, HitArea, NodeId, SamplerStyle, ScaleMode, Texture, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_text::style::{TextAlign, TextStyle};
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("events_slider", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

const WIDTH: f32 = 320.;

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    let screen = demo.screen();
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;

    let track = Graphics::new();
    track.rect(0., 0., WIDTH, 4.).fill(0x272d37);
    let slider = cx.scene.create(track);
    cx.scene
        .set_position(slider, [(screen.width - WIDTH) * 0.5, screen.height * 0.75])?;
    let marker = Graphics::new();
    marker.circle(0., 0., 8.).fill(0xffffff);
    let handle = cx.scene.create(marker);
    let y = cx.scene.height(slider)? * 0.5;
    cx.scene.set_position(handle, [WIDTH * 0.5, y])?;
    cx.scene.set_event_mode(handle, EventMode::Static)?;
    cx.scene.set_cursor(handle, "pointer")?;
    cx.scene.add_child(stage, slider)?;
    cx.scene.add_child(slider, handle)?;

    let image = cx
        .app
        .assets
        .load::<Texture>("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, texture| {
        let style = SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest);
        cx.scene.textures.set_style(texture.source(), style)?;
        let mut sprite = Sprite::new(texture);
        sprite.set_anchor(Point::splat(0.5));
        let bunny = cx.scene.create(sprite);
        cx.scene.set_scale(bunny, Point::splat(3.))?;
        cx.scene
            .set_position(bunny, [screen.width * 0.5, screen.height * 0.5])?;
        cx.scene.add_child(stage, bunny)?;

        let style = TextStyle {
            font_family: vec!["Roboto".into()],
            font_size: 20.,
            fill: FillStyle::new(0x272d37, 1.),
            align: TextAlign::Center,
            ..TextStyle::default()
        };
        let title = Text::new("Drag the handle to change the scale of bunny.", style)
            .with_anchor(Point::new(0.5, 0.));
        let title = cx.scene.create_view(title);
        cx.scene.set_round_pixels(title, true)?;
        cx.scene.set_position(title, [screen.width * 0.5, 40.])?;
        cx.scene.add_child(stage, title)?;
        listen(cx, &app, slider, handle, bunny)
    });
    Ok(())
}

fn listen(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    slider: NodeId,
    handle: NodeId,
    bunny: NodeId,
) -> DemoResult {
    let stage = demo.stage();
    let active = Rc::new(Cell::new(None));
    for kind in [EventType::PointerUp, EventType::PointerUpOutside] {
        let active = Rc::clone(&active);
        demo.on_event(cx, handle, kind, move |cx, _| {
            cx.scene.set_event_mode(stage, EventMode::Auto)?;
            if let Some(id) = active.take() {
                cx.scene.off(stage, id);
            }
            Ok(())
        })?;
    }
    let app = demo.clone();
    demo.on_event(cx, handle, EventType::PointerDown, move |cx, _| {
        cx.scene.set_event_mode(stage, EventMode::Static)?;
        let listener = app.on_event(cx, stage, EventType::PointerMove, move |cx, event| {
            let half = cx.scene.width(handle)? * 0.5;
            let local = cx.scene.to_local(slider, event.global, None)?;
            let x = local.x.clamp(half, WIDTH - half);
            let y = cx.scene.position(handle).y;
            cx.scene.set_position(handle, [x, y])?;
            let t = 2. * (f64::from(x) / f64::from(WIDTH) - 0.5);
            cx.scene
                .set_scale(bunny, Point::splat((3. * (1.1 + t)) as f32))?;
            Ok(())
        })?;
        if let Some(old) = active.replace(Some(listener)) {
            cx.scene.off(stage, old);
        }
        Ok(())
    })?;
    Ok(())
}

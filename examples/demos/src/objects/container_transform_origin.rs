// Ported from PixiJS v8.24.0 examples/container_transform_origin.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{NodeKind, StrokeStyle};
use rpixi_core::math::Point;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("container_transform_origin", start).with_setup(Setup {
    background: "white",
    antialias: true,
    ..Setup::DEFAULT
});

const CENTER: Point = Point::new(75., 50.);

#[cfg(target_arch = "wasm32")]
fn panel(demo: &DemoApp) -> Result<web_sys::Document, Box<dyn std::error::Error>> {
    let document = demo.document()?;
    let body = document.body().ok_or("missing page body")?;
    let html = r#"<div style="font-family:sans-serif;position:fixed;inset:20px 20px auto auto;border:solid 1px #ccc;padding:10px;background:white">
        <h3>Adjust Origin/Pivot</h3>
        <label><input id="modeToggle" type="checkbox" checked> Use Origin (unchecked = Pivot)</label><br><br>
        <label>X: <input id="originX" type="range" max="150" value="75" step="5" min="0"></label><br>
        <label>Y: <input id="originY" type="range" max="100" value="50" step="5" min="0"></label><br>
        <button id="resetOrigin">Reset</button>
    </div>"#;
    body.insert_adjacent_html("beforeend", html)
        .map_err(|e| format!("creating the controls: {e:?}"))?;
    Ok(document)
}

#[cfg(target_arch = "wasm32")]
fn reset_sliders(document: &web_sys::Document) -> DemoResult {
    use wasm_bindgen::JsCast;
    for (id, value) in [("originX", CENTER.x), ("originY", CENTER.y)] {
        let input = document
            .get_element_by_id(id)
            .and_then(|el| el.dyn_into::<web_sys::HtmlInputElement>().ok())
            .ok_or_else(|| format!("missing {id} slider"))?;
        input.set_value(&value.to_string());
    }
    Ok(())
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    let screen = demo.screen();
    let grid = Graphics::new();
    for x in (0..screen.width.ceil() as u32).step_by(50) {
        grid.move_to(x as f32, 0.).line_to(x as f32, screen.height);
    }
    for y in (0..screen.height.ceil() as u32).step_by(50) {
        grid.move_to(0., y as f32).line_to(screen.width, y as f32);
    }
    grid.stroke(StrokeStyle::new(1., 0xcccccc));
    let grid = cx.scene.create(grid);
    cx.scene.add_child(stage, grid)?;

    let group = cx.scene.create(NodeKind::Container);
    cx.scene.set_position(group, Point::splat(100.))?;
    cx.scene.set_origin(group, CENTER)?;
    cx.scene.add_child(stage, group)?;

    let rect = Graphics::new();
    rect.rect(0., 0., 150., 100.)
        .fill(0x3498db)
        .stroke(StrokeStyle::new(4., "black"));
    let rect = cx.scene.create(rect);
    cx.scene.add_child(group, rect)?;
    let cross = Graphics::new();
    cross
        .move_to(-10., 0.)
        .line_to(10., 0.)
        .move_to(0., -10.)
        .line_to(0., 10.)
        .stroke(StrokeStyle::new(4., 0xff0000));
    let cross = cx.scene.create(cross);
    cx.scene.set_position(cross, CENTER)?;
    cx.scene.add_child(group, cross)?;

    let pin = Graphics::new();
    pin.circle(0., 0., 8.)
        .fill("red")
        .circle(0., 0., 3.)
        .fill(0xffffff);
    let pin = cx.scene.create(pin);
    cx.scene.set_position(pin, Point::splat(100.))?;
    cx.scene.add_child(stage, pin)?;

    #[cfg(target_arch = "wasm32")]
    let document = panel(demo)?;
    let controls = Rc::new(Cell::new((CENTER, true)));
    let rotation = Rc::new(Cell::new(0.0_f64));
    for target in ["#originX", "#originY", "#modeToggle", "#resetOrigin"] {
        #[cfg(target_arch = "wasm32")]
        let document = document.clone();
        let controls = Rc::clone(&controls);
        let rotation = Rc::clone(&rotation);
        demo.on_control(target, move |cx, value| {
            let (mut point, mut use_origin) = controls.get();
            match target {
                "#originX" => point.x = value.parse()?,
                "#originY" => point.y = value.parse()?,
                "#modeToggle" => use_origin = !use_origin,
                _ => {
                    point = CENTER;
                    #[cfg(target_arch = "wasm32")]
                    reset_sliders(&document)?;
                }
            }
            controls.set((point, use_origin));
            rotation.set(0.);
            cx.scene.set_rotation(group, 0.)?;
            let (origin, pivot) = if use_origin {
                (point, Point::ZERO)
            } else {
                (Point::ZERO, point)
            };
            cx.scene.set_origin(group, origin)?;
            cx.scene.set_pivot(group, pivot)?;
            cx.scene.set_position(cross, point)?;
            Ok(())
        });
    }
    demo.on_tick(cx, move |cx, tick| {
        let next = rotation.get() + 0.01 * tick.delta_time;
        rotation.set(next);
        cx.scene.set_rotation(group, next as f32)?;
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::player::input::{InputEvent, InputKind};
    use crate::player::tests::{event, open, step};
    use rpixi_core::interface::NodeId;

    thread_local! {
        static GROUP:Cell<Option<NodeId>>=const{Cell::new(None)};
    }

    #[test]
    fn resetting_in_pivot_mode_centers_the_pivot_and_restarts_the_turn() {
        let control = |step, target: &str, value: Option<&str>| InputEvent {
            target: Some(target.into()),
            value: value.map(str::to_owned),
            ..event(
                step,
                if value.is_some() {
                    InputKind::Set
                } else {
                    InputKind::Click
                },
                None,
            )
        };
        let inputs = vec![
            control(61, "#originX", Some("0")),
            control(81, "#originY", Some("0")),
            control(101, "#modeToggle", None),
            control(131, "#resetOrigin", None),
        ];
        let mut player = open(
            |cx, demo| {
                start(cx, demo)?;
                GROUP.set(Some(cx.scene.children(demo.stage())[1]));
                Ok(())
            },
            1,
            inputs,
        );
        let group = GROUP.take().unwrap();
        for frame in 1..=160 {
            step(&mut player, frame);
            let cx = player.app().context();
            let (origin, pivot, since) = match frame {
                1..=60 => (CENTER, Point::ZERO, 0),
                61..=80 => (Point::new(0., 50.), Point::ZERO, 60),
                81..=100 => (Point::ZERO, Point::ZERO, 80),
                101..=130 => (Point::ZERO, Point::ZERO, 100),
                _ => (Point::ZERO, CENTER, 130),
            };
            assert_eq!(cx.scene.origin(group), origin);
            assert_eq!(cx.scene.pivot(group), pivot);
            let cross = cx.scene.children(group)[1];
            assert_eq!(
                cx.scene.position(cross),
                if frame <= 100 { origin } else { pivot }
            );
            assert!((cx.scene.rotation(group) - (frame - since) as f32 * 0.01).abs() < 1e-6);
        }
    }
}

// Ported from PixiJS v8.24.0 examples/events_custom-pointer.ts.

use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::assets::LoadOptions;
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::interface::{EventMode, NodeId, SceneError, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("events_custom-pointer", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const BACKGROUND: &str = "https://pixijs.com/assets/bg_button.jpg";
const UP: &str = "https://pixijs.com/assets/button.png";
const DOWN: &str = "https://pixijs.com/assets/button_down.png";
const OVER: &str = "https://pixijs.com/assets/button_over.png";

const DEFAULT_ICON: &str = "url('https://pixijs.com/assets/bunny.png'),auto";
const HOVER_ICON: &str = "url('https://pixijs.com/assets/bunny_saturated.png'),auto";

#[derive(Clone)]
struct Textures {
    up: Texture,
    down: Texture,
    over: Texture,
}

struct Button {
    place: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
}

const fn button(place: [f32; 2], scale: [f32; 2], rotation: f32) -> Button {
    Button {
        place,
        scale,
        rotation,
    }
}

const BUTTONS: [Button; 5] = [
    button([175.0, 75.0], [1.2, 1.2], 0.0),
    button([655.0, 75.0], [1.0, 1.0], 0.0),
    button([410.0, 325.0], [1.0, 1.0], TAU / 20.0),
    button([150.0, 465.0], [0.8, 0.8], 0.0),
    button([685.0, 445.0], [0.8, 1.2], PI),
];

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    set_cursors(cx);
    buttons(cx, demo, "hover")
}

pub(super) fn buttons(cx: &mut Context<'_>, demo: &DemoApp, cursor: &'static str) -> DemoResult {
    let files = [BACKGROUND, UP, DOWN, OVER];
    let loaded = cx.app.assets.load_all(files, LoadOptions::default());
    let app = demo.clone();
    demo.wait_for(cx, loaded, move |cx, loaded| {
        let screen = app.screen();
        let background = cx
            .scene
            .create(Sprite::new(loaded.get::<Texture>(BACKGROUND)?));
        cx.scene
            .set_size(background, [screen.width, screen.height])?;
        cx.scene.add_child(app.stage(), background)?;
        let textures = Textures {
            up: loaded.get(UP)?,
            down: loaded.get(DOWN)?,
            over: loaded.get(OVER)?,
        };
        add_buttons(cx, &app, &textures, cursor)
    });
    Ok(())
}

fn set_cursors(cx: &mut Context<'_>) {
    let styles = &mut cx.app.events.cursor_styles;
    styles.insert("default".into(), DEFAULT_ICON.into());
    styles.insert("hover".into(), HOVER_ICON.into());
}

fn add_buttons(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    textures: &Textures,
    cursor: &str,
) -> DemoResult {
    for button in &BUTTONS {
        let mut sprite = Sprite::new(textures.up.clone());
        sprite.set_anchor(Point::splat(0.5));
        let node = cx.scene.create(sprite);
        cx.scene.set_cursor(node, cursor)?;
        cx.scene.set_position(node, button.place)?;
        cx.scene.set_scale(node, button.scale)?;
        cx.scene.set_rotation(node, button.rotation)?;
        cx.scene.set_event_mode(node, EventMode::Static)?;
        listen(cx, demo, node, textures)?;
        cx.scene.add_child(demo.stage(), node)?;
    }
    Ok(())
}

fn listen(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    node: NodeId,
    textures: &Textures,
) -> Result<(), SceneError> {
    let (is_down, is_over) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let kinds = [
        EventType::PointerDown,
        EventType::PointerUp,
        EventType::PointerUpOutside,
        EventType::PointerOver,
        EventType::PointerOut,
    ];
    for kind in kinds {
        let (is_down, is_over) = (Rc::clone(&is_down), Rc::clone(&is_over));
        let textures = textures.clone();
        demo.on_event(cx, node, kind, move |cx, _| {
            match kind {
                EventType::PointerDown => is_down.set(true),
                EventType::PointerOver => is_over.set(true),
                EventType::PointerOut => is_over.set(false),
                _ => is_down.set(false),
            }
            let texture = match (is_down.get(), is_over.get()) {
                (true, _) => &textures.down,
                (false, true) => &textures.over,
                (false, false) => &textures.up,
            };
            if let Some(sprite) = cx.scene.view_mut::<Sprite>(node) {
                sprite.set_texture(texture.clone());
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rpixi::events::CursorStyle;
    use rpixi_core::interface::TextureDescriptor;

    use super::*;
    use crate::player::input::InputKind;
    use crate::player::tests::{event, open, step};

    /// Pictures do not show it.
    #[test]
    fn the_cursor_changes_over_buttons() {
        let start = |cx: &mut Context<'_>, demo: &DemoApp| {
            set_cursors(cx);
            let descriptor = TextureDescriptor::new(1, 1);
            let texture = Texture::from(cx.scene.textures.create(descriptor, vec![255; 4])?);
            let textures = Textures {
                up: texture.clone(),
                down: texture.clone(),
                over: texture,
            };
            add_buttons(cx, demo, &textures, "hover")
        };
        let input = vec![
            event(2, InputKind::Move, Some([400.0, 300.0])),
            event(3, InputKind::Move, Some([410.0, 325.0])),
            event(4, InputKind::Down, None),
            event(5, InputKind::Move, Some([500.0, 500.0])),
        ];
        for copies in [1, 4] {
            let mut player = open(start, copies, input.clone());
            let styles = [1, 2, 3, 4, 5].map(|number| {
                step(&mut player, number);
                let style = player.app().context().app.events.take_cursor_style();
                style.map(|style| match style {
                    CursorStyle::Css(style) => style,
                    _ => "not in CSS".to_owned(),
                })
            });
            let styles = styles.each_ref().map(Option::as_deref);
            let (default, hover) = (Some(DEFAULT_ICON), Some(HOVER_ICON));
            // The mouse does not change when it is pressed.
            assert_eq!(styles, [None, default, hover, None, default], "{copies}");
        }
    }
}

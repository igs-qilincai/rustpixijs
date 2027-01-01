//! Movements of the pointer over a grid of interactive nodes. `pixi.js` has the same with PixiJS, and in browsers
//! `input.js` moves the pointer for both.

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::interface::{EventMode, NodeId, RenderError, Texture, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use serde::Deserialize;

use crate::scene::{Content, Create, Error, Options, SIZE};

pub const CREATE: Option<Create> = Some(create);

const COLUMNS: usize = 125;

#[derive(Deserialize)]
struct Params {
    setup: Setup,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Setup {
    Flat,
    Hover,
    Global,
}

/// Shows where the pointer was last, and by its size how often a listener was called.
struct Marker {
    node: NodeId,
    place: Rc<Cell<Point>>,
    calls: Rc<Cell<u32>>,
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { setup } = options.params()?;
    let descriptor = TextureDescriptor::new(1, 1);
    let texture = Texture::from(cx.scene.textures.create(descriptor, vec![255; 4])?);
    let calls = Rc::new(Cell::new(0));
    let place = Rc::new(Cell::new(Point::default()));
    let count = {
        let calls = Rc::clone(&calls);
        move || calls.set(calls.get() + 1)
    };

    let rows = options.count.div_ceil(COLUMNS);
    let [width, height] = [SIZE[0] as usize / COLUMNS, SIZE[1] as usize / rows];
    for index in 0..options.count {
        let node = cx.scene.create(Sprite::new(texture.clone()));
        let [x, y] = [index % COLUMNS * width, index / COLUMNS * height];
        cx.scene.set_position(node, [x as f32, y as f32])?;
        cx.scene
            .set_scale(node, [width as f32 - 2.0, height as f32 - 2.0])?;
        cx.scene.set_tint(node, [64, (index * 5) as u8, 128])?;
        cx.scene.set_event_mode(node, EventMode::Static)?;
        cx.scene.add_child(stage, node)?;
        if setup == Setup::Hover {
            for (kind, alpha) in [(EventType::PointerOver, 0.5), (EventType::PointerOut, 1.0)] {
                let count = count.clone();
                cx.scene.on(node, kind, move |cx, _| {
                    count();
                    // Fails only if the node is gone.
                    _ = cx.scene.set_alpha(node, alpha);
                })?;
            }
        }
        if setup == Setup::Global {
            let count = count.clone();
            cx.scene
                .on(node, EventType::GlobalPointerMove, move |_, _| count())?;
        }
    }

    let marker = cx.scene.create(Sprite::new(texture));
    cx.scene.set_event_mode(marker, EventMode::None)?;
    cx.scene.add_child(stage, marker)?;
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    let moved = Rc::clone(&place);
    cx.scene
        .on(stage, EventType::PointerMove, move |_, event| {
            count();
            moved.set(event.global);
        })?;
    // The pointer is always over what was drawn last into the screen, also where there is none.
    match cx.render_stage() {
        Ok(()) | Err(RenderError::NoScreen) => {}
        Err(error) => return Err(error.into()),
    }
    Ok(Box::new(Marker {
        node: marker,
        place,
        calls,
    }))
}

impl Content for Marker {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        #[cfg(not(target_arch = "wasm32"))]
        move_pointer(cx, step);
        #[cfg(target_arch = "wasm32")]
        let _ = step;
        cx.scene.set_position(self.node, self.place.get())?;
        let size = 10 + self.calls.get() % 16;
        cx.scene.set_scale(self.node, [size as f32, size as f32])?;
        Ok(())
    }
}

/// The same as `input.js`, but without the events of a browser.
#[cfg(not(target_arch = "wasm32"))]
fn move_pointer(cx: &mut Context<'_>, step: u32) {
    use rpixi::events::FederatedEvent;

    const MOVES: u32 = 100;
    for index in 0..MOVES {
        let way = ((step - 1) * MOVES + index) * 7;
        let place = [way % SIZE[0], way / SIZE[0] * 67 % SIZE[1]];
        let [x, y] = place.map(|length| length as f32 + 0.5);
        let mut event = FederatedEvent::new(EventType::PointerMove);
        event.global = Point::new(x, y);
        event.client = event.global;
        event.button = -1;
        event.pointer.id = 1;
        cx.send_event(&event);
    }
}

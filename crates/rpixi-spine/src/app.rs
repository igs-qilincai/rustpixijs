// Follows the Spine Runtimes 4.3.17 spine-ts/spine-pixi-v8/src/Spine.ts, see LICENSE.

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::{Context, TickerId};
use rpixi_core::interface::NodeId;

use crate::{Spine, add_parsers, register};

/// Prepares an application: its assets can load skeletons, and its renderer can draw them with two colors. Call it once.
pub fn install(cx: &mut Context<'_>) {
    add_parsers(&cx.app.assets);
    if let Some(renderer) = cx.app.wgpu() {
        register(renderer.extensions());
    }
}

/// Calls [`Spine::update`] with the time of every frame, for as long as the node has a skeleton. To stop earlier, remove the
/// callback from the ticker.
pub fn auto_update(cx: &mut Context<'_>, node: NodeId) -> TickerId {
    let own_id = Rc::new(Cell::new(None));
    let id = cx.app.ticker.add({
        let own_id = Rc::clone(&own_id);
        move |cx, tick| {
            if let Some(spine) = cx.scene.view_mut::<Spine>(node) {
                spine.update((tick.delta_ms / 1000.0) as f32);
            } else if let Some(id) = own_id.get() {
                cx.app.ticker.remove(id);
            }
        }
    });
    own_id.set(Some(id));
    id
}

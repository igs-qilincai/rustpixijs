//! Handlers that do anything at any time. Nothing may panic, no listener may get lost, and events still arrive.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::{
    EventType, FederatedEvent, ListenerId, ListenerOptions, PointerKind, SceneEvents,
};
use rpixi_core::interface::{EventMode, NodeId, NodeKind};
use rpixi_core::math::Point;

use super::{container, rect};
use crate::support::Stand;

const INPUTS: [EventType; 9] = [
    EventType::PointerDown,
    EventType::PointerMove,
    EventType::PointerMove,
    EventType::PointerUp,
    EventType::PointerUpOutside,
    EventType::PointerOver,
    EventType::PointerOut,
    EventType::Wheel,
    EventType::ContextMenu,
];
const HEARD: [EventType; 14] = [
    EventType::PointerDown,
    EventType::PointerMove,
    EventType::PointerUp,
    EventType::PointerUpOutside,
    EventType::PointerOver,
    EventType::PointerOut,
    EventType::PointerEnter,
    EventType::PointerLeave,
    EventType::PointerTap,
    EventType::Click,
    EventType::MouseMove,
    EventType::GlobalPointerMove,
    EventType::Wheel,
    EventType::ContextMenu,
];

struct Installed {
    node: NodeId,
    id: ListenerId,
    once: bool,
    runs: u32,
    is_removed: bool,
}

#[derive(Default)]
struct World {
    seed: Cell<u64>,
    nodes: RefCell<Vec<NodeId>>,
    installed: RefCell<Vec<Installed>>,
    depth: Cell<u32>,
    calls: Cell<u32>,
}

impl World {
    fn below(&self, end: usize) -> usize {
        let mut seed = self.seed.get();
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        self.seed.set(seed);
        (seed >> 16) as usize % end
    }

    fn node(&self) -> NodeId {
        let nodes = self.nodes.borrow();
        nodes[self.below(nodes.len())]
    }

    fn input(&self, kind: EventType) -> FederatedEvent {
        let mut event = FederatedEvent::new(kind);
        event.global = Point::new(self.below(100) as f32 + 0.5, self.below(100) as f32 + 0.5);
        event.pointer.id = self.below(3) as i32;
        event.pointer.kind =
            [PointerKind::Mouse, PointerKind::Pen, PointerKind::Touch][event.pointer.id as usize];
        event.button = self.below(3) as i16;
        event
    }
}

fn listen(cx: &mut Context<'_>, world: &Rc<World>, node: NodeId) {
    let kind = HEARD[world.below(HEARD.len())];
    let options = ListenerOptions {
        capture: world.below(3) == 0,
        once: world.below(5) == 0,
    };
    let index = world.installed.borrow().len();
    let this = Rc::clone(world);
    let handler =
        move |cx: &mut Context<'_>, event: &mut FederatedEvent| act(cx, &this, index, event);
    let Ok(id) = cx.scene.on_with(node, kind, options, handler) else {
        assert!(!cx.scene.contains(node));
        return;
    };
    world.installed.borrow_mut().push(Installed {
        node,
        id,
        once: options.once,
        runs: 0,
        is_removed: false,
    });
}

fn act(cx: &mut Context<'_>, world: &Rc<World>, index: usize, event: &mut FederatedEvent) {
    {
        let mut installed = world.installed.borrow_mut();
        let own = &mut installed[index];
        assert!(!own.is_removed, "a removed listener runs");
        own.runs += 1;
        assert!(!own.once || own.runs == 1, "runs again");
        own.is_removed = own.once;
        assert!(cx.scene.contains(own.node));
    }
    world.calls.set(world.calls.get() + 1);
    if world.depth.get() > 3 || world.calls.get() > 3000 {
        return;
    }
    world.depth.set(world.depth.get() + 1);
    let boundary = cx.app.events.boundary();
    match world.below(40) {
        0 | 1 => {
            let input = world.input(INPUTS[world.below(INPUTS.len())]);
            boundary.map_event(cx, &input);
        }
        2 => {
            let mut sent = world.input(HEARD[world.below(HEARD.len())]);
            sent.target = Some(world.node());
            boundary.dispatch_event(cx, &mut sent);
        }
        3 => boundary.dispatch_event(cx, event),
        4 => _ = cx.scene.destroy(world.node()),
        5 => _ = cx.scene.destroy_keeping_children(world.node()),
        6 if world.below(6) == 0 => _ = cx.scene.destroy(cx.app.stage()),
        7 => _ = cx.render_stage(),
        8 => {
            let node = world.node();
            _ = cx.render(node, &cx.app.screen_options());
        }
        9..=12 => listen(cx, world, world.node()),
        13..=16 => {
            let other = if world.below(2) == 0 {
                index
            } else {
                world.below(world.installed.borrow().len())
            };
            let (node, id, was_removed) = {
                let installed = world.installed.borrow();
                (
                    installed[other].node,
                    installed[other].id,
                    installed[other].is_removed,
                )
            };
            let is_there = cx.scene.contains(node) && !was_removed;
            let was_there = cx.scene.off(node, id);
            // What is left of deleted nodes does not matter.
            assert!(was_there == is_there || !cx.scene.contains(node), "off");
            world.installed.borrow_mut()[other].is_removed = true;
        }
        17 => _ = cx.scene.detach(world.node()),
        18 | 19 => _ = cx.scene.add_child(world.node(), world.node()),
        20 => {
            let stage = cx.scene.create(NodeKind::Container);
            cx.app.set_stage(stage);
            for _ in 0..3 {
                _ = cx.scene.add_child(stage, world.node());
            }
            world.nodes.borrow_mut().push(stage);
        }
        21 => boundary.set_root(Some(world.node())),
        22 => {
            _ = cx.scene.set_event_mode(
                world.node(),
                [EventMode::None, EventMode::Static, EventMode::Dynamic][world.below(3)],
            )
        }
        23 => event.stop_propagation(),
        24 => {
            let node = cx.scene.create(NodeKind::Container);
            _ = cx.scene.add_child(world.node(), node);
            world.nodes.borrow_mut().push(node);
            listen(cx, world, node);
        }
        25 => cx
            .scene
            .set_visible(world.node(), world.below(3) != 0)
            .unwrap_or(()),
        26 => event.target = Some(world.node()),
        27 => event.path.clear(),
        _ => {}
    }
    world.depth.set(world.depth.get() - 1);
}

#[test]
fn handlers_can_do_anything() {
    let cases = std::env::var("RPIXI_CHAOS").map_or(200, |count| count.parse().unwrap());
    let mut total = 0;
    for case in 0..cases {
        let world = Rc::new(World::default());
        world
            .seed
            .set(0x9e37_79b9_7f4a_7c15 ^ (case + 1_u64).wrapping_mul(0xbf58_476d_1ce4_e5b9));
        let mut stand = Stand::new();
        let clock = stand.clock.clone();
        stand.app.with(|cx| {
            let stage = cx.app.stage();
            cx.scene.set_event_mode(stage, EventMode::Static).unwrap();
            world.nodes.borrow_mut().push(stage);
            for _ in 0..12 {
                let parent = world.node();
                let node = if world.below(4) == 0 {
                    container(cx, parent)
                } else {
                    let at = [world.below(50) as f32, world.below(50) as f32, 40.0, 40.0];
                    rect(cx, parent, at)
                };
                cx.scene
                    .set_event_mode(
                        node,
                        [
                            EventMode::Static,
                            EventMode::Static,
                            EventMode::Dynamic,
                            EventMode::Auto,
                        ][world.below(4)],
                    )
                    .unwrap();
                world.nodes.borrow_mut().push(node);
            }
            for _ in 0..60 {
                listen(cx, &world, world.node());
            }
        });
        for _ in 0..40 {
            clock.advance(50.0);
            if world.below(6) == 0 {
                _ = stand.app.frame();
            }
            stand.app.with(|cx| {
                let input = world.input(INPUTS[world.below(INPUTS.len())]);
                let boundary = cx.app.events.boundary();
                if boundary.root().is_none_or(|root| !cx.scene.contains(root)) {
                    boundary.set_root(Some(cx.app.stage()));
                }
                boundary.map_event(cx, &input);
                assert_eq!(world.depth.get(), 0);
            });
        }
        // Every listener is still there, or was removed.
        stand.app.with(|cx| {
            for own in world.installed.borrow().iter() {
                if !cx.scene.contains(own.node) {
                    continue;
                }
                assert_eq!(
                    cx.scene.off(own.node, own.id),
                    !own.is_removed,
                    "case {case} once {} runs {} removed {}",
                    own.once,
                    own.runs,
                    own.is_removed
                );
            }
        });
        total += world.calls.get();
    }
    println!("{total} calls");
    assert!(total > 1000);
}

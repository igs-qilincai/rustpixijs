//! Input on its way through the scene, and where it comes from.

mod boundary;
#[cfg(not(target_arch = "wasm32"))]
mod chaos;
mod conformance;
mod desk;
mod speed;
mod system;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(not(target_arch = "wasm32"))]
mod window;

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::{EventType, FederatedEvent, ListenerId, ListenerOptions, SceneEvents};
use rpixi_core::graphics::GraphicsContext;
use rpixi_core::interface::{EventMode, NodeId, NodeKind};
use rpixi_core::math::Point;

pub const CAPTURE: ListenerOptions = ListenerOptions {
    capture: true,
    once: false,
};
pub const ONCE: ListenerOptions = ListenerOptions {
    capture: false,
    once: true,
};

/// A rectangle that is not interactive yet.
pub fn rect(cx: &mut Context<'_>, parent: NodeId, [x, y, width, height]: [f32; 4]) -> NodeId {
    let shape = GraphicsContext::new();
    shape.rect(x, y, width, height).fill(0xffffff);
    let node = cx.scene.create(NodeKind::Graphics(shape.into()));
    cx.scene.add_child(parent, node).unwrap();
    node
}

pub fn container(cx: &mut Context<'_>, parent: NodeId) -> NodeId {
    let node = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(parent, node).unwrap();
    node
}

pub fn set_modes<const N: usize>(cx: &mut Context<'_>, mode: EventMode, nodes: [NodeId; N]) {
    for node in nodes {
        cx.scene.set_event_mode(node, mode).unwrap();
    }
}

pub fn input(kind: EventType, x: f32, y: f32) -> FederatedEvent {
    let mut event = FederatedEvent::new(kind);
    event.global = Point::new(x, y);
    event.client = event.global;
    event.pointer.id = 1;
    event
}

/// How often something has happened.
#[derive(Clone, Default)]
pub struct Count(Rc<Cell<u32>>);

impl Count {
    pub fn get(&self) -> u32 {
        self.0.get()
    }

    pub fn add(&self) {
        self.0.set(self.0.get() + 1);
    }

    /// Counts the events of a node.
    pub fn on(&self, cx: &mut Context<'_>, node: NodeId, kind: EventType) -> ListenerId {
        self.on_with(cx, node, kind, ListenerOptions::default())
    }

    pub fn on_with(
        &self,
        cx: &mut Context<'_>,
        node: NodeId,
        kind: EventType,
        options: ListenerOptions,
    ) -> ListenerId {
        let count = self.clone();
        let listener = move |_: &mut Context<'_>, _: &mut FederatedEvent| count.add();
        cx.scene.on_with(node, kind, options, listener).unwrap()
    }
}

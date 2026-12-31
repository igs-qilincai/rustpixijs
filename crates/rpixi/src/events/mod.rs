//! Pointer and wheel event propagation through the scene.
//!
//! So far only the types and the rules for calling handlers. Hit testing decides which node is the target, and
//! the event boundary will take events along the path.

mod event;
mod listeners;

pub use event::{
    Cursor, EventPhase, EventType, FederatedEvent, Modifiers, PointerData, PointerKind, WheelData,
    WheelMode,
};
pub use listeners::{
    EventHandler, EventListeners, ListenerId, ListenerOptions, SceneEvents, notify_listeners,
};

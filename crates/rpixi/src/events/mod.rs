//! Input of pointers and the wheel on its way through the scene.
//!
//! [`SceneEvents`] adds listeners to nodes. What the platform reports goes to
//! [`Context::send_event`](crate::app::Context::send_event), where the [`EventBoundary`] finds the node under the
//! pointer and sends it everything that PixiJS would. The [`EventSystem`] of the application has the settings.

mod boundary;
mod cursor;
mod event;
mod listeners;
mod system;

pub use boundary::EventBoundary;
pub use cursor::{Cursor, CursorCallback, CursorStyle};
pub use event::{
    EventPhase, EventType, FederatedEvent, Modifiers, PointerData, PointerKind, WheelData,
    WheelMode,
};
pub use listeners::{
    EventHandler, EventListeners, ListenerId, ListenerOptions, SceneEvents, notify_listeners,
};
pub use system::{EventFeatures, EventSystem};

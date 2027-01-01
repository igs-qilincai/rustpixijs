//! Ported from PixiJS v8.24.0 src/events/EventSystem.ts and EventTicker.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;
use std::rc::Rc;

use super::{Cursor, CursorStyle, EventBoundary, EventType, FederatedEvent, PointerKind};
use crate::app::{Context, Tick};

/// Which input an application reacts to, like `eventFeatures` of PixiJS. All are on at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventFeatures {
    /// Movements, and everything that follows from them, such as `pointerover`.
    pub moves: bool,
    /// `globalpointermove`, `globalmousemove` and `globaltouchmove`.
    pub global_moves: bool,
    /// Pressing and releasing, entering and leaving the canvas, and `contextmenu`.
    pub clicks: bool,
    pub wheel: bool,
}

impl Default for EventFeatures {
    fn default() -> Self {
        Self {
            moves: true,
            global_moves: true,
            clicks: true,
            wheel: true,
        }
    }
}

impl EventFeatures {
    /// Whether the application reacts to this input.
    pub const fn allow(&self, input: EventType) -> bool {
        match input {
            EventType::PointerMove => self.moves,
            EventType::Wheel => self.wheel,
            _ => self.clicks,
        }
    }
}

/// How many frames nodes with [`EventMode::Dynamic`](rpixi_core::interface::EventMode::Dynamic) can move before it is
/// looked again what is under the pointer.
const REPEAT_FRAMES: f64 = 10.0;

/// The input of an application, and the mouse cursor.
pub struct EventSystem {
    pub features: EventFeatures,
    /// How cursors are shown. The others are values of `cursor` in CSS.
    ///
    /// ```
    /// # fn set(cx: &mut rpixi::app::Context<'_>) {
    /// let styles = &mut cx.app.events.cursor_styles;
    /// styles.insert("default".into(), "url('bunny.png'), auto".into());
    /// styles.insert("hover".into(), "url('bunny_saturated.png'), auto".into());
    /// # }
    /// ```
    pub cursor_styles: HashMap<Cursor, CursorStyle>,
    boundary: Rc<EventBoundary>,
    pointer: FederatedEvent,
    shown: Option<Cursor>,
    /// For the platform.
    style: Option<CursorStyle>,
    has_moved: bool,
    /// Frames since the last look at what is under the pointer.
    waited: f64,
}

impl EventSystem {
    pub(crate) fn new(features: EventFeatures) -> Self {
        Self {
            features,
            cursor_styles: HashMap::from([
                (Cursor::Default, "inherit".into()),
                (Cursor::Pointer, "pointer".into()),
            ]),
            boundary: Rc::new(EventBoundary::new(None)),
            pointer: FederatedEvent::new(EventType::PointerMove),
            shown: None,
            style: None,
            has_moved: false,
            waited: 0.0,
        }
    }

    /// What finds the nodes for the input of this application.
    pub fn boundary(&self) -> Rc<EventBoundary> {
        Rc::clone(&self.boundary)
    }

    /// The last input of a pointer, without a target. A `contextmenu` does not count, and neither does the wheel.
    pub const fn pointer(&self) -> &FederatedEvent {
        &self.pointer
    }

    /// How to show the mouse from now on, if that has changed since the last call. For whoever runs the application.
    pub fn take_cursor_style(&mut self) -> Option<CursorStyle> {
        self.style.take()
    }
}

impl Context<'_> {
    /// Passes input on to the nodes, as if it came from the window or canvas. The event is one of those that
    /// [`EventBoundary::map_event`] takes, with [`FederatedEvent::global`] in the units of the screen. What was drawn
    /// last into the screen gets it.
    ///
    /// Returns whether a handler has called [`FederatedEvent::prevent_default`].
    pub fn send_event(&mut self, event: &FederatedEvent) -> bool {
        let events = &mut self.app.events;
        if !events.features.allow(event.kind) {
            return false;
        }
        let boundary = events.boundary();
        boundary.set_global_moves(events.features.global_moves);
        events.has_moved |= event.kind == EventType::PointerMove;
        if !matches!(event.kind, EventType::ContextMenu | EventType::Wheel) {
            events.pointer.copy_input(event);
        }
        boundary.set_root(self.app.drawn());
        let is_prevented = boundary.map_event(self, event);
        if event.kind != EventType::Wheel && !boundary.has_cursor(self.app.events.shown.as_ref()) {
            self.set_cursor(boundary.cursor());
        }
        is_prevented
    }

    /// Changes the mouse until it moves to a node with another cursor.
    pub fn set_cursor(&mut self, cursor: impl Into<Cursor>) {
        let cursor = cursor.into();
        let events = &mut self.app.events;
        if events.shown.as_ref() == Some(&cursor) {
            return;
        }
        events.shown = Some(cursor.clone());
        match events.cursor_styles.get(&cursor) {
            Some(CursorStyle::Call(callback)) => {
                let callback = Rc::clone(callback);
                callback(self, &cursor);
            }
            Some(style) => events.style = Some(style.clone()),
            None => events.style = Some(CursorStyle::Css(cursor.name().to_owned())),
        }
    }

    /// Looks from time to time whether another node has moved under the pointer while it rests.
    pub(crate) fn repeat_move(&mut self, tick: &Tick) {
        let events = &mut self.app.events;
        // PixiJS uses a ticker of its own, which is always as fast as the time.
        events.waited += tick.elapsed_ms.min(100.0) * 60.0 / 1000.0;
        if events.waited < REPEAT_FRAMES {
            return;
        }
        events.waited = 0.0;
        if !events
            .boundary
            .has_dynamic(self.scene, events.pointer.global)
        {
            return;
        }
        if std::mem::take(&mut events.has_moved) {
            return;
        }
        let pointer = &events.pointer;
        if pointer.pointer.kind == PointerKind::Touch {
            return;
        }
        let mut event = FederatedEvent::new(EventType::PointerMove);
        event.global = pointer.global;
        event.client = pointer.client;
        event.page = pointer.page;
        event.screen = pointer.screen;
        event.pointer.id = pointer.pointer.id;
        event.pointer.kind = pointer.pointer.kind;
        event.pointer.width = 1.0;
        event.pointer.height = 1.0;
        self.send_event(&event);
    }
}

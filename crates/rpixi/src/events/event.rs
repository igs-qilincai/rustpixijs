use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;

/// The events of PixiJS. The names in lower case are those of the DOM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EventType {
    Click,
    ContextMenu,
    MouseDown,
    MouseEnter,
    MouseLeave,
    MouseMove,
    MouseOut,
    MouseOver,
    MouseUp,
    MouseUpOutside,
    PointerCancel,
    PointerDown,
    PointerEnter,
    PointerLeave,
    PointerMove,
    PointerOut,
    PointerOver,
    PointerTap,
    PointerUp,
    PointerUpOutside,
    RightClick,
    RightDown,
    RightUp,
    RightUpOutside,
    Tap,
    TouchCancel,
    TouchEnd,
    TouchEndOutside,
    TouchMove,
    TouchStart,
    Wheel,
    /// Goes to every listener in the scene, wherever the mouse is. The same holds for the other global events.
    GlobalMouseMove,
    GlobalPointerMove,
    GlobalTouchMove,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EventPhase {
    /// Not on its way.
    #[default]
    None,
    /// From the root down to the parent of the target.
    Capturing,
    AtTarget,
    /// Back up to the root.
    Bubbling,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerKind {
    #[default]
    Mouse,
    Pen,
    Touch,
}

/// The pointer that caused the event, as in the DOM.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerData {
    pub id: i32,
    pub kind: PointerKind,
    pub is_primary: bool,
    /// Size of the contact.
    pub width: f32,
    pub height: f32,
    /// From 0 to 1.
    pub pressure: f32,
    /// From -1 to 1.
    pub tangential_pressure: f32,
    /// In degrees.
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub twist: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WheelMode {
    #[default]
    Pixel,
    Line,
    Page,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelData {
    pub mode: WheelMode,
    pub delta_x: f32,
    pub delta_y: f32,
    pub delta_z: f32,
}

/// An event on its way through the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct FederatedEvent {
    pub kind: EventType,
    pub phase: EventPhase,
    /// The node under the pointer.
    pub target: Option<NodeId>,
    /// The node whose listeners are running.
    pub current_target: Option<NodeId>,
    /// From the root to the target.
    pub path: Vec<NodeId>,
    /// Since any fixed moment.
    pub time_ms: f64,
    /// Position in the coordinates of the scene.
    pub global: Point,
    /// Position in the window, in logical units.
    pub client: Point,
    /// Position on the screen.
    pub screen: Point,
    /// Since the last event of the pointer.
    pub movement: Point,
    pub modifiers: Modifiers,
    /// The button that changed: 0 left, 1 middle, 2 right, -1 none.
    pub button: i16,
    /// The buttons that are pressed: the sum of 1 left, 2 right and 4 middle.
    pub buttons: u16,
    /// How often was clicked in a row.
    pub detail: u32,
    pub pointer: PointerData,
    /// Only for [`EventType::Wheel`].
    pub wheel: Option<WheelData>,
    default_prevented: bool,
    propagation_stopped: bool,
    immediate_propagation_stopped: bool,
}

impl FederatedEvent {
    pub fn new(kind: EventType) -> Self {
        Self {
            kind,
            phase: EventPhase::None,
            target: None,
            current_target: None,
            path: Vec::new(),
            time_ms: 0.0,
            global: Point::default(),
            client: Point::default(),
            screen: Point::default(),
            movement: Point::default(),
            modifiers: Modifiers::default(),
            button: 0,
            buttons: 0,
            detail: 0,
            pointer: PointerData::default(),
            wheel: None,
            default_prevented: false,
            propagation_stopped: false,
            immediate_propagation_stopped: false,
        }
    }

    /// Keeps the window or browser from reacting to the event.
    pub const fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    /// The event does not reach further nodes, but still the other listeners of this one.
    pub const fn stop_propagation(&mut self) {
        self.propagation_stopped = true;
    }

    /// The event reaches no further listener.
    pub const fn stop_immediate_propagation(&mut self) {
        self.propagation_stopped = true;
        self.immediate_propagation_stopped = true;
    }

    pub const fn default_prevented(&self) -> bool {
        self.default_prevented
    }

    pub const fn propagation_stopped(&self) -> bool {
        self.propagation_stopped
    }

    pub const fn immediate_propagation_stopped(&self) -> bool {
        self.immediate_propagation_stopped
    }
}

/// The mouse cursor over a node.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Cursor {
    #[default]
    Default,
    None,
    Pointer,
    Text,
    Wait,
    Progress,
    Help,
    Crosshair,
    Move,
    NotAllowed,
    Grab,
    Grabbing,
    ZoomIn,
    ZoomOut,
    /// Along both horizontal directions. The same holds for the other three.
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    /// A name that the application defines.
    Custom(String),
}

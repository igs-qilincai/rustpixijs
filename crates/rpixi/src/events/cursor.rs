use std::rc::Rc;

use crate::app::Context;

/// The mouse cursor over a node, as in CSS.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Cursor {
    Alias,
    AllScroll,
    Auto,
    Cell,
    ColResize,
    ContextMenu,
    Copy,
    Crosshair,
    #[default]
    Default,
    EResize,
    EwResize,
    Grab,
    Grabbing,
    Help,
    Move,
    NResize,
    NeResize,
    NeswResize,
    NoDrop,
    /// Hides it.
    None,
    NotAllowed,
    NsResize,
    NwResize,
    NwseResize,
    Pointer,
    Progress,
    RowResize,
    SResize,
    SeResize,
    SwResize,
    Text,
    VerticalText,
    WResize,
    Wait,
    ZoomIn,
    ZoomOut,
    /// A name among [`EventSystem::cursor_styles`](super::EventSystem::cursor_styles), or else any value of `cursor` in
    /// CSS.
    Custom(String),
}

const NAMES: [(Cursor, &str); 36] = [
    (Cursor::Alias, "alias"),
    (Cursor::AllScroll, "all-scroll"),
    (Cursor::Auto, "auto"),
    (Cursor::Cell, "cell"),
    (Cursor::ColResize, "col-resize"),
    (Cursor::ContextMenu, "context-menu"),
    (Cursor::Copy, "copy"),
    (Cursor::Crosshair, "crosshair"),
    (Cursor::Default, "default"),
    (Cursor::EResize, "e-resize"),
    (Cursor::EwResize, "ew-resize"),
    (Cursor::Grab, "grab"),
    (Cursor::Grabbing, "grabbing"),
    (Cursor::Help, "help"),
    (Cursor::Move, "move"),
    (Cursor::NResize, "n-resize"),
    (Cursor::NeResize, "ne-resize"),
    (Cursor::NeswResize, "nesw-resize"),
    (Cursor::NoDrop, "no-drop"),
    (Cursor::None, "none"),
    (Cursor::NotAllowed, "not-allowed"),
    (Cursor::NsResize, "ns-resize"),
    (Cursor::NwResize, "nw-resize"),
    (Cursor::NwseResize, "nwse-resize"),
    (Cursor::Pointer, "pointer"),
    (Cursor::Progress, "progress"),
    (Cursor::RowResize, "row-resize"),
    (Cursor::SResize, "s-resize"),
    (Cursor::SeResize, "se-resize"),
    (Cursor::SwResize, "sw-resize"),
    (Cursor::Text, "text"),
    (Cursor::VerticalText, "vertical-text"),
    (Cursor::WResize, "w-resize"),
    (Cursor::Wait, "wait"),
    (Cursor::ZoomIn, "zoom-in"),
    (Cursor::ZoomOut, "zoom-out"),
];

impl Cursor {
    /// The name in CSS.
    pub fn name(&self) -> &str {
        if let Self::Custom(name) = self {
            return name;
        }
        let known = NAMES.iter().find(|(cursor, _)| cursor == self);
        known.map_or("default", |(_, name)| name)
    }
}

impl From<&str> for Cursor {
    fn from(name: &str) -> Self {
        let known = NAMES.iter().find(|(_, known)| *known == name);
        match known {
            Some((cursor, _)) => cursor.clone(),
            None if name.is_empty() => Self::Default,
            None => Self::Custom(name.to_owned()),
        }
    }
}

/// How a [`Cursor`] is shown.
#[derive(Clone)]
#[non_exhaustive]
pub enum CursorStyle {
    /// A value of `cursor` in CSS, such as `"url('bunny.png') 4 4, pointer"`. In a window of the desktop, pictures are
    /// loaded with the assets of the application and have the size that they have in pixels.
    Css(String),
    /// Names and values of properties in CSS that the canvas gets. In a window, only `cursor` counts.
    Properties(Vec<(String, String)>),
    /// Called instead, for applications that draw the cursor themselves. It gets the cursor of the node.
    Call(Rc<CursorCallback>),
}

pub type CursorCallback = dyn Fn(&mut Context<'_>, &Cursor);

impl CursorStyle {
    pub fn call(callback: impl Fn(&mut Context<'_>, &Cursor) + 'static) -> Self {
        Self::Call(Rc::new(callback))
    }
}

impl From<&str> for CursorStyle {
    fn from(css: &str) -> Self {
        Self::Css(css.to_owned())
    }
}

impl std::fmt::Debug for CursorStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Css(css) => f.debug_tuple("Css").field(css).finish(),
            Self::Properties(properties) => f.debug_tuple("Properties").field(properties).finish(),
            Self::Call(_) => f.write_str("Call"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_those_of_css() {
        for (cursor, name) in NAMES {
            assert_eq!(cursor.name(), name);
            assert_eq!(Cursor::from(name), cursor);
        }
        assert_eq!(Cursor::from("hover"), Cursor::Custom("hover".to_owned()));
        assert_eq!(Cursor::from("hover").name(), "hover");
        assert_eq!(Cursor::from(""), Cursor::Default);
    }
}

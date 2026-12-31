use std::fmt;
use std::rc::Rc;

use crate::math::Point;
use crate::shapes::{Circle, Ellipse, Polygon, Rectangle, RoundedRectangle, Triangle};

/// Whether a node takes part in events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EventMode {
    /// Neither the node nor its children.
    None,
    /// Only the children.
    #[default]
    Passive,
    /// Only if a parent is interactive.
    Auto,
    Static,
    /// Like `Static`, and also gets events while the pointer rests but the node moves.
    Dynamic,
}

impl EventMode {
    /// Whether the node itself can be the target of events.
    pub const fn is_interactive(self) -> bool {
        matches!(self, Self::Static | Self::Dynamic)
    }
}

/// Replaces the shape of a node in hit tests, in local coordinates.
#[derive(Clone)]
#[non_exhaustive]
pub enum HitArea {
    Rectangle(Rectangle),
    Circle(Circle),
    Ellipse(Ellipse),
    Polygon(Polygon),
    RoundedRectangle(RoundedRectangle),
    Triangle(Triangle),
    Custom(Rc<dyn Fn(Point) -> bool>),
}

impl HitArea {
    pub fn contains(&self, point: Point) -> bool {
        let Point { x, y } = point;
        match self {
            Self::Rectangle(shape) => shape.contains(x, y),
            Self::Circle(shape) => shape.contains(x, y),
            Self::Ellipse(shape) => shape.contains(x, y),
            Self::Polygon(shape) => shape.contains(x, y),
            Self::RoundedRectangle(shape) => shape.contains(x, y),
            Self::Triangle(shape) => shape.contains(x, y),
            Self::Custom(contains) => contains(point),
        }
    }
}

impl fmt::Debug for HitArea {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rectangle(shape) => shape.fmt(f),
            Self::Circle(shape) => shape.fmt(f),
            Self::Ellipse(shape) => shape.fmt(f),
            Self::Polygon(shape) => shape.fmt(f),
            Self::RoundedRectangle(shape) => shape.fmt(f),
            Self::Triangle(shape) => shape.fmt(f),
            Self::Custom(_) => f.write_str("Custom"),
        }
    }
}

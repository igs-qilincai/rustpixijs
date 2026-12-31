// Ported from PixiJS v8.24.0 src/maths/shapes/ShapePrimitive.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Primitive shapes used by graphics, hit areas and culling.
//!
//! Coordinates are stored as `f32`. Edges are computed in `f32`, so that `contains` agrees with
//! `right()` and `bottom()`; distance and ratio tests are computed in `f64`.

mod circle;
mod ellipse;
mod polygon;
mod rectangle;
mod rounded_rectangle;
mod triangle;

pub use circle::Circle;
pub use ellipse::Ellipse;
pub use polygon::Polygon;
pub use rectangle::Rectangle;
pub use rounded_rectangle::RoundedRectangle;
pub use triangle::Triangle;

/// Identifies the concrete type behind a [`ShapePrimitive`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShapeKind {
    Polygon,
    Rectangle,
    Circle,
    Ellipse,
    Triangle,
    RoundedRectangle,
}

/// Operations shared by every shape.
pub trait ShapePrimitive {
    fn kind(&self) -> ShapeKind;

    /// Whether the point lies in the filled shape.
    fn contains(&self, x: f32, y: f32) -> bool;

    /// Whether the point lies on the outline drawn with `stroke_width`.
    ///
    /// An `alignment` of 1 puts the stroke inside the shape, 0.5 centers it on the edge and 0 puts
    /// it outside.
    fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, alignment: f32) -> bool;

    fn bounds(&self) -> Rectangle;
}

macro_rules! impl_shape_primitive {
    ($($shape:ident),*) => {$(
        // The calls resolve to the inherent methods, which take precedence over the trait's.
        impl ShapePrimitive for $shape {
            fn kind(&self) -> ShapeKind {
                ShapeKind::$shape
            }

            fn contains(&self, x: f32, y: f32) -> bool {
                $shape::contains(self, x, y)
            }

            fn stroke_contains(&self, x: f32, y: f32, stroke_width: f32, alignment: f32) -> bool {
                $shape::stroke_contains(self, x, y, stroke_width, alignment)
            }

            fn bounds(&self) -> Rectangle {
                $shape::bounds(self)
            }
        }
    )*};
}

impl_shape_primitive!(
    Polygon,
    Rectangle,
    Circle,
    Ellipse,
    Triangle,
    RoundedRectangle
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trait_objects_reach_the_concrete_shape() {
        let shapes: [(Box<dyn ShapePrimitive>, ShapeKind); 6] = [
            (
                Box::new(Polygon::new([0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0])),
                ShapeKind::Polygon,
            ),
            (
                Box::new(Rectangle::new(0.0, 0.0, 10.0, 10.0)),
                ShapeKind::Rectangle,
            ),
            (Box::new(Circle::new(5.0, 5.0, 5.0)), ShapeKind::Circle),
            (
                Box::new(Ellipse::new(5.0, 5.0, 5.0, 5.0)),
                ShapeKind::Ellipse,
            ),
            (
                Box::new(Triangle::new(0.0, 0.0, 10.0, 0.0, 0.0, 10.0)),
                ShapeKind::Triangle,
            ),
            (
                Box::new(RoundedRectangle::new(0.0, 0.0, 10.0, 10.0, 2.0)),
                ShapeKind::RoundedRectangle,
            ),
        ];
        for (shape, kind) in shapes {
            assert_eq!(shape.kind(), kind);
            assert_eq!(shape.bounds(), Rectangle::new(0.0, 0.0, 10.0, 10.0));
            assert!(shape.contains(4.0, 4.0), "{kind:?}");
            assert!(!shape.contains(11.0, 4.0), "{kind:?}");
            assert!(shape.stroke_contains(5.0, 0.0, 2.0, 0.5), "{kind:?}");
            assert!(!shape.stroke_contains(5.0, -3.0, 2.0, 0.5), "{kind:?}");
        }
    }
}

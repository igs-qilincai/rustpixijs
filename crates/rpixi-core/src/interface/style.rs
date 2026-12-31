use std::rc::Rc;

use super::{ContentId, Texture, WrapMode};
use crate::math::{Matrix, Point};

/// What gradients and textures are positioned by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureSpace {
    /// The bounds of the shape, from 0 to 1.
    #[default]
    Local,
    /// The coordinates of the node.
    Global,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorStop {
    /// From 0 to 1.
    pub offset: f32,
    /// Straight red, green, blue and alpha.
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientKind {
    /// As upstream, a gradient that clamps goes in the wrong direction if one of its coordinates increases and the
    /// other one decreases, for example from the lower left to the upper right.
    Linear { start: Point, end: Point },
    Radial {
        center: Point,
        inner_radius: f32,
        outer_center: Point,
        outer_radius: f32,
        /// Stretches the circles vertically.
        scale: f32,
        rotation: f32,
    },
}

/// A gradient. It is immutable, so its texture can be kept under its id.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    id: ContentId,
    kind: GradientKind,
    stops: Vec<ColorStop>,
    options: GradientOptions,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientOptions {
    pub space: TextureSpace,
    /// Pixels of the texture that holds the gradient.
    pub texture_size: u32,
    pub wrap: WrapMode,
}

impl Default for GradientOptions {
    fn default() -> Self {
        Self {
            space: TextureSpace::Local,
            texture_size: 256,
            wrap: WrapMode::ClampToEdge,
        }
    }
}

impl Gradient {
    /// Keeps the stops in the given order. That of stops with the same offset matters, and the last stop of the list
    /// is what surrounds a radial gradient, whatever its offset is.
    pub fn new(kind: GradientKind, stops: Vec<ColorStop>, options: GradientOptions) -> Self {
        Self {
            id: ContentId::next(),
            kind,
            stops,
            options,
        }
    }

    pub const fn id(&self) -> ContentId {
        self.id
    }

    pub const fn kind(&self) -> &GradientKind {
        &self.kind
    }

    /// In the order of [`new`](Self::new), so not always sorted by offset.
    pub fn stops(&self) -> &[ColorStop] {
        &self.stops
    }

    pub const fn options(&self) -> &GradientOptions {
        &self.options
    }
}

/// How a pattern continues outside of its texture.
///
/// As upstream, fills repeat in both directions with everything except [`RepeatX`](Self::RepeatX). This also changes
/// the sampler of the texture for everything else that uses it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Repetition {
    #[default]
    Repeat,
    RepeatX,
    RepeatY,
    NoRepeat,
}

/// Fills with copies of a texture.
#[derive(Clone, Debug)]
pub struct Pattern {
    pub texture: Texture,
    pub repetition: Repetition,
    /// From the texture to `space`.
    pub transform: Matrix,
    /// In local space, one copy of the whole source covers the bounds of the shape, even if the texture is only a part
    /// of its source.
    pub space: TextureSpace,
}

impl Pattern {
    /// A pattern that repeats in global space, as is the default of `FillPattern` in PixiJS.
    pub const fn new(texture: Texture) -> Self {
        Self {
            texture,
            repetition: Repetition::Repeat,
            transform: Matrix::IDENTITY,
            space: TextureSpace::Global,
        }
    }
}

/// What a shape is filled with. Every kind is multiplied by the color and alpha of the style.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub enum Paint {
    #[default]
    Solid,
    Texture {
        texture: Texture,
        /// From the texture to `space`.
        matrix: Option<Matrix>,
        /// In local space, the whole source covers the bounds of the shape, as with [`Pattern::space`].
        space: TextureSpace,
    },
    Gradient(Rc<Gradient>),
    Pattern(Rc<Pattern>),
}

/// How Graphics and Text fill shapes.
#[derive(Clone, Debug)]
pub struct FillStyle {
    pub color: [f32; 3],
    pub alpha: f32,
    pub paint: Paint,
}

impl Default for FillStyle {
    fn default() -> Self {
        Self {
            color: [1.0; 3],
            alpha: 1.0,
            paint: Paint::Solid,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// How Graphics and Text draw outlines.
#[derive(Clone, Debug)]
pub struct StrokeStyle {
    pub fill: FillStyle,
    pub width: f32,
    /// 1 is inside of the shape, 0.5 on its edge and 0 outside.
    pub alignment: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f32,
    /// Draws lines that are one pixel wide at any scale. The width is ignored.
    pub pixel_line: bool,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            fill: FillStyle::default(),
            width: 1.0,
            alignment: 0.5,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 10.0,
            pixel_line: false,
        }
    }
}

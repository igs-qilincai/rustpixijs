// Ported from PixiJS v8.24.0 src/scene/graphics/shared/utils/convertFillInputToFillStyle.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

//! What can be used as a fill or stroke style.

use std::cell::RefCell;
use std::rc::Rc;

use super::gradient_matrix;
use crate::color::{Color, ColorError, ColorSource};
use crate::interface::{FillStyle, Gradient, Paint, Pattern, StrokeStyle, Texture, TextureSpace};

thread_local! {
    static DEFAULT_FILL: RefCell<FillStyle> = RefCell::default();
    static DEFAULT_STROKE: RefCell<StrokeStyle> = RefCell::default();
}

/// The style that [`GraphicsContext::fill`](super::GraphicsContext::fill) takes everything from that it is not given.
pub fn default_fill_style() -> FillStyle {
    DEFAULT_FILL.with_borrow(Clone::clone)
}

/// Changes the style that new contexts have, and that [`GraphicsContext::fill`](super::GraphicsContext::fill) and
/// [`FillStyle::new`] take the rest from. What is drawn already stays as it is.
///
/// This is `GraphicsContext.defaultFillStyle` in PixiJS. `FillStyle::default()` stays the initial value of it.
pub fn set_default_fill_style(style: FillStyle) {
    DEFAULT_FILL.set(style);
}

/// The style that [`GraphicsContext::stroke`](super::GraphicsContext::stroke) takes everything from that it is not
/// given.
pub fn default_stroke_style() -> StrokeStyle {
    DEFAULT_STROKE.with_borrow(Clone::clone)
}

/// Changes the style that new contexts have, and that [`GraphicsContext::stroke`](super::GraphicsContext::stroke) and
/// [`StrokeStyle::new`] take the rest from. What is drawn already stays as it is.
///
/// This is `GraphicsContext.defaultStrokeStyle` in PixiJS. `StrokeStyle::default()` stays the initial value of it.
pub fn set_default_stroke_style(style: StrokeStyle) {
    DEFAULT_STROKE.set(style);
}

/// Everything that [`GraphicsContext::fill`](super::GraphicsContext::fill) accepts.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum FillInput {
    /// A color with an alpha of 1 leaves the alpha of the default style.
    Color(ColorSource),
    Texture(Texture),
    Gradient(Rc<Gradient>),
    Pattern(Rc<Pattern>),
    Style(FillStyle),
}

impl<T: Into<ColorSource>> From<T> for FillInput {
    fn from(color: T) -> Self {
        Self::Color(color.into())
    }
}

impl From<&Color> for FillInput {
    fn from(color: &Color) -> Self {
        Self::Color(color.to_array().into())
    }
}

impl From<Color> for FillInput {
    fn from(color: Color) -> Self {
        (&color).into()
    }
}

macro_rules! impl_from {
    ($($input:ty => $variant:ident),* $(,)?) => {$(
        impl From<$input> for FillInput {
            fn from(value: $input) -> Self {
                Self::$variant(value.into())
            }
        }

        impl From<&$input> for FillInput {
            fn from(value: &$input) -> Self {
                Self::$variant(value.clone().into())
            }
        }
    )*};
}

impl_from!(
    Texture => Texture,
    Rc<Gradient> => Gradient,
    Gradient => Gradient,
    Rc<Pattern> => Pattern,
    Pattern => Pattern,
    FillStyle => Style,
);

impl FillInput {
    /// Fills in what is missing from `default`.
    pub fn into_style(self, default: &FillStyle) -> Result<FillStyle, ColorError> {
        let paint = match self {
            Self::Color(source) => {
                let color = Color::new(source)?;
                let alpha = color.alpha();
                return Ok(FillStyle {
                    color: rounded(&color),
                    alpha: if alpha == 1.0 { default.alpha } else { alpha },
                    paint: Paint::Solid,
                });
            }
            Self::Style(mut style) => {
                if matches!(style.paint, Paint::Gradient(_) | Paint::Pattern(_)) {
                    style.color = [1.0; 3];
                }
                return Ok(style);
            }
            Self::Texture(texture) => {
                // As upstream, the texture lies where that of the default was.
                let (matrix, space) = match &default.paint {
                    Paint::Texture { matrix, space, .. } => (*matrix, *space),
                    Paint::Pattern(pattern) => (Some(pattern.transform), pattern.space),
                    Paint::Gradient(gradient) => {
                        (Some(gradient_matrix(gradient)), gradient.options().space)
                    }
                    Paint::Solid => (None, TextureSpace::default()),
                };
                return Ok(FillStyle {
                    paint: Paint::Texture {
                        texture,
                        matrix,
                        space,
                    },
                    ..default.clone()
                });
            }
            Self::Gradient(gradient) => Paint::Gradient(gradient),
            Self::Pattern(pattern) => Paint::Pattern(pattern),
        };
        Ok(FillStyle {
            color: [1.0; 3],
            alpha: default.alpha,
            paint,
        })
    }

    /// The style for an object like `{ color, alpha }` upstream.
    fn into_style_with_alpha(self, default: FillStyle, alpha: f32) -> FillStyle {
        let is_color = matches!(self, Self::Color(_));
        let default = FillStyle {
            alpha: 1.0,
            ..default
        };
        let mut style = self.into_style_or_default(&default);
        if is_color {
            style.paint = default.paint;
        }
        style.alpha *= alpha;
        style
    }

    /// Like [`into_style`](Self::into_style), but logs an invalid color and takes the default instead.
    pub(super) fn into_style_or_default(self, default: &FillStyle) -> FillStyle {
        self.into_style(default).unwrap_or_else(|error| {
            log::error!("{error}");
            default.clone()
        })
    }
}

/// Everything that [`GraphicsContext::stroke`](super::GraphicsContext::stroke) accepts.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StrokeInput {
    /// The rest is taken from the default style.
    Fill(FillInput),
    Style(StrokeStyle),
}

impl<T: Into<FillInput>> From<T> for StrokeInput {
    fn from(fill: T) -> Self {
        Self::Fill(fill.into())
    }
}

impl From<StrokeStyle> for StrokeInput {
    fn from(style: StrokeStyle) -> Self {
        Self::Style(style)
    }
}

impl From<&StrokeStyle> for StrokeInput {
    fn from(style: &StrokeStyle) -> Self {
        Self::Style(style.clone())
    }
}

impl StrokeInput {
    /// Fills in what is missing from `default`.
    pub fn into_style(self, default: &StrokeStyle) -> Result<StrokeStyle, ColorError> {
        let (fill, style) = match self {
            Self::Fill(fill) => (fill, default.clone()),
            Self::Style(style) => (FillInput::Style(style.fill.clone()), style),
        };
        Ok(StrokeStyle {
            fill: fill.into_style(&default.fill)?,
            ..style
        })
    }

    pub(super) fn into_style_or_default(self, default: &StrokeStyle) -> StrokeStyle {
        self.into_style(default).unwrap_or_else(|error| {
            log::error!("{error}");
            default.clone()
        })
    }
}

impl FillStyle {
    /// A fill whose own alpha is multiplied by `alpha`. An invalid color is logged, and that of
    /// [`default_fill_style`] takes its place.
    pub fn new(fill: impl Into<FillInput>, alpha: f32) -> Self {
        fill.into()
            .into_style_with_alpha(default_fill_style(), alpha)
    }
}

impl StrokeStyle {
    /// A stroke with [`default_stroke_style`] for the rest. An invalid color is logged, and that of the default
    /// takes its place.
    ///
    /// ```
    /// use rpixi_core::interface::{LineCap, StrokeStyle};
    ///
    /// let style = StrokeStyle { cap: LineCap::Round, ..StrokeStyle::new(4.0, "red") };
    /// assert_eq!(style.fill.color, [1.0, 0.0, 0.0]);
    /// ```
    pub fn new(width: f32, fill: impl Into<FillInput>) -> Self {
        let default = default_stroke_style();
        let alpha = default.fill.alpha;
        Self {
            fill: fill.into().into_style_with_alpha(default.fill, alpha),
            width,
            ..default
        }
    }
}

/// Red, green and blue in steps of 1/255, like the numbers that upstream stores.
pub(super) fn rounded(color: &Color) -> [f32; 3] {
    let [_, r, g, b] = color.to_number().to_be_bytes();
    [r, g, b].map(|channel| f32::from(channel) / 255.0)
}

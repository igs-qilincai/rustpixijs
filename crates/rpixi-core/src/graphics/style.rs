// Ported from PixiJS v8.24.0 src/scene/graphics/shared/utils/convertFillInputToFillStyle.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

//! What can be used as a fill or stroke style.

use std::rc::Rc;

use crate::color::{Color, ColorError, ColorSource};
use crate::interface::{FillStyle, Gradient, Paint, Pattern, StrokeStyle, Texture, TextureSpace};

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
                let (matrix, space) = match &default.paint {
                    Paint::Texture { matrix, space, .. } => (*matrix, *space),
                    _ => (None, TextureSpace::default()),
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
    /// A fill whose own alpha is multiplied by `alpha`. An invalid color is logged, and white takes its place.
    pub fn new(fill: impl Into<FillInput>, alpha: f32) -> Self {
        let mut style = fill.into().into_style_or_default(&Self::default());
        style.alpha *= alpha;
        style
    }
}

impl StrokeStyle {
    /// A stroke with defaults for the rest. An invalid color is logged, and white takes its place.
    ///
    /// ```
    /// use rpixi_core::interface::{LineCap, StrokeStyle};
    ///
    /// let style = StrokeStyle { cap: LineCap::Round, ..StrokeStyle::new(4.0, "red") };
    /// assert_eq!(style.fill.color, [1.0, 0.0, 0.0]);
    /// ```
    pub fn new(width: f32, fill: impl Into<FillInput>) -> Self {
        Self {
            fill: FillStyle::new(fill, 1.0),
            width,
            ..Self::default()
        }
    }
}

/// Red, green and blue in steps of 1/255, like the numbers that upstream stores.
pub(super) fn rounded(color: &Color) -> [f32; 3] {
    let [_, r, g, b] = color.to_number().to_be_bytes();
    [r, g, b].map(|channel| f32::from(channel) / 255.0)
}

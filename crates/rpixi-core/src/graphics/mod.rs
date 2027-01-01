// Ported from PixiJS v8.24.0 src/scene/graphics/shared/Graphics.ts and src/scene/graphics-smooth/shared/SmoothGraphics.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

//! Vector graphics.

mod affine;
mod build;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod compare;
mod context;
mod dash;
mod gradient;
mod limits;
mod path;
mod shown;
mod style;
mod svg;
#[cfg(test)]
mod tests;
mod view;

pub use build::{EarcutError, PathGeometry, build_geometry_from_path, earcut};
pub use context::{
    BatchMode, GraphicsContext, GraphicsInstruction, TextureInstruction, WeakGraphicsContext,
};
pub use dash::DashLineShader;
pub use gradient::{GradientTextures, gradient_matrix};
pub use path::{
    GraphicsPath, PathInstruction, RoundedPoint, default_bezier_smoothness,
    set_default_bezier_smoothness,
};
pub use shown::GraphicsDrawing;
pub use style::{
    FillInput, StrokeInput, default_fill_style, default_stroke_style, set_default_fill_style,
    set_default_stroke_style,
};
pub use svg::{SvgDocument, SvgError};
pub use view::{Graphics, SmoothGraphics};

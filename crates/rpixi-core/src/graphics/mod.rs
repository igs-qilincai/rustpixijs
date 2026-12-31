//! Vector graphics.

use crate::bounds::Bounds;
use crate::interface::{EmitContext, Structure, UpdateContext, ValidateContext, View};

/// Draws shapes. It is still empty.
#[derive(Debug, Default)]
pub struct Graphics {}

impl View for Graphics {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

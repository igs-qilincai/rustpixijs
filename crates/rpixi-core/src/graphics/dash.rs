// Ported from PixiJS v8.24.0 src/scene/graphics-smooth/shared/DashLineShader.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::rc::Rc;

/// Draws the strokes of [`SmoothGraphics`](super::SmoothGraphics) as dashed lines, with smooth ends. Fills are hidden.
///
/// Lengths are in pixels at a scale of 1. Dashes follow the path, and start again with each shape. Clones are the same
/// shader, which any number of contexts can use. Changing the lengths is free: no triangles are computed again.
///
/// ```
/// use rpixi_core::graphics::{DashLineShader, SmoothGraphics};
/// use rpixi_core::interface::StrokeStyle;
///
/// let dashes = DashLineShader::new(10.0, 5.0);
/// let graphics = SmoothGraphics::new();
/// graphics.set_dash_line(Some(&dashes));
/// graphics.move_to(0.0, 0.0).line_to(200.0, 100.0).stroke(StrokeStyle::new(3.0, 0xff0000));
/// dashes.set_dash(20.0);
/// ```
#[derive(Clone, Debug)]
pub struct DashLineShader(Rc<Lengths>);

#[derive(Debug)]
struct Lengths {
    dash: Cell<f32>,
    gap: Cell<f32>,
}

impl Default for DashLineShader {
    /// Dashes of 8 and gaps of 5 pixels.
    fn default() -> Self {
        Self::new(8.0, 5.0)
    }
}

impl DashLineShader {
    pub fn new(dash: f32, gap: f32) -> Self {
        Self(Rc::new(Lengths {
            dash: Cell::new(dash),
            gap: Cell::new(gap),
        }))
    }

    /// Length of each dash.
    pub fn dash(&self) -> f32 {
        self.0.dash.get()
    }

    /// 0 hides the strokes.
    pub fn set_dash(&self, dash: f32) {
        self.0.dash.set(dash);
    }

    /// Length of each gap.
    pub fn gap(&self) -> f32 {
        self.0.gap.get()
    }

    /// 0 joins the dashes.
    pub fn set_gap(&self, gap: f32) {
        self.0.gap.set(gap);
    }

    /// Whether both are the same shader.
    pub fn same_as(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

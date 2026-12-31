use std::rc::Rc;

use super::{BlendMode, NodeId, Payload, PipeId, Shader};
use crate::shapes::Rectangle;

/// How a mask is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MaskMethod {
    /// Cuts at the bounds of the mask. Only for rectangles parallel to the edges of the target.
    Scissor,
    /// Hides everything outside of the shape of the mask, with hard edges.
    Stencil,
    /// Multiplies with a channel of the drawn mask.
    Alpha,
}

/// Which channel of the drawn mask decides what is visible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaskChannel {
    #[default]
    Red,
    Alpha,
}

/// Shows a node and its children only where another node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mask {
    /// The node that is the mask. It is not drawn by itself as long as it is used.
    pub node: NodeId,
    /// Shows only what is outside of the mask.
    pub inverse: bool,
    pub channel: MaskChannel,
    /// `None` uses [`MaskMethod::Alpha`] for sprites and [`MaskMethod::Stencil`] for everything else.
    pub method: Option<MaskMethod>,
}

impl Mask {
    pub fn new(node: NodeId) -> Self {
        Self {
            node,
            inverse: false,
            channel: MaskChannel::default(),
            method: None,
        }
    }
}

/// How a filter turns its input into its output.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum FilterProgram {
    /// One pass with a shader. The renderer adds the input texture and the filter uniforms by the names of
    /// PixiJS, such as `uTexture` and `uInputSize`.
    Shader(Shader),
    /// Code in the renderer that can take several passes, registered under the id.
    Pipe { pipe: PipeId, parameters: Payload },
}

/// The resolution at which a filter works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterResolution {
    /// The one of the target.
    Inherit,
    /// Pixels per logical unit.
    Fixed(f32),
}

/// Whether a filter works with multisampling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FilterAntialias {
    #[default]
    Off,
    On,
    /// Like the target.
    Inherit,
}

#[derive(Clone, Debug)]
pub struct Filter {
    pub program: FilterProgram,
    pub enabled: bool,
    /// How the result is combined with what is behind it.
    pub blend: BlendMode,
    /// Extra space around the content, in logical units.
    pub padding: f32,
    pub resolution: FilterResolution,
    pub antialias: FilterAntialias,
    /// Whether the filter reads what is behind the content.
    pub blend_required: bool,
    /// Whether parts outside of the target are left out.
    pub clip_to_viewport: bool,
    /// A node whose transform the program gets, such as the sprite that places a displacement map. It can be
    /// hidden or have no parent. Everything else about it, such as its texture, belongs into the parameters.
    pub follow: Option<NodeId>,
}

impl Filter {
    pub const fn new(program: FilterProgram) -> Self {
        Self {
            program,
            enabled: true,
            blend: BlendMode::Normal,
            padding: 0.0,
            resolution: FilterResolution::Fixed(1.0),
            antialias: FilterAntialias::Off,
            blend_required: false,
            clip_to_viewport: true,
            follow: None,
        }
    }
}

/// What is done to a node with its children as a whole. The mask is applied outside of the filters.
#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub mask: Option<Mask>,
    /// Which color channels are written: red, green, blue and alpha.
    pub color_mask: Option<[bool; 4]>,
    pub filters: Option<Rc<[Filter]>>,
    /// Where the filters apply, in local coordinates. `None` for the bounds of the content.
    pub filter_area: Option<Rectangle>,
}

impl Effects {
    pub fn has_filters(&self) -> bool {
        let filters = self.filters.as_deref().unwrap_or_default();
        filters.iter().any(|filter| filter.enabled)
    }
}

use std::error::Error;

use super::{ElementKey, NodeId};

/// A rule that a view, or whoever builds an instruction set by hand, did not keep.
///
/// Breaking a rule never panics. What happens instead is described at each variant.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ContractError {
    /// The first use of the key stays, the second is left out.
    #[error("{0:?} was used twice by the same node")]
    DuplicateKey(ElementKey),
    /// The update is ignored and the render group is rebuilt in the same frame.
    #[error("nothing was emitted with {0:?}")]
    UnknownKey(ElementKey),
    /// `update` changed something that `validate` should have reported. The update is ignored and the
    /// render group is rebuilt in the same frame.
    #[error("the {part} of {key:?} changed although the structure was reported as unchanged")]
    StructureChanged { key: ElementKey, part: &'static str },
    /// The element is left out.
    #[error("{key:?} needs {expected} {part}, got {actual}")]
    Length {
        key: ElementKey,
        part: &'static str,
        expected: usize,
        actual: usize,
    },
    /// The element is left out.
    #[error("{key:?} refers to vertex {index}, but has only {count}")]
    IndexOutOfRange {
        key: ElementKey,
        index: u32,
        count: usize,
    },
    /// The element is left out.
    #[error("{0:?} does not fit into the 32-bit indices of the instruction set")]
    TooLarge(ElementKey),
    /// The request is ignored.
    #[error("{0:?} is not a child of the node")]
    NotAChild(NodeId),
    /// The child stays where it was emitted first.
    #[error("child {0:?} was emitted twice")]
    ChildTwice(NodeId),
    /// The child is left out.
    #[error("child {0:?} cannot be part of a section that is composited on its own")]
    ChildInIsolation(NodeId),
    /// The call is ignored.
    #[error("no section is open that could be ended")]
    NoOpenSection,
    /// The section is closed after the last thing the node emitted.
    #[error("a section was not ended")]
    SectionLeftOpen,
    /// The call is ignored.
    #[error("instructions need a node that is being emitted")]
    NoOpenNode,
}

/// A change of the scene that is not possible. The scene stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SceneError {
    #[error("there is no node {0:?}")]
    UnknownNode(NodeId),
    /// Render layers draw children of other nodes, and views can refuse them, too.
    #[error("{0:?} cannot have children")]
    NoChildrenAllowed(NodeId),
    #[error("{0:?} is no render layer")]
    NotALayer(NodeId),
    #[error("{0:?} is not a child of the node, or was given twice")]
    NotAChild(NodeId),
    #[error("there is no index {index} with {count} children")]
    Index { index: usize, count: usize },
    /// Masks count as well: nothing can be drawn as a part of itself. Views and renderers rely on it.
    #[error("{0:?} would be inside of itself")]
    Cycle(NodeId),
    /// The limit is up to the scene, whose walk over the tree may be recursive.
    #[error("{0:?} would be nested too deeply")]
    TooDeep(NodeId),
}

/// Something that went wrong during a frame. The frame goes on without the part concerned.
#[derive(Debug, thiserror::Error)]
#[error("{}{kind}", node.map(|node| format!("{node:?}: ")).unwrap_or_default())]
pub struct FrameError {
    pub node: Option<NodeId>,
    pub kind: FrameErrorKind,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FrameErrorKind {
    #[error(transparent)]
    Contract(#[from] ContractError),
    /// The frame was given up.
    #[error(transparent)]
    Scene(#[from] SceneError),
    /// Reported by the view itself.
    #[error("{0}")]
    View(Box<dyn Error>),
    /// The resource changed its version after changed views were collected. The views that use it run
    /// again in the next frame, until then they may show outdated content.
    #[error("the version of {0} changed in the middle of a frame")]
    LateVersion(&'static str),
    /// An `onRender` callback called `Scene::update`. The call changed nothing, and the frame that the
    /// callback belongs to goes on.
    #[error("an onRender callback cannot update the scene")]
    UpdateInCallback,
}

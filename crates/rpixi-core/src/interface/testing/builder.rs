use slotmap::SlotMap;

use crate::interface::{
    ContractError, Counters, InstructionWriter, NodeId, NodeState, RenderFrame, RenderGroup,
    RenderGroupId, RenderGroups, TextureLibrary,
};

/// Makes frames by hand.
///
/// ```
/// use rpixi_core::interface::testing::FrameBuilder;
/// use rpixi_core::interface::{ElementDesc, ElementKey, GeometryRef};
/// use rpixi_core::shapes::Rectangle;
///
/// let mut builder = FrameBuilder::new();
/// let node = builder.node();
/// let errors = builder.write(builder.root(), |writer| {
///     writer.begin_node(node);
///     let rect = Rectangle::new(0.0, 0.0, 10.0, 10.0);
///     let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
///     writer.element(&ElementDesc::new(ElementKey(0), GeometryRef::Quad { rect, uvs }))
/// });
/// assert_eq!(errors, []);
/// let frame = builder.frame();
/// # assert_eq!(frame.groups.get(frame.root).unwrap().instructions.element_count(), 1);
/// ```
pub struct FrameBuilder {
    pub textures: TextureLibrary,
    /// Change a set between two frames with the methods that [`InstructionSet`](crate::interface::InstructionSet)
    /// has for the scene, after `begin_frame`.
    pub groups: RenderGroups,
    nodes: SlotMap<NodeId, ()>,
    root: RenderGroupId,
}

impl Default for FrameBuilder {
    fn default() -> Self {
        let mut groups = RenderGroups::default();
        let root = groups.insert(RenderGroup::default());
        Self {
            textures: TextureLibrary::default(),
            groups,
            nodes: SlotMap::with_key(),
            root,
        }
    }
}

impl FrameBuilder {
    /// Starts with an empty root group.
    pub fn new() -> Self {
        Self::default()
    }

    pub const fn root(&self) -> RenderGroupId {
        self.root
    }

    /// The state of a new node: at the origin, opaque and with the normal blend mode.
    pub fn node(&mut self) -> NodeState {
        NodeState::new(self.nodes.insert(()))
    }

    /// Writes the instructions of a group from scratch. Returns what was reported, including the error that
    /// `write` returned.
    pub fn write(
        &mut self,
        group: RenderGroupId,
        write: impl FnOnce(&mut InstructionWriter) -> Result<(), ContractError>,
    ) -> Vec<ContractError> {
        let Some(group) = self.groups.get_mut(group) else {
            return Vec::new();
        };
        let mut writer = InstructionWriter::new(std::mem::take(&mut group.instructions));
        let result = write(&mut writer);
        let (instructions, errors) = writer.finish();
        group.instructions = instructions;
        let reported = errors.into_iter().map(|(_, error)| error);
        result.err().into_iter().chain(reported).collect()
    }

    pub const fn frame(&mut self) -> RenderFrame<'_> {
        RenderFrame {
            root: self.root,
            groups: &self.groups,
            textures: &mut self.textures,
            resolution: 1.0,
            counters: Counters {
                triangulations: 0,
                glyph_rasterizations: 0,
            },
        }
    }
}

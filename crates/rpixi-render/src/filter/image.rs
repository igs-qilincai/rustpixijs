//! A frame that shows nothing but a texture with filters.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    ElementDesc, ElementKey, Filter, GeometryRef, InstructionSet, InstructionWriter, NodeId,
    NodeState, RenderGroup, RenderGroupId, RenderGroups, SectionKind, Texture, TextureLayout,
};
use rpixi_core::shapes::Rectangle;

/// The size of a texture, from the top left corner.
pub(crate) fn area_of(layout: &TextureLayout) -> Rectangle {
    Rectangle::new(0.0, 0.0, layout.orig.width, layout.orig.height)
}

pub(crate) fn groups(
    texture: &Texture,
    layout: &TextureLayout,
    filters: &[Filter],
) -> Option<(RenderGroups, RenderGroupId)> {
    let area = area_of(layout);
    let mut writer = InstructionWriter::new(InstructionSet::default());
    writer.begin_node(NodeState::new(NodeId::default()));
    let filters = SectionKind::Filter {
        filters: filters.into(),
    };
    let section = writer.begin_section(filters).ok()?;
    let geometry = GeometryRef::Quad {
        rect: layout.trim.unwrap_or(area),
        uvs: layout.uvs,
    };
    let element = ElementDesc {
        texture: Some(texture.source()),
        ..ElementDesc::new(ElementKey(0), geometry)
    };
    writer.element(&element).ok()?;
    writer.end_section().ok()?;
    writer.end_node();
    let (mut instructions, _) = writer.finish();
    let mut bounds = Bounds::default();
    bounds.add_rect(&area, None);
    instructions.set_section_bounds(section, bounds, Bounds::default());
    let mut groups = RenderGroups::default();
    let root = groups.insert(RenderGroup {
        instructions,
        ..RenderGroup::default()
    });
    Some((groups, root))
}

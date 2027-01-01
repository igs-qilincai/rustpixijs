// Follows the Spine Runtimes 4.3.17 spine-ts/spine-pixi-v8/src/Spine.ts (see LICENSE).

use rpixi_core::interface::{NodeId, Placement, SceneError};
use rpixi_core::scene::Scene;
use spine2d::{AttachmentData, Skeleton};

use crate::spine::bone_matrix;
use crate::{Spine, SpineError};

/// How a node follows its slot, see [`Spine::add_slot_object`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotObjectOptions {
    /// Hides the node while the slot has no attachment.
    pub follow_attachment: bool,
    /// Multiplies the node's tint by the colors of the skeleton and slot. Off by default.
    pub follow_slot_color: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SlotObject {
    pub slot: usize,
    pub child: NodeId,
    options: SlotObjectOptions,
}

impl SlotObject {
    /// Where the pose puts the node.
    pub fn placement(&self, skeleton: &Skeleton) -> Placement {
        let hidden = Placement {
            visible: false,
            ..Placement::default()
        };
        let Some(slot) = skeleton.slots().get(self.slot) else {
            return hidden;
        };
        let bone = skeleton.bones().get(slot.bone_index());
        let Some(bone) = bone.filter(|bone| bone.is_active()) else {
            return hidden;
        };
        let (color, applied) = (skeleton.color(), slot.applied_color());
        let alpha = (color[3] * applied[3]).clamp(0.0, 1.0);
        let tint = if self.options.follow_slot_color {
            std::array::from_fn(|i| (255.0 * color[i] * applied[i]) as u8)
        } else {
            [255; 3]
        };
        let has_attachment = slot.applied_attachment().is_some();
        Placement {
            transform: bone_matrix(bone),
            tint,
            alpha,
            visible: alpha > 0.0 && (has_attachment || !self.options.follow_attachment),
        }
    }
}

/// The clipping attachment that a slot shows, and the slot that it ends with.
pub(crate) fn clipping_of(
    skeleton: &Skeleton,
    slot: usize,
) -> Option<(&AttachmentData, Option<usize>)> {
    let slot = skeleton.slots().get(slot)?;
    let bone = skeleton.bones().get(slot.bone_index())?;
    match slot.applied_attachment()? {
        attachment @ AttachmentData::Clipping(clip) if bone.is_active() => {
            Some((attachment, clip.end_slot_index()))
        }
        _ => None,
    }
}

impl Spine {
    /// Draws a node right after a slot, and moves, turns, scales and fades it along with that slot. It becomes a child of
    /// `node`, which has the skeleton.
    ///
    /// Its own transform, tint and alpha apply on top of those of the slot. A slot has one such node at most: another one takes
    /// its place. A node can only be in one slot, and leaves it with [`Spine::remove_slot_object`] or when it gets another
    /// parent.
    pub fn add_slot_object(
        scene: &mut Scene,
        node: NodeId,
        slot: usize,
        child: NodeId,
        options: SlotObjectOptions,
    ) -> Result<(), SpineError> {
        let spine = spine_of(scene, node)?;
        if slot >= spine.skeleton.slots().len() {
            return Err(SpineError::UnknownSlot(slot.to_string()));
        }
        let previous = spine.slot_object(slot);
        scene.add_child(node, child)?;
        if let Some(previous) = previous.filter(|previous| *previous != child) {
            detach_from(scene, node, previous)?;
        }
        let objects = &mut spine_of(scene, node)?.objects;
        objects.retain(|object| object.slot != slot && object.child != child);
        objects.push(SlotObject {
            slot,
            child,
            options,
        });
        Ok(())
    }

    /// Takes the node out of a slot and out of the scene, without deleting it. Returns the node, if there was one.
    pub fn remove_slot_object(
        scene: &mut Scene,
        node: NodeId,
        slot: usize,
    ) -> Result<Option<NodeId>, SpineError> {
        let spine = spine_of(scene, node)?;
        let Some(child) = spine.slot_object(slot) else {
            return Ok(None);
        };
        spine.objects.retain(|object| object.slot != slot);
        detach_from(scene, node, child)?;
        Ok(Some(child))
    }

    /// The node that was added to a slot.
    pub fn slot_object(&self, slot: usize) -> Option<NodeId> {
        let object = self.objects.iter().find(|object| object.slot == slot)?;
        Some(object.child)
    }
}

/// Leaves it alone if it has another parent by now.
fn detach_from(scene: &mut Scene, parent: NodeId, child: NodeId) -> Result<(), SceneError> {
    if scene.parent(child) == Some(parent) {
        scene.detach(child)?;
    }
    Ok(())
}

fn spine_of(scene: &mut Scene, node: NodeId) -> Result<&mut Spine, SpineError> {
    scene
        .view_mut(node)
        .ok_or_else(|| SpineError::InvalidArgument(format!("{node:?} has no skeleton")))
}

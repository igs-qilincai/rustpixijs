// Follows the Spine Runtimes 4.3.17 spine-ts/spine-pixi-v8/src (Spine.ts and SpinePipe.ts), see LICENSE.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    BlendMode, ElementKey, EmitContext, NodeId, PrepareContext, Structure, UpdateContext,
    ValidateContext, View,
};
use rpixi_core::math::Point;
use spine2d::{AttachmentData, Skeleton};

use crate::bounds::measure;
use crate::slot_objects::clipping_of;
use crate::{Spine, SpineError};

/// What a skeleton draws, in order. The render group only has to be built again if this changes, or an index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The next of the meshes.
    Mesh {
        slot: usize,
        vertices: usize,
        indices: usize,
        blend: BlendMode,
    },
    Object {
        slot: usize,
        child: NodeId,
        /// Position in `Plan::clips`.
        clip: Option<usize>,
    },
}

/// An outline around the node of a slot.
#[derive(Clone, Debug)]
struct Clip {
    key: ElementKey,
    outline: Vec<Point>,
}

/// What a skeleton draws in the present pose.
#[derive(Default)]
pub(crate) struct Plan {
    steps: Vec<Step>,
    clips: Vec<Clip>,
    /// Those of the last call of `validate`.
    shown: Shown,
}

#[derive(Default)]
struct Shown {
    steps: Vec<Step>,
    indices: Vec<u32>,
    two_color: bool,
}

impl Spine {
    /// Puts the nodes in the slots between the meshes.
    fn plan(&mut self) {
        let mut plan = std::mem::take(&mut self.plan);
        plan.steps.clear();
        plan.clips.clear();
        let (skeleton, objects) = (&self.skeleton, &self.objects);
        let mut elements = self.elements().peekable();
        // The slot with the outline, and the one that it ends with.
        let mut clip: Option<(usize, Option<usize>)> = None;
        for &slot in skeleton.draw_order() {
            let key = ElementKey(slot as u64);
            if let Some(element) = elements.next_if(|element| element.key == key) {
                plan.steps.push(Step::Mesh {
                    slot,
                    vertices: element.geometry.vertex_count(),
                    indices: element.geometry.index_count(),
                    blend: element.blend,
                });
            }
            if objects.is_empty() {
                continue;
            }
            if let Some(object) = objects.iter().find(|object| object.slot == slot) {
                let outline = clip.and_then(|(slot, _)| outline_of(skeleton, slot));
                let clip = outline.map(|outline| {
                    // The slots have the keys before these.
                    let key = ElementKey((skeleton.slots().len() + slot) as u64);
                    plan.clips.push(Clip { key, outline });
                    plan.clips.len() - 1
                });
                let child = object.child;
                plan.steps.push(Step::Object { slot, child, clip });
            }
            if clip.is_some_and(|(_, end)| end == Some(slot)) {
                clip = None;
            }
            // As for the meshes, one that starts inside of another has no effect.
            if clip.is_none() {
                clip = clipping_of(skeleton, slot).map(|(_, end)| (slot, end));
            }
        }
        drop(elements);
        self.plan = plan;
    }
}

/// The outline of a clipping attachment. `None` if it has no area. Inverse ones cannot be told to the renderer.
fn outline_of(skeleton: &Skeleton, slot: usize) -> Option<Vec<Point>> {
    let (attachment, _) = clipping_of(skeleton, slot)?;
    if matches!(attachment, AttachmentData::Clipping(clip) if clip.inverse()) {
        return None;
    }
    let vertices = attachment.compute_world_vertices(skeleton, slot)?;
    let points = vertices.as_chunks::<2>().0.iter();
    let points: Vec<_> = points.map(|&[x, y]| Point::new(x, y)).collect();
    (points.len() > 2).then_some(points)
}

impl View for Spine {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.refresh();
        // Someone may have given them another parent.
        let children = ctx.children();
        self.objects
            .retain(|object| children.contains(&object.child));
        for object in &self.objects {
            if let Err(error) = ctx.place_child(object.child, object.placement(&self.skeleton)) {
                ctx.report(error);
            }
        }
        if self.data.atlas.textures().is_empty() && !self.meshes.indices().is_empty() {
            ctx.report(SpineError::NoTextures);
        }
        self.plan();
    }

    /// The bounding box attachments, or if there is none, the whole images of all slots, even where they are clipped or
    /// transparent.
    fn bounds(&self) -> Bounds {
        if let Some(rect) = self.fixed_bounds {
            let mut bounds = Bounds::default();
            bounds.add_rect(&rect, None);
            return bounds;
        }
        self.bounds
            .borrow_mut()
            .get_or_insert_with(|| measure(&self.data.atlas, &self.skeleton))
            .clone()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        let Plan { steps, shown, .. } = &mut self.plan;
        let indices = self.meshes.indices();
        if shown.steps == *steps && shown.indices == indices && shown.two_color == self.two_color {
            return Structure::Unchanged;
        }
        shown.steps.clone_from(steps);
        shown.indices.clear();
        shown.indices.extend_from_slice(indices);
        shown.two_color = self.two_color;
        Structure::Changed
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        let mut elements = self.elements();
        for step in &self.plan.steps {
            match *step {
                Step::Mesh { .. } => {
                    if let Some(element) = elements.next() {
                        ctx.element(&element);
                    }
                }
                Step::Object { child, clip, .. } => {
                    let clip = clip.and_then(|index| self.plan.clips.get(index));
                    if let Some(clip) = clip {
                        ctx.begin_polygon_mask(clip.key, &clip.outline);
                    }
                    ctx.child(child);
                    if clip.is_some() {
                        ctx.end_section();
                    }
                }
            }
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        for element in self.elements() {
            ctx.element(&element);
        }
        for clip in &self.plan.clips {
            ctx.polygon_mask(clip.key, &clip.outline);
        }
    }

    fn default_label(&self) -> Option<&'static str> {
        Some("Spine")
    }

    fn accepts_children(&self) -> bool {
        true
    }
}

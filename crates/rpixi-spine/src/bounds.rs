// Follows Spine Runtimes 4.3.17 spine-ts/spine-pixi-v8/src/Spine.ts and
// spine-ts/spine-core/src/Skeleton.ts (see LICENSE).

use rpixi_core::bounds::Bounds;
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;
use spine2d::{
    AtlasRegion, AttachmentData, Physics, RegionAttachmentData, Skeleton, SkeletonClipper,
};

use crate::spine::{bone_matrix, invalid};
use crate::{Spine, SpineAtlas, SpineData, SpineError};

/// What [`SpineData::sample_bounds`] measures. Defaults to the setup pose with the default skin, without clipping.
#[derive(Clone, Copy, Debug)]
pub struct BoundsOptions<'a> {
    /// Skins worn together, as in [`Spine::set_skins`].
    pub skins: &'a [&'a str],
    /// Samples this animation once, from time zero up to (but excluding) its duration.
    pub animation: Option<&'a str>,
    /// Seconds between samples. Defaults to 0.05.
    pub time_step: f32,
    /// Exclude geometry cut away by clipping attachments.
    pub clipping: bool,
}

impl Default for BoundsOptions<'_> {
    fn default() -> Self {
        Self {
            skins: &[],
            animation: None,
            time_step: 0.05,
            clipping: false,
        }
    }
}

impl SpineData {
    /// Measures image and mesh attachments including transparent ones. Returns [`Rectangle::EMPTY`] for no geometry.
    /// Each call uses an independent skeleton, so it cannot change a running animation. The result can be shared
    /// between nodes using [`Spine::set_fixed_bounds`].
    ///
    /// An animation must have a positive finite sampling interval and fit within one million samples.
    /// As in the Pixi integration, motion between samples can extend beyond the measured area.
    pub fn sample_bounds(&self, options: BoundsOptions<'_>) -> Result<Rectangle, SpineError> {
        let mut pose = Spine::new(self);
        pose.set_skins(options.skins)?;
        pose.skeleton.setup_pose();
        let mut samples = 1;
        if let Some(animation) = options.animation {
            let duration = self
                .animations()
                .find(|(name, _)| *name == animation)
                .ok_or_else(|| SpineError::UnknownAnimation(animation.to_owned()))?
                .1;
            let count = (duration / options.time_step).ceil();
            if !options.time_step.is_finite()
                || options.time_step <= 0.0
                || !(0.0..=1_000_000.0).contains(&count)
            {
                return Err(SpineError::InvalidArgument(
                    "invalid bounds sampling interval or too many samples".into(),
                ));
            }
            samples = (count as usize).max(1);
            pose.play(0, animation, false)?;
        }
        let mut areas = Areas::default();
        let mut clipper = options.clipping.then(SkeletonClipper::new);
        for sample in 0..samples {
            let dt = if sample == 0 { 0.0 } else { options.time_step };
            pose.state.update(dt);
            pose.state.try_apply(&mut pose.skeleton).map_err(invalid)?;
            pose.skeleton.update(dt);
            pose.skeleton.update_world_transform(Physics::Update);
            areas.include(&self.atlas, &pose.skeleton, clipper.as_mut());
        }
        Ok(areas.images.rectangle())
    }
}

impl Spine {
    /// Overrides this view's bounds with a fixed rectangle in skeleton space. Pass `None` to follow the pose again.
    /// This does not affect [`Self::visible_bounds`] or polygon [`Self::hit_test`].
    pub fn set_fixed_bounds(&mut self, bounds: Option<Rectangle>) {
        self.fixed_bounds = bounds;
    }
}

/// The box around all bounding box attachments, or if there is none, around the images of all slots, even where they are
/// clipped or transparent.
pub(crate) fn measure(atlas: &SpineAtlas, skeleton: &Skeleton) -> Bounds {
    let mut areas = Areas {
        boxes: Some(Bounds::default()),
        ..Areas::default()
    };
    areas.include(atlas, skeleton, None);
    areas.boxes.filter(Bounds::is_valid).unwrap_or(areas.images)
}

#[derive(Default)]
struct Areas {
    boxes: Option<Bounds>,
    images: Bounds,
    vertices: Vec<f32>,
    path: String,
}

impl Areas {
    fn include(
        &mut self,
        atlas: &SpineAtlas,
        skeleton: &Skeleton,
        mut clipper: Option<&mut SkeletonClipper>,
    ) {
        let mut end = None;
        for &index in skeleton.draw_order() {
            let Some(slot) = skeleton.slots().get(index) else {
                continue;
            };
            let Some(bone) = skeleton.bones().get(slot.bone_index()) else {
                continue;
            };
            let attachment = slot.applied_attachment().filter(|_| bone.is_active());
            match attachment {
                Some(AttachmentData::Region(region)) => {
                    let sequence = region.sequence();
                    let frame = slot.applied_sequence_index();
                    let name = sequence.resolve_path(region.path(), frame, &mut self.path);
                    // Its own y axis points up, like that of the bone.
                    let flip = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 0.0);
                    let mut transform = bone_matrix(bone);
                    transform.append(&flip);
                    let image = atlas.inner.find_region(name);
                    let vertices = corners(region, image).map(|corner| {
                        let Point { x, y } = transform.apply(corner);
                        [x, y]
                    });
                    add_image(
                        &mut self.images,
                        vertices.as_flattened(),
                        &[0, 1, 2, 2, 3, 0],
                        clipper.as_deref_mut(),
                    );
                }
                Some(item @ AttachmentData::Mesh(mesh)) => {
                    if item.compute_world_vertices_into(skeleton, index, &mut self.vertices) {
                        add_image(
                            &mut self.images,
                            &self.vertices,
                            mesh.triangles(),
                            clipper.as_deref_mut(),
                        );
                    }
                }
                Some(item @ AttachmentData::BoundingBox(_)) => {
                    if let Some(boxes) = &mut self.boxes
                        && item.compute_world_vertices_into(skeleton, index, &mut self.vertices)
                    {
                        boxes.add_vertex_data(&self.vertices, 0, self.vertices.len(), None);
                    }
                }
                Some(item @ AttachmentData::Clipping(mask)) => {
                    if let Some(clipper) = clipper.as_deref_mut() {
                        // A slot can end one clip and start the next.
                        if end == Some(index) {
                            clipper.clip_end();
                            end = None;
                        }
                        if item.compute_world_vertices_into(skeleton, index, &mut self.vertices)
                            && clipper.clip_start(&self.vertices, mask.convex(), mask.inverse())
                        {
                            end = mask.end_slot_index();
                        }
                        continue;
                    }
                }
                _ => {}
            }
            if end == Some(index)
                && let Some(clipper) = clipper.as_deref_mut()
            {
                clipper.clip_end();
                end = None;
            }
        }
        if let Some(clipper) = clipper {
            clipper.clip_end();
        }
    }
}

fn add_image(
    bounds: &mut Bounds,
    vertices: &[f32],
    triangles: &[u32],
    clipper: Option<&mut SkeletonClipper>,
) {
    let vertices = match clipper {
        Some(clipper) if clipper.is_clipping() => {
            if clipper.clip_triangles_positions(vertices, triangles) {
                clipper.clipped_vertices()
            } else {
                vertices
            }
        }
        _ => vertices,
    };
    bounds.add_vertex_data(vertices, 0, vertices.len(), None);
}

/// The corners of an image around its bone. `image` tells how much of it was transparent and is not in the atlas.
fn corners(region: &RegionAttachmentData, image: Option<&AtlasRegion>) -> [Point; 4] {
    let (width, height) = (region.width(), region.height());
    // The part of the image that is there, from 0 to 1.
    let (mut left, mut bottom, mut right, mut top) = (0.0, 0.0, 1.0, 1.0);
    if let Some(image) = image {
        let whole = [image.original_width(), image.original_height()];
        let [whole_width, whole_height] = whole.map(|size| size.max(1) as f32);
        let is_turned = matches!(image.degrees(), 90 | 270);
        let [packed_width, packed_height] = image.packed_size().map(|size| size as f32);
        let (packed_width, packed_height) = if is_turned {
            (packed_height, packed_width)
        } else {
            (packed_width, packed_height)
        };
        left = image.offset_x() / whole_width;
        bottom = image.offset_y() / whole_height;
        right = left + packed_width / whole_width;
        top = bottom + packed_height / whole_height;
    }
    let (sin, cos) = region.rotation().to_radians().sin_cos();
    [(left, bottom), (right, bottom), (right, top), (left, top)].map(|(x, y)| {
        let x = (x - 0.5) * width * region.scale_x();
        let y = (y - 0.5) * height * region.scale_y();
        Point::new(
            x * cos - y * sin + region.x(),
            x * sin + y * cos + region.y(),
        )
    })
}

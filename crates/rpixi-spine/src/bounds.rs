use rpixi_core::bounds::Bounds;
use rpixi_core::math::{Matrix, Point};
use spine2d::{AtlasRegion, AttachmentData, RegionAttachmentData, Skeleton};

use crate::SpineAtlas;
use crate::spine::bone_matrix;

/// The box around all bounding box attachments, or if there is none, around the images of all slots, even where they are
/// clipped or transparent.
pub(crate) fn measure(atlas: &SpineAtlas, skeleton: &Skeleton) -> Bounds {
    let (mut boxes, mut images) = (Bounds::default(), Bounds::default());
    let (mut vertices, mut path) = (Vec::new(), String::new());
    for (index, slot) in skeleton.slots().iter().enumerate() {
        let bone = skeleton.bones().get(slot.bone_index());
        let Some(bone) = bone.filter(|bone| bone.is_active()) else {
            continue;
        };
        let Some(attachment) = slot.applied_attachment() else {
            continue;
        };
        let bounds = match attachment {
            AttachmentData::Region(region) => {
                let sequence = region.sequence();
                let frame = slot.applied_sequence_index();
                let name = sequence.resolve_path(region.path(), frame, &mut path);
                // Its own y axis points up, like that of the bone.
                let flip = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 0.0);
                let mut transform = bone_matrix(bone);
                transform.append(&flip);
                let image = atlas.inner.find_region(name);
                for corner in corners(region, image) {
                    let Point { x, y } = transform.apply(corner);
                    images.add_vertex_data(&[x, y], 0, 2, None);
                }
                continue;
            }
            AttachmentData::Mesh(_) => &mut images,
            AttachmentData::BoundingBox(_) => &mut boxes,
            _ => continue,
        };
        if attachment.compute_world_vertices_into(skeleton, index, &mut vertices) {
            bounds.add_vertex_data(&vertices, 0, vertices.len(), None);
        }
    }
    if boxes.is_valid() { boxes } else { images }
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

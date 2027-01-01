use super::*;
use crate::interface::{TextureDescriptor, TextureFrame};
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn target(width: u32, height: u32, resolution: f32) -> (TextureLibrary, Texture) {
    let mut textures = TextureLibrary::default();
    let mut descriptor = TextureDescriptor::new(width, height);
    descriptor.resolution = resolution;
    let id = textures.create_target(descriptor).unwrap();
    (textures, id.into())
}

#[test]
fn default_margin_depends_on_original_logical_width() {
    let (textures, texture) = target(20, 8, 2.0);
    let full = TextureMatrix::new(&texture, &textures).unwrap();
    assert!(full.is_simple);
    assert_eq!(full.map_coord, Matrix::IDENTITY);
    assert_eq!(full.clamp_margin, 0.5);
    assert_eq!(full.clamp_offset, 0.0);
    assert_eq!(full.u_clamp_frame, [0.025, 0.0625, 0.975, 0.9375]);

    let mut part = TextureFrame {
        frame: Some(Rectangle::new(2.0, 1.0, 6.0, 2.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 10.0, 4.0)),
        trim: Some(Rectangle::new(1.0, 1.0, 6.0, 2.0)),
        ..TextureFrame::default()
    };
    texture.set_frame(part);
    let trimmed = TextureMatrix::new(&texture, &textures).unwrap();
    assert!(!trimmed.is_simple);
    assert_eq!(trimmed.clamp_margin, 0.5);
    part.orig.as_mut().unwrap().width = 9.99;
    texture.set_frame(part);
    let small = TextureMatrix::new(&texture, &textures).unwrap();
    assert_eq!(small.clamp_margin, 0.0);
    assert_eq!(small.u_clamp_frame, [0.2, 0.25, 0.8, 0.75]);
}

#[test]
fn trim_precedes_rotation_and_clamp_uses_source_pixels() {
    let (textures, texture) = target(128, 64, 2.0);
    texture.set_frame(TextureFrame {
        frame: Some(Rectangle::new(8.0, 4.0, 12.0, 8.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 16.0, 16.0)),
        trim: Some(Rectangle::new(4.0, 2.0, 8.0, 12.0)),
        rotate: GroupD8::S,
    });
    let matrix = TextureMatrix::with_clamp(&texture, &textures, -0.5, 1.5).unwrap();
    assert_eq!(matrix.u_clamp_offset, [1.5 / 128.0, 1.5 / 64.0]);
    assert_eq!(
        matrix.u_clamp_frame,
        [17.0 / 128.0, 9.0 / 64.0, 42.0 / 128.0, 26.0 / 64.0]
    );
    let mut uvs = [[0.25, 0.125], [0.75, 0.125], [0.75, 0.875], [0.25, 0.875]];
    matrix.multiply_uvs(&mut uvs);
    assert_eq!(uvs, textures.layout(&texture).unwrap().uvs);
    assert_eq!(uvs[0], [0.3125, 0.125]);
    assert_eq!(uvs[2], [0.125, 0.375]);
    let other = TextureMatrix::new(&texture, &textures).unwrap();
    assert_eq!(other.map_coord, matrix.map_coord);
    assert_eq!(other.u_clamp_offset, [0.0, 0.0]);
    assert_ne!(other.u_clamp_frame, matrix.u_clamp_frame);
}

#[test]
fn rotations_and_reflections_follow_the_layout() {
    let (textures, texture) = target(128, 64, 1.0);
    for index in 0..16 {
        texture.set_frame(TextureFrame {
            rotate: GroupD8::from_index(index).unwrap(),
            ..TextureFrame::default()
        });
        let matrix = TextureMatrix::new(&texture, &textures).unwrap();
        assert_eq!(matrix.is_simple, index == 0);
        let mut uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        matrix.multiply_uvs(&mut uvs);
        assert_eq!(uvs, textures.layout(&texture).unwrap().uvs, "{index}");
    }
}

#[test]
fn snapshots_follow_reuse_resize_resolution_and_destruction() {
    let (mut textures, texture) = target(32, 16, 1.0);
    let id = texture.source();
    let snapshot = TextureMatrix::new(&texture, &textures).unwrap();
    texture.clone().set_frame(TextureFrame {
        frame: Some(Rectangle::new(8.0, 0.0, 8.0, 8.0)),
        ..TextureFrame::default()
    });
    let left =
        |textures: &TextureLibrary| TextureMatrix::new(&texture, textures).unwrap().map_coord.tx;
    assert_eq!(left(&textures), 0.25);
    textures.resize_target(id, 64, 16).unwrap();
    assert_eq!(left(&textures), 0.125);
    textures.set_resolution(id, 2.0).unwrap();
    assert_eq!(left(&textures), 0.25);
    assert_eq!(snapshot.map_coord, Matrix::IDENTITY);
    textures.unload(id).unwrap();
    assert_eq!(left(&textures), 0.25);
    textures.destroy(id);
    assert!(TextureMatrix::new(&texture, &textures).is_none());
    assert!(TextureMatrix::with_clamp(&texture, &textures, 0.0, 1.0).is_none());
}

#[test]
fn signed_trim_extents_reverse_coordinates() {
    let (textures, texture) = target(32, 16, 1.0);
    for (width, height) in [(-32.0, 16.0), (32.0, -16.0), (-32.0, -16.0)] {
        let x = if width < 0.0 { 32.0 } else { 0.0 };
        let y = if height < 0.0 { 16.0 } else { 0.0 };
        texture.set_frame(TextureFrame {
            trim: Some(Rectangle::new(x, y, width, height)),
            ..TextureFrame::default()
        });
        let matrix = TextureMatrix::new(&texture, &textures).unwrap();
        let mut uvs = [[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]];
        matrix.multiply_uvs(&mut uvs);
        let start = [x / 32.0, y / 16.0];
        assert_eq!(uvs[0], start);
        assert_eq!(uvs[1], [0.5, if height < 0.0 { 0.75 } else { 0.25 }]);
        assert_eq!(uvs[2], [1.0 - start[0], 1.0 - start[1]]);
    }
}

#[test]
fn empty_trim_has_no_uv_mapping() {
    let (textures, texture) = target(16, 16, 1.0);
    for (width, height) in [(0.0, 1.0), (1.0, 0.0)] {
        texture.set_frame(TextureFrame {
            trim: Some(Rectangle::new(0.0, 0.0, width, height)),
            ..TextureFrame::default()
        });
        assert!(TextureMatrix::new(&texture, &textures).is_none());
    }
}

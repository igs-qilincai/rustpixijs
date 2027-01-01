use super::tests::{texture, update};
use super::*;
use crate::interface::TextureFrame;
use crate::scene::Scene;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn points(geometry: &Geometry, index: usize) -> Vec<[f32; 2]> {
    geometry.attributes[index].buffer.read(|bytes| {
        bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|bytes| bytemuck::pod_read_unaligned(bytes))
            .collect()
    })
}

fn order(geometry: &Geometry) -> Vec<u32> {
    geometry.indices.as_ref().unwrap().read(|bytes| {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_ne_bytes)
            .collect()
    })
}

#[test]
fn plane_grid_uses_two_triangles_per_cell_and_survives_texture_changes() {
    let plane = plane_geometry([50., 20.], [3, 2]).unwrap();
    assert_eq!(
        points(&plane, 0),
        [
            [0., 0.],
            [25., 0.],
            [50., 0.],
            [0., 20.],
            [25., 20.],
            [50., 20.]
        ]
    );
    assert_eq!(
        points(&plane, 1),
        [[0., 0.], [0.5, 0.], [1., 0.], [0., 1.], [0.5, 1.], [1., 1.]]
    );
    assert_eq!(order(&plane), [0, 1, 3, 1, 4, 3, 1, 2, 4, 2, 5, 4]);

    let mut scene = Scene::new();
    let image = texture(&mut scene);
    let plane = MeshPlane::new(image.clone(), &scene.textures).unwrap();
    let original = plane.mesh.geometry.clone();
    let root = scene.create_view(plane);
    update(&mut scene, root);
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., 0., 16., 8.)
    );
    image.set_frame(TextureFrame {
        frame: Some(Rectangle::new(0., 0., 4., 6.)),
        ..TextureFrame::default()
    });
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., 0., 4., 6.)
    );
    assert_eq!(points(&original, 0).last(), Some(&[4., 6.]));
    let plane = scene.view_mut::<MeshPlane>(root).unwrap();
    plane.auto_resize = false;
    plane.resize([12., 3.]).unwrap();
    image.set_frame(TextureFrame::default());
    update(&mut scene, root);
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., 0., 12., 3.)
    );
    scene.view_mut::<MeshPlane>(root).unwrap().auto_resize = true;
    update(&mut scene, root);
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., 0., 16., 8.)
    );
}

#[test]
fn grid_dimensions_are_checked_before_allocating() {
    for grid in [
        [1, 1],
        [2, 0],
        [0, 2],
        [u32::MAX, u32::MAX],
        [2, u32::MAX],
        [65535, 65535],
    ] {
        assert!(plane_geometry([5., 5.], grid).is_err());
    }
    assert!(plane_geometry([f32::NAN, 5.], [3, 3]).is_err());
}

#[test]
fn projected_grid_matches_perspective_not_affine_interpolation() {
    let corners = [[0., 30.], [128., 0.], [128., 128.], [0., 98.]].map(Point::from);
    let geometry = perspective_geometry(corners, [3, 3]).unwrap();
    let expected = [
        [0., 30.],
        [44.408165, 19.591837],
        [128., 0.],
        [0., 64.],
        [44.408165, 64.],
        [128., 64.],
        [0., 98.],
        [44.408165, 108.408165],
        [128., 128.],
    ];
    assert_eq!(points(&geometry, 0), expected);
    assert_eq!(points(&geometry, 1)[4], [0.5, 0.5]);
    let mut scene = Scene::new();
    let mut mesh = PerspectiveMesh::with_grid(texture(&mut scene), corners, [3, 3]).unwrap();
    assert!(mesh.contains_point(Point::new(4., 60.)));
    assert!(!mesh.contains_point(Point::new(4., 3.)));
    assert!(mesh.set_corners([Point::ZERO; 4]).is_err());
    assert_eq!(mesh.corners(), corners);
    assert_eq!(points(&mesh.mesh.geometry, 0), expected);
    mesh.set_corners([[0., 0.], [2., 0.], [2., 4.], [0., 4.]].map(Point::from))
        .unwrap();
    assert_eq!(points(&mesh.mesh.geometry, 0)[4], [1., 2.]);
}

#[test]
fn rope_width_and_repeat_follow_the_length_of_each_segment() {
    let path = [[0., 0.], [10., 0.], [10., 10.]].map(Point::from);
    let rope = rope_geometry(&path, 4., 2.).unwrap();
    assert_eq!(
        points(&rope, 0),
        [
            [0., -4.],
            [0., 4.],
            [12.828427, -2.828427],
            [7.1715727, 2.828427],
            [14., 10.],
            [6., 10.]
        ]
    );
    assert_eq!(
        points(&rope, 1),
        [
            [0., 0.],
            [0., 1.],
            [1.25, 0.],
            [1.25, 1.],
            [2.5, 0.],
            [2.5, 1.]
        ]
    );
    assert_eq!(order(&rope), [0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5]);
    let rope = rope_geometry(&path, 4., 0.).unwrap();
    assert_eq!(
        points(&rope, 1),
        [[0., 0.], [0., 1.], [0.5, 0.], [0.5, 1.], [1., 0.], [1., 1.]]
    );
}

#[test]
fn repeated_and_missing_rope_points_produce_finite_vertices() {
    for count in 0..=4 {
        for scale in [0., 1.] {
            let rope = rope_geometry(&vec![Point::splat(2.); count], 8., scale).unwrap();
            assert_eq!(points(&rope, 0), vec![[2., 2.]; count * 2]);
            assert!(points(&rope, 1).iter().flatten().all(|n| n.is_finite()));
            assert_eq!(order(&rope).len(), count.saturating_sub(1) * 6);
        }
    }
}

#[test]
fn a_rope_resizes_and_rebuilds_shared_buffers_when_the_path_changes() {
    let mut scene = Scene::new();
    let image = texture(&mut scene);
    let mut rope = MeshRope::new(
        image.clone(),
        &scene.textures,
        vec![Point::ZERO, Point::new(8., 0.)],
    )
    .unwrap();
    let shared = rope.mesh.geometry.clone();
    rope.texture_scale = 2.;
    let root = scene.create_view(rope);
    update(&mut scene, root);
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., -8., 8., 8.)
    );
    assert_eq!(
        scene
            .textures
            .get(image.source())
            .unwrap()
            .descriptor()
            .style
            .wrap,
        [crate::interface::WrapMode::Repeat; 3]
    );
    let rope = scene.view_mut::<MeshRope>(root).unwrap();
    rope.points.push(Point::new(24., 0.));
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., -8., 24., 8.)
    );
    assert_eq!(points(&shared, 1)[4], [1.5, 0.]);
    assert_eq!(order(&shared).len(), 12);
    let rope = scene.view_mut::<MeshRope>(root).unwrap();
    rope.auto_update = false;
    rope.points.truncate(2);
    update(&mut scene, root);
    assert_eq!(order(&shared).len(), 12);
    scene.view_mut::<MeshRope>(root).unwrap().refresh().unwrap();
    update(&mut scene, root);
    assert_eq!(order(&shared).len(), 6);
    scene.textures.set_resolution(image.source(), 2.).unwrap();
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., -4., 8., 4.)
    );
}

#[test]
fn regenerating_a_plane_does_not_overwrite_an_interleaved_buffer() {
    let mut scene = Scene::new();
    let mut plane = MeshPlane::new(texture(&mut scene), &scene.textures).unwrap();
    let buffer = plane.mesh.geometry.attributes[0].buffer.clone();
    plane.mesh.geometry.attributes[0].stride = 16;
    let version = buffer.revision();
    assert!(matches!(
        plane.resize([22., 9.]),
        Err(MeshError::ChangedLayout)
    ));
    assert_eq!(buffer.revision(), version);
}

#[test]
fn adding_a_point_to_a_stretched_rope_resizes_all_three_buffers() {
    let mut scene = Scene::new();
    let image = texture(&mut scene);
    let mut rope = MeshRope::new(
        image,
        &scene.textures,
        vec![Point::ZERO, Point::new(8., 0.)],
    )
    .unwrap();
    let shared = rope.mesh.geometry.clone();
    rope.points.push(Point::new(8., 16.));
    rope.refresh().unwrap();
    assert_eq!(points(&shared, 0).len(), 6);
    assert_eq!(
        points(&shared, 1),
        [[0., 0.], [0., 1.], [0.5, 0.], [0.5, 1.], [1., 0.], [1., 1.]]
    );
    assert_eq!(order(&shared), [0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5]);
    rope.points.clear();
    rope.refresh().unwrap();
    assert_eq!(vertex_count(&shared), 0);
    assert!(order(&shared).is_empty());
}

fn buffers(geometry: &Geometry) -> [&Buffer; 3] {
    [
        &geometry.attributes[0].buffer,
        &geometry.attributes[1].buffer,
        geometry.indices.as_ref().unwrap(),
    ]
}

#[test]
fn a_failed_rope_edit_leaves_all_buffers_and_revisions_untouched() {
    let mut scene = Scene::new();
    let image = texture(&mut scene);
    let mut rope = MeshRope::new(
        image,
        &scene.textures,
        vec![Point::ZERO, Point::new(8., 0.)],
    )
    .unwrap();
    let geometry = rope.mesh.geometry.clone();
    let snapshot =
        || buffers(&geometry).map(|buffer| (buffer.revision(), buffer.read(<[u8]>::to_vec)));
    let original = snapshot();
    rope.points.push(Point::new(12., 8.));
    for buffer in buffers(&geometry) {
        let result = buffer.read(|_| rope.refresh());
        assert!(matches!(
            result,
            Err(MeshError::Buffer(crate::interface::BufferError::InUse))
        ));
        assert_eq!(snapshot(), original);
    }
    rope.points.push(Point::new(f32::INFINITY, 1.));
    assert!(matches!(rope.refresh(), Err(MeshError::NonFinite)));
    assert_eq!(snapshot(), original);
    rope.points.pop();
    rope.refresh().unwrap();
    for (i, buffer) in buffers(&geometry).iter().enumerate() {
        assert_ne!(buffer.revision(), original[i].0);
    }
}

#[test]
fn a_singular_projection_leaves_all_buffer_revisions_untouched() {
    let mut scene = Scene::new();
    let mut mesh = PerspectiveMesh::new(texture(&mut scene));
    let geometry = mesh.mesh.geometry.clone();
    let snapshot = || buffers(&geometry).map(Buffer::revision);
    let original = snapshot();
    for corners in [
        [Point::ZERO; 4],
        [[0., 0.], [0., 1.], [1., 0.], [1., 1.]].map(Point::from),
        [Point::splat(f32::NAN); 4],
    ] {
        assert!(mesh.set_corners(corners).is_err());
        assert_eq!(snapshot(), original);
    }
    let shifted = mesh.corners().map(|p| Point::new(p.x + 10., p.y + 5.));
    geometry.attributes[0]
        .buffer
        .read(|_| assert!(mesh.set_corners(shifted).is_err()));
    assert_eq!(snapshot(), original);
    mesh.set_corners(shifted).unwrap();
    let next = snapshot();
    assert_ne!(next[0], original[0]);
    assert_eq!(next[1..], original[1..]);
}

#[test]
fn the_next_frame_retries_a_rope_update_blocked_by_a_reader() {
    for held in 0..3 {
        let mut scene = Scene::new();
        let image = texture(&mut scene);
        let rope = MeshRope::new(
            image,
            &scene.textures,
            vec![Point::ZERO, Point::new(8., 0.)],
        )
        .unwrap();
        let geometry = rope.mesh.geometry.clone();
        let original = buffers(&geometry).map(Buffer::revision);
        let root = scene.create_view(rope);
        update(&mut scene, root);
        let step = crate::interface::FrameInput {
            root,
            resolution: 1.,
            delta_ms: 0.,
        };
        scene
            .view_mut::<MeshRope>(root)
            .unwrap()
            .points
            .push(Point::new(16., 0.));
        let blocked = buffers(&geometry)[held].pending(None, |_, _| scene.update(&step));
        assert_eq!(blocked.errors.len(), 1);
        assert!(blocked.needs_frame);
        assert_eq!(buffers(&geometry).map(Buffer::revision), original);
        let next = update(&mut scene, root);
        assert!(!next.needs_frame);
        assert_eq!(
            scene.local_bounds(root).unwrap(),
            Bounds::new(0., -4., 16., 4.)
        );
        assert_eq!(order(&geometry).len(), 12);
        let settled = update(&mut scene, root);
        assert!(settled.rebuilt_groups.is_empty() && settled.updated_views.is_empty());
    }
}

#[test]
fn a_plane_resize_retries_when_its_vertices_are_available() {
    let mut scene = Scene::new();
    let image = texture(&mut scene);
    let plane = MeshPlane::new(image.clone(), &scene.textures).unwrap();
    let positions = plane.mesh.geometry.attributes[0].buffer.clone();
    let original = positions.revision();
    let root = scene.create_view(plane);
    update(&mut scene, root);
    let step = crate::interface::FrameInput {
        root,
        resolution: 1.,
        delta_ms: 0.,
    };
    scene.textures.set_resolution(image.source(), 2.).unwrap();
    let blocked = positions.read(|_| scene.update(&step));
    assert_eq!(blocked.errors.len(), 1);
    assert!(blocked.needs_frame);
    assert_eq!(positions.revision(), original);
    assert!(!update(&mut scene, root).needs_frame);
    assert_ne!(positions.revision(), original);
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., 0., 8., 4.)
    );
    assert!(!update(&mut scene, root).needs_frame);
}

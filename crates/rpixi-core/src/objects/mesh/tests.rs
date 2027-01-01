// Includes destruction and tint from PixiJS v8.24.0 src/scene/mesh/__tests__/Mesh.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use super::*;
use crate::interface::{
    FrameInput, FrameReport, NodeId, ShaderSource, TextureDescriptor, TextureFrame,
};
use crate::math::GroupD8;
use crate::scene::Scene;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const LIST: [[f32; 2]; 6] = [
    [0., 0.],
    [10., 0.],
    [0., 10.],
    [30., 0.],
    [40., 0.],
    [30., 10.],
];
const STRIP: [[f32; 2]; 4] = [[0., 0.], [10., 0.], [0., 10.], [10., 10.]];
const UV: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]];

fn triangles(topology: Topology, positions: &[[f32; 2]], indices: Option<&[u32]>) -> Mesh {
    let mut geometry = mesh_geometry(positions, &vec![[0., 0.]; positions.len()], indices);
    geometry.topology = topology;
    Mesh::from_geometry(geometry)
}

#[test]
fn no_triangle_bridges_two_lists_of_three_vertices() {
    for order in [None, Some(&[0, 1, 2, 3, 4, 5][..])] {
        let mesh = triangles(Topology::TriangleList, &LIST, order);
        assert!(mesh.contains_point(Point::new(2.5, 2.5)));
        assert!(mesh.contains_point(Point::new(32.5, 2.5)));
        assert!(!mesh.contains_point(Point::new(15.5, 2.5)));
    }
}

#[test]
fn both_halves_of_the_strip_are_covered() {
    for order in [None, Some(&[0, 1, 2, 3][..])] {
        let mesh = triangles(Topology::TriangleStrip, &STRIP, order);
        assert!(mesh.contains_point(Point::new(1.5, 1.5)));
        assert!(mesh.contains_point(Point::new(8.5, 8.5)));
        assert!(!mesh.contains_point(Point::new(10.5, 8.5)));
    }
}

#[test]
fn a_strip_alternates_winding_and_restarts_after_the_cut() {
    let order = [0, 1, 2, 3, 4, u32::MAX, 5, 4, 3, 2];
    let mesh = triangles(Topology::TriangleStrip, &LIST, Some(&order));
    let mut faces = Vec::new();
    triangles::triangles(&mesh.geometry, 0..10, |face| {
        faces.push(face);
        false
    });
    assert_eq!(
        faces,
        [[0, 1, 2], [2, 1, 3], [2, 3, 4], [5, 4, 3], [3, 4, 2]]
    );
    let mesh = triangles(
        Topology::TriangleStrip,
        &LIST,
        Some(&[0, 1, 2, u32::MAX, 3, 4, 5]),
    );
    assert!(!mesh.contains_point(Point::new(15.5, 2.5)));
    assert!(mesh.contains_point(Point::new(32.5, 2.5)));
}

#[test]
fn bounds_do_not_turn_invalid_or_collapsed_faces_into_hits() {
    for order in [
        &[1, 1, 1][..],
        &[0, 1, 1],
        &[0, 1, 3],
        &[0, 1, 6],
        &[0, 1, u32::MAX],
        &[0, 1],
        &[0, 1, 2, 0, 1, 99],
    ] {
        let mesh = triangles(Topology::TriangleList, &LIST, Some(order));
        assert!(!mesh.contains_point(Point::new(1., 0.)));
        assert!(!mesh.contains_point(Point::new(1., 1.)));
    }
    let mesh = triangles(Topology::TriangleList, &LIST, Some(&[0, 2, 1]));
    assert!(mesh.contains_point(Point::new(1., 0.)));
    assert!(mesh.contains_point(Point::new(0., 0.)));
    assert!(!mesh.contains_point(Point::new(f32::NAN, 0.)));
    let mesh = triangles(Topology::LineStrip, &STRIP, None);
    assert!(!mesh.contains_point(Point::new(1., 1.)));
}

#[test]
fn hits_use_strided_positions_and_the_same_subset_as_the_gpu() {
    let mut mesh = triangles(Topology::TriangleList, &LIST, None);
    let data: Vec<_> = LIST
        .map(|[x, y]| [100., x, y, 2.])
        .into_iter()
        .flatten()
        .collect();
    let a = &mut mesh.geometry.attributes[0];
    a.buffer
        .replace(bytemuck::cast_slice(&data).to_vec())
        .unwrap();
    a.format = VertexFormat::Float32x3;
    a.offset = 4;
    a.stride = 16;
    assert_eq!(mesh.bounds(), Bounds::new(0., 0., 40., 10.));
    mesh.geometry.count = Some(3);
    let left = Point::new(1., 1.);
    let right = Point::new(31., 1.);
    assert!(mesh.contains_point(left));
    assert!(!mesh.contains_point(right));
    mesh.start = 3;
    assert!(!mesh.contains_point(left));
    assert!(mesh.contains_point(right));
    mesh.count = Some(2);
    assert!(!mesh.contains_point(right));
    mesh.count = None;
    mesh.geometry.instance_count = Some(0);
    assert!(!mesh.contains_point(right));
}

pub(super) fn update(scene: &mut Scene, root: NodeId) -> FrameReport {
    let report = scene.update(&FrameInput {
        root,
        resolution: 1.,
        delta_ms: 0.,
    });
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    report
}

pub(super) fn texture(scene: &mut Scene) -> Texture {
    scene
        .textures
        .create_target(TextureDescriptor::new(16, 8))
        .unwrap()
        .into()
}

fn quad() -> Geometry {
    mesh_geometry(&STRIP, &UV, Some(&[0, 1, 2, 2, 1, 3]))
}

fn batch(scene: &Scene) -> GeometryRef<'_> {
    scene
        .render_groups()
        .iter()
        .next()
        .unwrap()
        .1
        .instructions
        .element(0)
        .unwrap()
        .geometry
}

#[test]
fn size_is_only_one_of_the_batching_conditions() {
    let mut scene = Scene::new();
    let mut mesh = Mesh::new(
        mesh_geometry(&[[0.; 2]; 100], &[[0.; 2]; 100], None),
        texture(&mut scene),
    );
    assert!(mesh.batched());
    mesh.geometry = mesh_geometry(&[[0.; 2]; 101], &[[0.; 2]; 101], None);
    assert!(!mesh.batched());
    mesh.batch_mode = BatchMode::Batch;
    assert!(mesh.batched());
    mesh.geometry.instance_count = Some(1);
    assert!(!mesh.batched());
    mesh.geometry.instance_count = None;
    mesh.state.culling = true;
    assert!(!mesh.batched());
    mesh.state.culling = false;
    mesh.state.depth_test = true;
    assert!(!mesh.batched());
    mesh.state.depth_test = false;
    mesh.shader = Some(Shader::new(ShaderSource::new("example", "")));
    assert!(!mesh.batched());
    mesh.shader = None;
    mesh.batch_mode = BatchMode::NoBatch;
    assert!(!mesh.batched());
}

#[test]
fn shared_frame_changes_map_original_uvs_again_and_follow_source_size() {
    let mut scene = Scene::new();
    let image = texture(&mut scene);
    let root = scene.create_view(Mesh::new(quad(), image.clone()));
    update(&mut scene, root);
    assert_eq!(batch(&scene).vertex(0).unwrap().1, [0., 0.]);
    image.set_frame(TextureFrame {
        frame: Some(Rectangle::new(4., 2., 8., 4.)),
        rotate: GroupD8::S,
        ..TextureFrame::default()
    });
    assert!(update(&mut scene, root).rebuilt_groups.is_empty());
    assert_eq!(batch(&scene).vertex(0).unwrap().1, [0.75, 0.25]);
    assert_eq!(batch(&scene).vertex(1).unwrap().1, [0.75, 0.75]);
    scene.textures.set_resolution(image.source(), 0.5).unwrap();
    assert!(update(&mut scene, root).rebuilt_groups.is_empty());
    assert_eq!(batch(&scene).vertex(0).unwrap().1, [0.375, 0.125]);
    scene.textures.destroy(image.source());
    assert!(!update(&mut scene, root).rebuilt_groups.is_empty());
    assert!(matches!(
        scene.view::<Mesh>(root).unwrap().draw,
        Draw::Empty
    ));
}

#[test]
fn updates_patch_vertices_and_rebuild_indices_then_forget_replaced_buffers() {
    let mut scene = Scene::new();
    let image = texture(&mut scene);
    let geometry = quad();
    let positions = &geometry.attributes[0].buffer;
    let uvs = &geometry.attributes[1].buffer;
    let indices = geometry.indices.as_ref().unwrap();
    let root = scene.create_view(Mesh::new(geometry.clone(), image.clone()));
    update(&mut scene, root);
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(0., 0., 10., 10.)
    );
    positions.write(0, &(-5_f32).to_ne_bytes()).unwrap();
    uvs.write(0, &0.5_f32.to_ne_bytes()).unwrap();
    assert_eq!(
        scene.local_bounds(root).unwrap(),
        Bounds::new(-5., 0., 10., 10.)
    );
    assert_eq!(update(&mut scene, root).updated_views, [root]);
    assert_eq!(batch(&scene).vertex(0), Some(([-5., 0.], [0.5, 0.])));
    indices.write(0, &3_u32.to_ne_bytes()).unwrap();
    assert!(!update(&mut scene, root).rebuilt_groups.is_empty());
    let next = texture(&mut scene);
    let mesh = scene.view_mut::<Mesh>(root).unwrap();
    mesh.geometry = quad();
    mesh.texture = Some(next);
    update(&mut scene, root);
    positions.write(0, &42_f32.to_ne_bytes()).unwrap();
    indices.write(0, &7_u32.to_ne_bytes()).unwrap();
    image.set_frame(TextureFrame::default());
    let report = update(&mut scene, root);
    assert!(report.updated_views.is_empty() && report.rebuilt_groups.is_empty());
}

#[test]
fn tint_and_destroy_leave_the_texture_to_its_owner() {
    for mode in [BatchMode::Auto, BatchMode::NoBatch] {
        let mut scene = Scene::new();
        let image = texture(&mut scene);
        let mut mesh = Mesh::new(quad(), image.clone());
        let position = mesh.geometry.attributes[0].buffer.downgrade();
        mesh.batch_mode = mode;
        let root = scene.create_view(mesh);
        scene.set_tint(root, [255, 0, 0]).unwrap();
        assert_eq!(scene.tint(root), [255, 0, 0]);
        update(&mut scene, root);
        scene.destroy(root).unwrap();
        assert!(scene.textures.contains(image.source()));
        assert!(!position.is_alive());
    }
}

#[test]
fn invalid_buffer_layouts_do_not_draw_or_hit() {
    let mut bad = vec![];
    for stride in [4, 10, 256] {
        let mut geometry = quad();
        geometry.attributes[0].stride = stride;
        bad.push(geometry);
    }
    let mut offset = quad();
    offset.attributes[1].offset = 2;
    bad.push(offset);
    let mut indices = quad();
    let buffer = indices.indices.as_mut().unwrap();
    *buffer = Buffer::new(BufferUsage::Vertex, buffer.read(<[u8]>::to_vec));
    bad.push(indices);
    let mut position = quad();
    let buffer = &mut position.attributes[0].buffer;
    *buffer = Buffer::new(BufferUsage::Index, buffer.read(<[u8]>::to_vec));
    bad.push(position);
    for geometry in bad {
        assert_eq!(draw_range(&geometry, 0, None), (0..0, 0));
        let mut scene = Scene::new();
        let mesh = Mesh::new(geometry, texture(&mut scene));
        assert!(!mesh.batched());
        assert!(!mesh.contains_point(Point::new(1., 1.)));
        assert_eq!(mesh.bounds(), Bounds::default());
        let root = scene.create_view(mesh);
        for mode in [BatchMode::Auto, BatchMode::NoBatch] {
            scene.view_mut::<Mesh>(root).unwrap().batch_mode = mode;
            update(&mut scene, root);
            assert!(matches!(
                scene.view::<Mesh>(root).unwrap().draw,
                Draw::Empty
            ));
        }
    }
}

#[test]
fn removing_one_observer_keeps_the_other_mesh_up_to_date() {
    let mut scene = Scene::new();
    let texture = texture(&mut scene);
    let root = scene.create(crate::interface::NodeKind::Container);
    let geometry = quad();
    let positions = geometry.attributes[0].buffer.clone();
    let first = scene.create_view(Mesh::new(geometry.clone(), texture.clone()));
    let second = scene.create_view(Mesh::new(geometry, texture));
    scene.add_child(root, first).unwrap();
    scene.add_child(root, second).unwrap();
    update(&mut scene, root);
    positions.write(0, &(-4_f32).to_ne_bytes()).unwrap();
    let updated = update(&mut scene, root).updated_views;
    assert_eq!(updated.len(), 2);
    assert!(updated.contains(&first) && updated.contains(&second));
    for node in [first, second] {
        assert_eq!(
            scene.local_bounds(node).unwrap(),
            Bounds::new(-4., 0., 10., 10.)
        );
    }
    scene.destroy(first).unwrap();
    update(&mut scene, root);
    positions.write(0, &(-8_f32).to_ne_bytes()).unwrap();
    assert_eq!(update(&mut scene, root).updated_views, [second]);
    assert_eq!(batch(&scene).vertex(0).unwrap().0, [-8., 0.]);
}

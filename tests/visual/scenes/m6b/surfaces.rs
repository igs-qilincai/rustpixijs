// Ported from PixiJS v8.24.0 tests/visual/scenes/mesh/{meshplane,meshrope,geometry-from-path,
// perspective-mesh,sprite-sheet-mesh}.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::assets::Spritesheet;
use rpixi::{Mesh, MeshError, MeshPlane, MeshRope, PerspectiveMesh, mesh_geometry};
use rpixi_core::graphics::{GraphicsPath, build_geometry_from_path};
use rpixi_core::interface::{NodeKind, Texture};
use rpixi_core::math::Point;

use super::{Scene, SceneContext, SceneError, add};

pub const PATH: Scene = Scene::new("geometry-from-path", |cx| Box::pin(path(cx)));
pub const PLANE: Scene = Scene::new("meshplane", |cx| Box::pin(plane(cx)));
pub const ROPE: Scene = Scene::new("meshrope", |cx| Box::pin(rope(cx)));
pub const PERSPECTIVE: Scene = Scene::new("perspective-mesh", |cx| Box::pin(perspective(cx)));
pub const SHEET: Scene = Scene::new("sprite-sheet-mesh", |cx| Box::pin(sheet(cx)));

fn failed(error: MeshError) -> SceneError {
    SceneError::Engine(error.to_string())
}

async fn plane(cx: &mut SceneContext) -> Result<(), SceneError> {
    let first: Texture = cx
        .stage
        .load("/tests/utils/assets/textures/bunny.png")
        .await?;
    let second: Texture = cx
        .stage
        .load("/tests/utils/assets/textures/texture.png")
        .await?;
    let mesh =
        MeshPlane::with_grid(first, &cx.stage.scene().textures, [100, 100]).map_err(failed)?;
    let node = add(cx, mesh)?;
    cx.stage.render()?;
    let plane = cx
        .stage
        .scene()
        .view_mut::<MeshPlane>(node)
        .ok_or_else(|| SceneError::Engine("the plane was removed".into()))?;
    plane.mesh.texture = Some(second);
    Ok(())
}

async fn perspective(cx: &mut SceneContext) -> Result<(), SceneError> {
    let image: Texture = cx.stage.load("bg_scene_rotate.jpg").await?;
    let corners = [[0., 30.], [128., 0.], [128., 128.], [0., 98.]].map(Point::from);
    let mesh = PerspectiveMesh::with_grid(image, corners, [10, 10]).map_err(failed)?;
    add(cx, mesh)?;
    Ok(())
}

async fn rope(cx: &mut SceneContext) -> Result<(), SceneError> {
    let image: Texture = cx.stage.load("/examples/assets/snake.png").await?;
    let step = 918. / 20.;
    let points = (0..20)
        .map(|i| Point::new((f64::from(i) * step) as f32, 0.))
        .collect();
    let mesh = MeshRope::new(image, &cx.stage.scene().textures, points).map_err(failed)?;
    let parent = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    scene.set_scale(parent, [0.15, 0.15])?;
    scene.set_position(parent, [0., 115.])?;
    scene.set_angle(parent, -45.)?;
    let node = scene.create_view(mesh);
    scene.add_child(parent, node)?;
    let rope = scene
        .view_mut::<MeshRope>(node)
        .ok_or_else(|| SceneError::Engine("the rope was removed".into()))?;
    for (i, p) in rope.points.iter_mut().enumerate() {
        let i = i as f64;
        p.y = ((i * 0.5 + 0.1).sin() * 30.) as f32;
        p.x = (i * step + (i * 0.3 + 0.1).cos() * 20.) as f32;
    }
    Ok(())
}

async fn sheet(cx: &mut SceneContext) -> Result<(), SceneError> {
    let sheet: Rc<Spritesheet> = cx.stage.load("building1.json").await?;
    let star = sheet
        .texture("star1.png")
        .ok_or_else(|| SceneError::Engine("the spritesheet has no star".into()))?;
    let points = [[0., 0.], [100., 0.], [100., 100.], [0., 100.]]
        .map(Point::from)
        .to_vec();
    let textures = &cx.stage.scene().textures;
    let plane = MeshPlane::with_grid(star.clone(), textures, [20, 20]).map_err(failed)?;
    let rope = MeshRope::new(star.clone(), textures, points).map_err(failed)?;
    add(cx, plane)?;
    add(cx, rope)?;
    Ok(())
}

async fn path(cx: &mut SceneContext) -> Result<(), SceneError> {
    let mut path = GraphicsPath::new();
    path.rect(0., 0., 64., 64.).rect(64., 64., 64., 64.);
    let triangles = build_geometry_from_path(&path, None);
    let geometry = mesh_geometry(
        &triangles.positions,
        &triangles.uvs,
        Some(&triangles.indices),
    );
    let mesh = Mesh::new(geometry, cx.stage.white()?);
    add(cx, mesh)?;
    Ok(())
}

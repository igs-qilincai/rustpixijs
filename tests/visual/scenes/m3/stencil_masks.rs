// Ported from PixiJS v8.24.0 tests/visual/scenes/mask/alpha-mask-multiple-render-to-texture.scene.ts,
// circle-mask.scene.ts, layer-mask.scene.ts, nested-mask.scene.ts, stencil-inverse-mask.scene.ts, stencil-mask.scene.ts
// and stroke-mask.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::assets::{TextureOptions, UnresolvedAsset};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Mask, NodeKind, StrokeStyle, Texture};
use rpixi_core::scene::Sprite;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SEVERAL: Scene = Scene::new("alpha-mask-multiple-render-to-texture", |cx| {
    Box::pin(several(cx))
});
pub const CIRCLE: Scene = Scene::new("circle-mask", |cx| Box::pin(circle(cx)));
pub const LAYERS: Scene = Scene::new("layer-mask", |cx| Box::pin(layers(cx)));
pub const NESTED: Scene = Scene::new("nested-mask", |cx| Box::pin(nested(cx)));
pub const INVERSE: Scene = Scene::new("stencil-inverse-mask", |cx| Box::pin(star(cx, true)));
pub const STAR: Scene = Scene::new("stencil-mask", |cx| Box::pin(star(cx, false)));
pub const STROKE: Scene = Scene::new("stroke-mask", |cx| Box::pin(stroke(cx)));

fn rect(area: [f32; 4], color: u32) -> Graphics {
    let [x, y, width, height] = area;
    let graphics = Graphics::new();
    graphics.rect(x, y, width, height).fill(color);
    graphics
}

async fn several(cx: &mut SceneContext) -> Result<(), SceneError> {
    // In contrast to what the comment in the original says, these masks are in the stencil.
    for (place, color, mask, mask_place) in [
        ([2.0, 5.0], 0x00cc66, [50.0, 40.0], [5.0, 10.0]),
        ([60.0, 5.0], 0x3388ff, [35.0, 55.0], [68.0, 8.0]),
    ] {
        let square = cx.stage.add(rect([0.0, 0.0, 60.0, 60.0], color))?;
        let [width, height] = mask;
        let mask = cx.stage.add(rect([0.0, 0.0, width, height], 0xffffff))?;
        let scene = cx.stage.scene();
        scene.set_position(square, place)?;
        scene.set_position(mask, mask_place)?;
        scene.set_mask(square, Some(Mask::new(mask)))?;
    }
    Ok(())
}

async fn circle(cx: &mut SceneContext) -> Result<(), SceneError> {
    let square = Graphics::new();
    square
        .rect(0.0, 0.0, 128.0, 128.0)
        .fill("red")
        .stroke(StrokeStyle {
            alignment: 1.0,
            ..StrokeStyle::new(20.0, 0x00ff00)
        });
    let circle = Graphics::new();
    circle.circle(64.0, 64.0, 64.0).fill(0xffffff);
    let square = cx.stage.add(square)?;
    let circle = cx.stage.add(circle)?;
    Ok(cx.stage.scene().set_mask(square, Some(Mask::new(circle)))?)
}

async fn layers(cx: &mut SceneContext) -> Result<(), SceneError> {
    const SIDE: f32 = 108.0;
    const BORDER: f32 = 4.0;
    const RADIUS: f32 = 4.0;
    let panel = |border: u32, inside: u32| {
        let inner = SIDE - BORDER * 2.0;
        let graphics = Graphics::new();
        graphics
            .round_rect(0.0, 0.0, SIDE, SIDE, RADIUS + BORDER)
            .fill(border)
            .round_rect(BORDER, BORDER, inner, inner, RADIUS)
            .fill(inside);
        graphics
    };
    let wrapper = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    scene.set_position(wrapper, [10.0, 10.0])?;
    let mask = scene.create(panel(0xff0000, 0xffffff));
    let background = scene.create(panel(0xffffff, 0x0000ff));
    let outside = scene.create(rect([0.0, 0.0, 1000.0, 20.0], 0x00ff00));
    for child in [mask, background, outside] {
        scene.add_child(wrapper, child)?;
    }
    Ok(scene.set_mask(wrapper, Some(Mask::new(mask)))?)
}

async fn nested(cx: &mut SceneContext) -> Result<(), SceneError> {
    let options = TextureOptions::default().with_resolution(0.5);
    let photo = UnresolvedAsset::from("profile-abel@0.5x.jpg").with_data(options);
    let photo: Texture = cx.stage.load(photo).await?;
    let circle: Texture = cx.stage.load("blurredCircle.png").await?;
    let root = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    scene.set_position(root, [(128.0 - 75.0) / 2.0; 2])?;
    let container = scene.create(NodeKind::Container);
    let outer_mask = scene.create(rect([0.0, 0.0, 75.0, 75.0], 0x0000ff));
    scene.add_child(root, container)?;
    scene.add_child(root, outer_mask)?;
    let photo = scene.create(Sprite::new(photo));
    let inner_mask = scene.create(rect([0.0, 0.0, 100.0, 100.0], 0xff0000));
    let circle = scene.create(Sprite::new(circle));
    for child in [photo, inner_mask, circle] {
        scene.add_child(container, child)?;
    }
    scene.set_mask(container, Some(Mask::new(outer_mask)))?;
    Ok(scene.set_mask(photo, Some(Mask::new(inner_mask)))?)
}

async fn star(cx: &mut SceneContext, inverse: bool) -> Result<(), SceneError> {
    let container = cx.stage.add(NodeKind::Container)?;
    let star = Graphics::new();
    star.star(120.0, 120.0, 5, 100.0, 0.0, 0.0).fill("yellow");
    let star = cx.stage.add(star)?;
    let scene = cx.stage.scene();
    let square = scene.create(rect([0.0, 0.0, 100.0, 100.0], 0xff0000));
    scene.add_child(container, square)?;
    if inverse {
        let green = Graphics::new();
        green.rect(10.0, 10.0, 80.0, 80.0).fill("green");
        let green = scene.create(green);
        scene.add_child(container, green)?;
    }
    scene.set_width(star, 80.0)?;
    scene.set_height(star, 80.0)?;
    let mask = Mask {
        inverse,
        ..Mask::new(star)
    };
    Ok(scene.set_mask(container, Some(mask))?)
}

async fn stroke(cx: &mut SceneContext) -> Result<(), SceneError> {
    let square = cx.stage.add(rect([0.0, 0.0, 128.0, 128.0], 0xff0000))?;
    let ring = Graphics::new();
    ring.circle(64.0, 64.0, 50.0)
        .stroke(StrokeStyle::new(20.0, 0xffffff));
    let ring = cx.stage.add(ring)?;
    Ok(cx.stage.scene().set_mask(square, Some(Mask::new(ring)))?)
}

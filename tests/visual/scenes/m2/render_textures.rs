// Ported from PixiJS v8.24.0 tests/visual/scenes/textures (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{FillStyle, Texture, TextureDescriptor, TextureSpace};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use super::{graphics, render_into, textured};
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const CANVAS: Scene = Scene::new("canvas-texture", |cx| Box::pin(async { canvas(cx) }));
pub const MIPMAP: Scene = Scene::new("mipmap-render-texture", |cx| Box::pin(async { mipmap(cx) }));
pub const MSAA_REOPEN: Scene = Scene::new("msaa-reopen-clear-false", |cx| {
    Box::pin(async { msaa_reopen(cx) })
});
pub const RENDER_TEXTURE: Scene = Scene::new("render-texture", |cx| Box::pin(render_texture(cx)));

/// Canvases are pixels here.
fn canvas(cx: &mut SceneContext) -> Result<(), SceneError> {
    let textures = &mut cx.stage.scene().textures;
    let descriptor = TextureDescriptor::new(16, 16);
    let source = textures.create(descriptor, vec![0; 16 * 16 * 4])?;
    let texture = Texture::from(source);
    let pixels = (0..32 * 32).flat_map(|index| {
        let is_red = index % 32 < 16 && index / 32 < 16;
        if is_red { [255, 0, 0, 255] } else { [0; 4] }
    });
    textures.replace(source, 32, 32, pixels.collect())?;
    let rect = cx.stage.add(graphics(|g| {
        g.rect(0.0, 0.0, 128.0, 128.0)
            .fill(textured(&texture, TextureSpace::Global));
    }))?;
    cx.stage.scene().set_position(rect, [8.0, 8.0])?;
    Ok(())
}

fn mipmap(cx: &mut SceneContext) -> Result<(), SceneError> {
    let descriptor = TextureDescriptor {
        generate_mipmaps: true,
        mip_level_count: 8,
        ..TextureDescriptor::new(128, 128)
    };
    let scene = cx.stage.scene();
    let target = scene.textures.create_target(descriptor)?;
    let stars = scene.create(graphics(|g| {
        g.translate(40.0, 40.0);
        for (x, y, color) in [
            (0.0, 0.0, "red"),
            (40.0, 0.0, "green"),
            (20.0, 40.0, "blue"),
        ] {
            g.star(x, y, 6, 40.0, 25.0, 0.0).fill(color);
        }
    }));
    render_into(&mut cx.stage, stars, target, Some([0.0; 4]))?;
    let sprite = cx.stage.add(Sprite::new(target))?;
    cx.stage.scene().set_scale(sprite, [0.5, 0.5])?;
    cx.stage.scene().set_position(sprite, [35.0, 35.0])?;
    Ok(())
}

/// Upstream forces a path of its own for GPUs that draw in tiles. Here, there is only one.
fn msaa_reopen(cx: &mut SceneContext) -> Result<(), SceneError> {
    let scene = cx.stage.scene();
    let target = scene.textures.create_target(TextureDescriptor {
        antialias: true,
        ..TextureDescriptor::new(128, 128)
    })?;
    let star = scene.create(graphics(|g| {
        g.star(0.0, 0.0, 5, 40.0, 20.0, 0.0).fill("red");
    }));
    let circle = scene.create(graphics(|g| {
        g.circle(0.0, 0.0, 30.0).fill(FillStyle::new("blue", 0.7));
    }));
    let triangle = scene.create(graphics(|g| {
        g.poly([0.0, 0.0, 60.0, 20.0, 10.0, 50.0], true)
            .fill(FillStyle::new("green", 0.7));
    }));
    for (node, position, clear) in [
        (star, [45.0, 45.0], Some([0.0; 4])),
        (circle, [80.0, 70.0], None),
        (triangle, [50.0, 60.0], None),
    ] {
        cx.stage.scene().set_position(node, position)?;
        render_into(&mut cx.stage, node, target, clear)?;
    }
    cx.stage.add(Sprite::new(target)).map(drop)
}

async fn render_texture(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("profile-abel@0.5x.jpg").await?;
    let background = cx.stage.add(Sprite::new(texture))?;
    let scene = cx.stage.scene();
    scene.set_size(background, [128.0, 128.0])?;
    let circle = scene.create(graphics(|g| {
        g.circle(0.0, 0.0, 50.0).fill(0xff0000);
    }));
    scene.set_position(circle, [50.0, 50.0])?;
    let target = scene
        .textures
        .create_target(TextureDescriptor::new(100, 100))?;
    render_into(&mut cx.stage, circle, target, Some([0.0; 4]))?;
    let mut sprite = Sprite::new(target);
    sprite.set_anchor(Point::new(0.5, 0.5));
    let sprite = cx.stage.add(sprite)?;
    cx.stage.scene().set_position(sprite, [64.0, 64.0])?;
    Ok(())
}

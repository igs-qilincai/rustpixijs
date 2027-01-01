// Ported from PixiJS v8.24.0 tests/visual/scenes/sprite/sprite.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::assets::{TextureOptions, UnresolvedAsset};
use rpixi_core::interface::{SamplerStyle, ScaleMode, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::filter::AlphaFilter;

use super::set_filters;
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const SCENE: Scene = Scene::new("sprite", |cx| Box::pin(build(cx)));

async fn build(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let bunny: Texture = stage.load("bunny.png").await?;
    let sharp: Texture = stage.load("bunny.1.png").await?;
    let options = TextureOptions::default().with_resolution(1.0);
    let photo = UnresolvedAsset::from("profile-abel@2x.jpg").with_data(options);
    let photo: Texture = stage.load(photo).await?;
    let style = SamplerStyle {
        mag_filter: ScaleMode::Nearest,
        min_filter: ScaleMode::Nearest,
        mipmap_filter: ScaleMode::Nearest,
        ..SamplerStyle::default()
    };
    stage.scene().textures.set_style(sharp.source(), style)?;

    stage.add(Sprite::new(bunny.clone()))?;
    let transparent = stage.add(Sprite::new(bunny.clone()))?;
    let scene = stage.scene();
    let size = scene.size(transparent)?;
    scene.set_position(transparent, [size.x, 0.0])?;
    scene.set_alpha(transparent, 0.5)?;

    let mut x = size.x * 2.0;
    for texture in [sharp, bunny.clone()] {
        let large = stage.add(Sprite::new(texture))?;
        let scene = stage.scene();
        scene.set_position(large, [x, 0.0])?;
        scene.set_scale(large, [3.0, 3.0])?;
        x += scene.width(large)?;
    }

    let mut turned = Sprite::new(bunny.clone());
    turned.set_anchor(Point::new(0.5, 0.5));
    let turned = stage.add(turned)?;
    let scene = stage.scene();
    scene.set_angle(turned, 45.0)?;
    scene.set_tint(turned, [255, 0, 0])?;
    scene.set_position(turned, [size.x, size.y * 2.0])?;

    let photo = stage.add(Sprite::new(photo))?;
    let scene = stage.scene();
    scene.set_position(photo, [0.0, 64.0])?;
    scene.set_scale(photo, [0.5, 1.0])?;

    let skewed = stage.add(Sprite::new(bunny))?;
    let scene = stage.scene();
    scene.set_skew(skewed, [0.2, 0.5])?;
    scene.set_pivot(skewed, [size.x / 2.0, size.y / 2.0])?;
    scene.set_position(skewed, [64.0, 64.0])?;
    scene.set_scale(skewed, [2.0, 2.0])?;
    set_filters(scene, skewed, [AlphaFilter::new(0.5).filter()])
}

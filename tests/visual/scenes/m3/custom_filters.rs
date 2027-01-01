// Ported from PixiJS v8.24.0 tests/visual/scenes/filters/clip-top-viewport/*.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{
    Filter, FilterProgram, FilterResolution, Shader, ShaderSource, Texture,
};
use rpixi_core::scene::Sprite;

use super::set_filters;
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const CLIPPED: Scene = Scene::new("clip-to-viewport", |cx| {
    Box::pin(async {
        let filter = Filter {
            resolution: FilterResolution::Fixed(2.0),
            ..circle(cx).await?
        };
        add_board(cx, filter).await
    })
});

pub const NOT_CLIPPED: Scene = Scene::new("do-not-clip-to-viewport", |cx| {
    Box::pin(async {
        let filter = Filter {
            clip_to_viewport: false,
            ..circle(cx).await?
        };
        add_board(cx, filter).await
    })
});

/// The shader that upstream wrote for WebGPU, without any change.
async fn circle(cx: &SceneContext) -> Result<Filter, SceneError> {
    const PATH: &str = "tests/visual/scenes/filters/clip-top-viewport/circle.wgsl";
    let wgsl = cx.assets.load_upstream(PATH).await?;
    let wgsl = String::from_utf8_lossy(&wgsl);
    let source = ShaderSource::with_entry_points("circle", wgsl, "mainVertex", "mainFragment");
    Ok(Filter::new(FilterProgram::Shader(Shader::new(source))))
}

async fn add_board(cx: &mut SceneContext, filter: Filter) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("chessboard.webp").await?;
    let sprite = cx.stage.add(Sprite::new(texture))?;
    let scene = cx.stage.scene();
    scene.set_width(sprite, 128.0)?;
    scene.set_height(sprite, 128.0)?;
    scene.set_position(sprite, [-64.0, 0.0])?;
    set_filters(scene, sprite, [filter])
}

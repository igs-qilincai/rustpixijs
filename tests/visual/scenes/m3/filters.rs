// Ported from PixiJS v8.24.0 tests/visual/scenes/filters/*.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    Filter, FilterAntialias, NodeKind, RenderOptions, RenderTarget, Texture, TextureDescriptor,
    TextureFrame,
};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::{AlphaFilter, BlurFilter, BlurOptions, ColorMatrixFilter};

use super::set_filters;
use crate::engine::{SceneError, Setup};
use crate::rpixi::{RpixiStage, background};
use crate::scene::{Scene, SceneContext};

pub const ALPHA: Scene = Scene::new("alpha-filter", |cx| Box::pin(alpha(cx)));
pub const ANTIALIAS: Scene = Scene::new("anitalias-filter", |cx| Box::pin(antialias(cx)));
pub const AREA: Scene = Scene::new("filter-area", |cx| Box::pin(area(cx)));
pub const BLUR: Scene = Scene::new("blur-filter", |cx| {
    Box::pin(async { blur(&mut cx.stage, false) })
});
pub const BLUR_LEGACY: Scene = Scene::new("blur-filter-legacy", |cx| {
    Box::pin(async { blur(&mut cx.stage, true) })
});
pub const DISABLED: Scene = Scene::new("disabled-filters", |cx| Box::pin(disabled(cx)));
pub const NESTED: Scene = Scene::new("nested-filters", |cx| Box::pin(nested(cx)));
pub const NESTED_2: Scene = Scene::new("nested-filters-2", |cx| Box::pin(nested_2(cx)));
pub const RENDER_TEXTURE: Scene =
    Scene::new("filter-render-textures", |cx| Box::pin(render_texture(cx)));
pub const SCREEN_EDGE: Scene = Scene::new("screen-edge-blur", |cx| Box::pin(screen_edge(cx)))
    .setup(Setup::sized(SIZE as u32, SIZE as u32));

pub fn hue(degrees: f32) -> Filter {
    let filter = ColorMatrixFilter::new();
    filter.hue(degrees, true);
    filter.filter()
}

async fn alpha(cx: &mut SceneContext) -> Result<(), SceneError> {
    let container = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    for start in [0.0, 50.0] {
        let graphics = Graphics::new();
        graphics.rect(start, start, 100.0, 100.0).fill("orange");
        let rect = scene.create(graphics);
        scene.add_child(container, rect)?;
    }
    set_filters(scene, container, [AlphaFilter::new(0.5).filter()])
}

async fn antialias(cx: &mut SceneContext) -> Result<(), SceneError> {
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, 100.0, 100.0).fill(0xffff00);
    graphics.circle(50.0, 50.0, 30.0).fill("red");
    let node = cx.stage.add(graphics)?;
    cx.stage.scene().set_position(node, [14.0, 14.0])?;

    // The reference was made before there was another way to blur.
    let options = BlurOptions {
        legacy: true,
        ..BlurOptions::default()
    };
    let blur = BlurFilter::with_options(8.0, options);
    let color = ColorMatrixFilter::new();
    color.greyscale(0.5, true);
    let filters = [
        blur.filter(),
        color.filter(),
        AlphaFilter::new(0.5).filter(),
    ]
    .map(|filter| Filter {
        antialias: FilterAntialias::On,
        ..filter
    });
    set_filters(cx.stage.scene(), node, filters)
}

async fn area(cx: &mut SceneContext) -> Result<(), SceneError> {
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, 100.0, 100.0).fill("orange");
    let rect = cx.stage.add(graphics)?;
    let scene = cx.stage.scene();
    scene.set_position(rect, [30.0, 0.0])?;
    set_filters(scene, rect, [hue(90.0)])?;
    let mut effects = scene.effects(rect).cloned().unwrap_or_default();
    effects.filter_area = Some(Rectangle::new(50.0, 50.0, 50.0, 50.0));
    Ok(scene.set_effects(rect, effects)?)
}

fn blur(stage: &mut RpixiStage, legacy: bool) -> Result<(), SceneError> {
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, 50.0, 50.0).fill(0x000000);
    graphics.rect(25.0, 25.0, 50.0, 50.0).fill(0xffffff);
    let node = stage.add(graphics)?;
    stage.scene().set_position(node, [26.5, 26.5])?;
    let options = BlurOptions {
        legacy,
        ..BlurOptions::default()
    };
    let blur = BlurFilter::with_options(15.0, options);
    blur.set_quality(3);
    set_filters(stage.scene(), node, [blur.filter()])
}

async fn disabled(cx: &mut SceneContext) -> Result<(), SceneError> {
    const PADDING: f32 = 12.0;
    let texture: Texture = cx.stage.load("bunny.png").await?;
    for index in 0..2 {
        let sprite = cx.stage.add(Sprite::new(texture.clone()))?;
        let scene = cx.stage.scene();
        let size = scene.size(sprite)?;
        let left = (128.0 - 2.0 * size.x - PADDING) * 0.5;
        let x = left + index as f32 * (size.x + PADDING);
        scene.set_position(sprite, [x, (128.0 - size.y) * 0.5])?;
        let filters = [
            Filter {
                enabled: index == 0,
                ..BlurFilter::new(5.0).filter()
            },
            Filter {
                enabled: index == 1,
                ..hue(45.0)
            },
        ];
        set_filters(scene, sprite, filters)?;
    }
    Ok(())
}

async fn nested(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let container = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    let filter = hue(90.0);
    let large = scene.create(Sprite::new(texture.clone()));
    scene.add_child(container, large)?;
    scene.set_width(large, 100.0)?;
    scene.set_height(large, 100.0)?;
    set_filters(scene, large, [filter.clone()])?;
    let small = scene.create(Sprite::new(texture));
    scene.add_child(container, small)?;
    scene.set_position(small, [64.0, 64.0])?;
    set_filters(scene, container, [filter])
}

async fn nested_2(cx: &mut SceneContext) -> Result<(), SceneError> {
    let container = cx.stage.add(NodeKind::Container)?;
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let scene = cx.stage.scene();
    for index in 0..25 {
        let bunny = scene.create(Sprite::new(texture.clone()));
        scene.set_position(bunny, [(index % 5 * 20) as f32, (index / 5 * 20) as f32])?;
        let parent = scene.create(NodeKind::Container);
        scene.add_child(parent, bunny)?;
        scene.add_child(container, parent)?;
        if index % 2 == 0 {
            set_filters(scene, parent, [hue(90.0)])?;
        }
    }
    scene.set_position(container, [64.0, 64.0])?;
    let pivot = [
        scene.width(container)? / 2.0,
        scene.height(container)? / 2.0,
    ];
    scene.set_pivot(container, pivot)?;
    set_filters(scene, container, [ColorMatrixFilter::new().filter()])
}

async fn render_texture(cx: &mut SceneContext) -> Result<(), SceneError> {
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, 50.0, 50.0).fill("orange");
    let scene = cx.stage.scene();
    let rect = scene.create(graphics);
    set_filters(scene, rect, [hue(90.0)])?;

    let source = scene
        .textures
        .create_target(TextureDescriptor::new(128, 128))?;
    let frame = TextureFrame {
        frame: Some(Rectangle::new(50.0, 50.0, 50.0, 50.0)),
        ..TextureFrame::default()
    };
    let options = RenderOptions {
        target: RenderTarget::from(&Texture::new(source, frame)),
        clear: Some(background(&Setup::DEFAULT)),
        transform: None,
    };
    cx.stage.app.context().render(rect, &options)?;
    cx.stage.add(Sprite::new(source))?;
    Ok(())
}

const SIZE: f32 = 100.0;

/// The screen is no power of two, so the textures of the filter have its size and not that of a power of two. Their
/// edges are then those of the picture, and nothing transparent gets into it.
async fn screen_edge(cx: &mut SceneContext) -> Result<(), SceneError> {
    const HALF: f32 = SIZE / 2.0;
    let graphics = Graphics::new();
    graphics.rect(0.0, 0.0, HALF, HALF).fill(0xff3b30);
    graphics.rect(HALF, 0.0, HALF, HALF).fill(0x34c759);
    graphics.rect(0.0, HALF, HALF, HALF).fill(0x007aff);
    graphics.rect(HALF, HALF, HALF, HALF).fill(0xffcc00);
    let node = cx.stage.add(graphics)?;
    let blur = BlurFilter::new(16.0);
    blur.set_repeat_edge_pixels(true);
    set_filters(cx.stage.scene(), node, [blur.filter()])
}

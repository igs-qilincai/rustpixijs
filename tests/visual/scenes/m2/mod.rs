//! M2: graphics.

use rpixi_core::color::Color;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, NodeId, Paint, RenderOptions,
    RenderTarget, Texture, TextureId, TextureSpace, View, WrapMode,
};
use rpixi_core::math::Point;

use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

/// A scene that consists of one [`Graphics`].
macro_rules! drawing {
    ($id:literal, |$g:ident| $draw:expr) => {
        $crate::scene::Scene::new($id, |cx: &mut $crate::scene::SceneContext| {
            Box::pin(async {
                let $g = rpixi_core::graphics::Graphics::new();
                $draw;
                cx.stage.add($g).map(drop)
            })
        })
    };
}

/// The same with the texture that most upstream scenes use.
macro_rules! bunny_drawing {
    ($id:literal, |$g:ident, $bunny:ident| $draw:expr) => {
        $crate::scene::Scene::new($id, |cx: &mut $crate::scene::SceneContext| {
            Box::pin(async {
                let $bunny: rpixi_core::interface::Texture = cx.stage.load("bunny.png").await?;
                let $g = rpixi_core::graphics::Graphics::new();
                $draw;
                cx.stage.add($g).map(drop)
            })
        })
    };
}

mod blend_modes;
mod containers;
mod gradients;
mod paths;
mod patterns;
mod render_textures;
mod shapes;
mod smooth;
mod strokes;
mod svg;

pub const SCENES: &[Scene] = &[
    containers::ALPHA_TINT,
    containers::ORIGIN,
    containers::RENDER_GROUP_TINT,
    containers::RENDER_GROUP,
    containers::RENDER_LAYER,
    blend_modes::ADD_ERASE_ALPHA,
    blend_modes::MAX,
    blend_modes::MIN,
    smooth::BASIC_SHAPES,
    smooth::CAP_TYPES,
    smooth::DASHED_LINE,
    smooth::FILL_AA,
    smooth::HOLES,
    smooth::JOIN_TYPES,
    smooth::MAGNIFIED,
    smooth::NO_BATCH,
    smooth::SCALE,
    smooth::STROKE_ALIGNMENT,
    smooth::TEXTURE_FILL,
    paths::ARC_COUNTERCLOCKWISE,
    paths::ARC_TO_SVG,
    paths::BEGIN_PATH,
    paths::BEZIER,
    shapes::BLEND,
    shapes::CHAMFER_RECT_TRANSFORM,
    shapes::CIRCLE_BLACK,
    shapes::CIRCLE_CLONE,
    shapes::CIRCLE,
    paths::CLOSE_PATH_CURVES,
    shapes::COLOR_ALPHA,
    paths::COMPLEX_PATH,
    shapes::ROTATE,
    shapes::SAVE_RESTORE_NESTED,
    shapes::SAVE_RESTORE,
    shapes::SCALE,
    shapes::TRANSLATE,
    paths::EARCUT,
    shapes::ELLIPSE_STROKE,
    shapes::ELLIPSE,
    shapes::EXTRAS,
    shapes::FILL_ALPHA,
    shapes::FILL_CUT,
    patterns::GLOBAL_MULTI,
    patterns::LOCAL_STROKE,
    patterns::LOCAL,
    patterns::NO_REPEAT,
    patterns::RECT_VS_CIRCLE,
    patterns::REPEAT_X,
    patterns::REPEAT_Y,
    patterns::REPEAT,
    patterns::ROTATE,
    patterns::SCALE,
    patterns::SKEW,
    patterns::TRANSLATE,
    patterns::TEXTURE_FRAME,
    patterns::TEXTURE_GLOBAL,
    patterns::TEXTURE_LOCAL_SHAPES,
    patterns::TEXTURE_LOCAL,
    patterns::TEXTURE_ROTATED_FRAME,
    shapes::FILLET_RECT_NEGATIVE,
    patterns::FILLS,
    gradients::LINEAR_DIAGONAL,
    gradients::LINEAR_GLOBAL_MULTI,
    gradients::LINEAR_LOCAL_MULTI,
    gradients::MIRROR_REPEAT,
    gradients::MULTI_STOP_LOCAL,
    gradients::RADIAL_DONUT,
    gradients::RADIAL_ELLIPTICAL,
    gradients::RADIAL_GLOBAL_MULTI,
    gradients::RADIAL_LARGE_RADIUS,
    gradients::RADIAL_OFFSET_GLOBAL,
    gradients::RADIAL_OFFSET,
    gradients::RADIAL_ROTATION,
    gradients::RADIAL,
    gradients::STROKE_PATH,
    gradients::GRADIENTS,
    shapes::HOLES,
    paths::LINES_ARC,
    paths::ODDSIZE_POLYGON,
    paths::PATH_REUSE,
    strokes::PIXEL_LINE,
    shapes::POLY,
    gradients::RECT_FILLS_COMPARE,
    patterns::RECT_FILLS_COMPARE,
    patterns::RECT_FILLS,
    strokes::RECT_ALIGNMENT,
    strokes::RECT,
    shapes::RECT,
    shapes::REGULAR_POLY,
    shapes::REGULAR_POLY_ROTATION,
    shapes::ROUND_RECT,
    shapes::ROUND_SHAPE,
    shapes::SHARED_CONTEXT,
    shapes::STAR,
    strokes::ALIGNMENT_EXTREME,
    strokes::ALPHA,
    strokes::CAP,
    strokes::DEFAULT_WIDTH,
    gradients::STROKE_GLOBAL,
    gradients::STROKE_RADIAL_GLOBAL,
    gradients::STROKE_RADIAL_LOCAL,
    gradients::STROKE,
    strokes::JOIN,
    strokes::MITER_LIMIT,
    patterns::STROKE_PATTERN_GLOBAL_MULTI,
    patterns::STROKE_PATTERN,
    strokes::PIXEL_LINE_ALIGNMENT,
    patterns::STROKE_TEXTURE_GLOBAL,
    patterns::STROKE_TEXTURE_LOCAL,
    patterns::STROKE_TEXTURE,
    patterns::TEXTURE_DEFAULT_ARGS,
    patterns::TEXTURE_METHOD,
    patterns::TEXTURE_NATURAL_SIZE,
    patterns::TEXTURE,
    patterns::TILE,
    shapes::TINT,
    paths::TWO_CIRCLES,
    paths::V7_COMPLEX,
    paths::V7_SIMPLE,
    svg::FILL_RULE_COMPARISON,
    svg::EVENODD_BASIC,
    svg::MULTIPLE_HOLES,
    svg::NESTED_HOLES,
    svg::NONZERO_BASIC,
    svg::STAR_EVENODD,
    svg::STAR_NONZERO,
    svg::GRADIENT_BUG,
    svg::GRADIENT,
    svg::GRAPHICS_CONTEXT,
    svg::POLYGON_POLYLINE,
    svg::RADIAL_GRADIENT,
    svg::TEXTURE,
    svg::SVG,
    render_textures::CANVAS,
    render_textures::MIPMAP,
    render_textures::MSAA_REOPEN,
    render_textures::RENDER_TEXTURE,
];

fn graphics(draw: impl FnOnce(&GraphicsContext)) -> Graphics {
    let graphics = Graphics::new();
    draw(&graphics);
    graphics
}

/// [`RpixiStage::add`] for nodes that are no [`NodeKind`](rpixi_core::interface::NodeKind) of
/// their own.
fn add_view(stage: &mut RpixiStage, view: impl View) -> Result<NodeId, SceneError> {
    let root = stage.root;
    let scene = stage.scene();
    let node = scene.create_view(view);
    scene.add_child(root, node)?;
    Ok(node)
}

/// Like `renderer.render({ container, target })`. Without a color, what is there already stays.
fn render_into(
    stage: &mut RpixiStage,
    node: NodeId,
    texture: TextureId,
    clear: Option<[f32; 4]>,
) -> Result<(), SceneError> {
    let options = RenderOptions {
        target: RenderTarget::texture(texture),
        clear,
        transform: None,
    };
    Ok(stage.app.context().render(node, &options)?)
}

fn textured(texture: &Texture, space: TextureSpace) -> FillStyle {
    FillStyle {
        paint: Paint::Texture {
            texture: texture.clone(),
            matrix: None,
            space,
        },
        ..FillStyle::default()
    }
}

fn color_stops(stops: &[(f32, &str)]) -> Vec<ColorStop> {
    let stops = stops.iter().map(|(offset, color)| ColorStop {
        offset: *offset,
        color: Color::new(*color).unwrap_or_default().to_array(),
    });
    stops.collect()
}

fn linear(start: [f32; 2], end: [f32; 2], space: TextureSpace, stops: &[(f32, &str)]) -> Gradient {
    let [start, end] = [start, end].map(|[x, y]| Point::new(x, y));
    let options = GradientOptions {
        space,
        ..GradientOptions::default()
    };
    Gradient::new(
        GradientKind::Linear { start, end },
        color_stops(stops),
        options,
    )
}

/// The same gradient that goes on in another way.
fn with_wrap(gradient: &Gradient, wrap: WrapMode) -> Gradient {
    let options = GradientOptions {
        wrap,
        ..*gradient.options()
    };
    Gradient::new(*gradient.kind(), gradient.stops().to_vec(), options)
}

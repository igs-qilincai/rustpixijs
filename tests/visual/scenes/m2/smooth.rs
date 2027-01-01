// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics-smooth (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::{BatchMode, DashLineShader, Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::{
    LineCap, LineJoin, NodeId, NodeKind, Pattern, SamplerStyle, ScaleMode, StrokeStyle, Texture,
    TextureDescriptor, TextureSpace, WrapMode,
};
use rpixi_core::scene::Sprite;

use super::{add_view, linear, render_into, textured};
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

/// A scene that consists of one [`SmoothGraphics`].
macro_rules! smooth_drawing {
    ($id:literal, |$g:ident| $draw:expr) => {
        Scene::new($id, |cx| {
            Box::pin(async {
                let $g = SmoothGraphics::new();
                $draw;
                add_view(&mut cx.stage, $g).map(drop)
            })
        })
    };
}

pub const BASIC_SHAPES: Scene = smooth_drawing!("smooth-basic-shapes", |g| {
    let white = StrokeStyle::new(2.0, 0xffffff);
    g.rect(6.0, 6.0, 50.0, 30.0).fill(0xff0000).stroke(&white);
    g.circle(92.0, 22.0, 18.0).fill(0x00ff00).stroke(&white);
    g.ellipse(32.0, 62.0, 26.0, 14.0)
        .fill(0x0000ff)
        .stroke(&white);
    g.round_rect(68.0, 46.0, 52.0, 34.0, 8.0)
        .fill(0xffff00)
        .stroke(&white);
    g.poly([10.0, 120.0, 32.0, 88.0, 54.0, 120.0], true)
        .fill(0xff00ff)
        .stroke(&white);
    g.star(94.0, 104.0, 5, 22.0, 10.0, 0.0)
        .fill(0x00ffff)
        .stroke(&white);
});

pub const CAP_TYPES: Scene = smooth_drawing!("smooth-cap-types", |g| {
    let lines = [
        (20.0, 0xff0000, LineCap::Butt),
        (50.0, 0x00ff00, LineCap::Square),
        (80.0, 0x0000ff, LineCap::Round),
    ];
    for (y, color, cap) in lines {
        g.move_to(20.0, y).line_to(108.0, y).stroke(StrokeStyle {
            cap,
            ..StrokeStyle::new(12.0, color)
        });
    }
    // Where the caps start.
    g.move_to(20.0, 10.0)
        .line_to(20.0, 90.0)
        .move_to(108.0, 10.0)
        .line_to(108.0, 90.0)
        .stroke(StrokeStyle::new(1.0, 0xffffff));
    g.move_to(20.0, 118.0)
        .line_to(108.0, 100.0)
        .stroke(StrokeStyle {
            cap: LineCap::Round,
            ..StrokeStyle::new(8.0, 0xffff00)
        });
});

pub const DASHED_LINE: Scene = smooth_drawing!("smooth-dashed-line", |g| {
    g.set_dash_line(Some(&DashLineShader::new(8.0, 5.0)));
    g.move_to(10.0, 16.0)
        .line_to(118.0, 16.0)
        .stroke(StrokeStyle::new(4.0, 0xff0000));
    g.move_to(10.0, 36.0)
        .line_to(118.0, 66.0)
        .stroke(StrokeStyle::new(3.0, 0x00ff00));
    g.circle(36.0, 96.0, 22.0)
        .stroke(StrokeStyle::new(2.0, 0xffffff));
    g.move_to(70.0, 80.0)
        .line_to(118.0, 80.0)
        .line_to(94.0, 120.0)
        .close_path()
        .stroke(StrokeStyle::new(3.0, 0xffff00));
});

pub const FILL_AA: Scene = smooth_drawing!("smooth-fill-aa", |g| {
    g.poly([22.0, 6.0, 6.0, 48.0, 40.0, 48.0], true)
        .fill(0xff0000);
    g.regular_poly(84.0, 28.0, 22.0, 5, 0.3, None)
        .fill(0x00ff00);
    g.star(30.0, 90.0, 6, 26.0, 10.0, 0.0).fill(0x0000ff);
    let concave = [
        66.0, 66.0, 122.0, 70.0, 96.0, 92.0, 120.0, 122.0, 64.0, 116.0,
    ];
    g.poly(concave, true).fill(0xffff00);
});

pub const HOLES: Scene = smooth_drawing!("smooth-holes", |g| {
    g.rect(8.0, 8.0, 52.0, 52.0)
        .fill(0xff0000)
        .circle(34.0, 34.0, 14.0)
        .cut();
    g.circle(94.0, 34.0, 26.0)
        .fill(0x00ff00)
        .poly([94.0, 18.0, 108.0, 46.0, 80.0, 46.0], true)
        .cut();
    g.round_rect(8.0, 72.0, 112.0, 48.0, 10.0)
        .fill(0x0000ff)
        .stroke(StrokeStyle::new(2.0, 0xffffff));
    // The first one cuts the stroke, the second one the fill below.
    for _ in 0..2 {
        g.rect(20.0, 84.0, 20.0, 24.0)
            .rect(54.0, 84.0, 20.0, 24.0)
            .circle(98.0, 96.0, 12.0)
            .cut();
    }
});

pub const JOIN_TYPES: Scene =
    Scene::new("smooth-join-types", |cx| Box::pin(async { join_types(cx) }));

pub const MAGNIFIED: Scene = Scene::new("smooth-magnified", |cx| Box::pin(async { magnified(cx) }));

pub const NO_BATCH: Scene = Scene::new("smooth-no-batch", |cx| Box::pin(no_batch(cx)));

pub const SCALE: Scene = Scene::new("smooth-scale", |cx| Box::pin(async { scale(cx) }));

pub const STROKE_ALIGNMENT: Scene = Scene::new("smooth-stroke-alignment", |cx| {
    Box::pin(async { stroke_alignment(cx) })
});

pub const TEXTURE_FILL: Scene = Scene::new("smooth-texture-fill", |cx| Box::pin(texture_fill(cx)));

fn join_types(cx: &mut SceneContext) -> Result<(), SceneError> {
    let joins = [
        (LineJoin::Bevel, 0xff0000),
        (LineJoin::Miter, 0x00ff00),
        (LineJoin::Round, 0x0000ff),
    ];
    for (index, (join, color)) in joins.into_iter().enumerate() {
        let g = SmoothGraphics::new();
        g.move_to(10.0, 34.0)
            .line_to(34.0, 8.0)
            .line_to(58.0, 34.0)
            .stroke(StrokeStyle {
                join,
                ..StrokeStyle::new(8.0, color)
            });
        // Too sharp for the limit of miters.
        g.move_to(74.0, 34.0)
            .line_to(94.0, 6.0)
            .line_to(98.0, 34.0)
            .stroke(StrokeStyle {
                join,
                ..StrokeStyle::new(6.0, color)
            });
        let node = add_view(&mut cx.stage, g)?;
        let y = 4.0 + index as f32 * 42.0;
        cx.stage.scene().set_position(node, [0.0, y])?;
    }
    Ok(())
}

/// Smooth on the left and with jagged edges on the right, twice as large as it was drawn.
fn magnified(cx: &mut SceneContext) -> Result<(), SceneError> {
    let draw = |g: &GraphicsContext| {
        g.circle(9.0, 9.0, 6.0)
            .stroke(StrokeStyle::new(1.5, 0xffffff))
            .move_to(2.0, 22.0)
            .line_to(28.0, 29.0)
            .stroke(StrokeStyle::new(1.0, 0xffffff))
            .poly([18.0, 2.0, 30.0, 6.0, 22.0, 15.0], true)
            .fill(0xffff00);
    };
    let (smooth, jagged) = (SmoothGraphics::new(), Graphics::new());
    draw(&smooth);
    draw(&jagged);
    let scene = cx.stage.scene();
    let smooth = scene.create_view(smooth);
    let jagged = scene.create(jagged);
    scene.set_position(jagged, [32.0, 0.0])?;
    let descriptor = TextureDescriptor {
        style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
        ..TextureDescriptor::new(64, 32)
    };
    let texture = scene.textures.create_target(descriptor)?;
    render_into(&mut cx.stage, smooth, texture, Some([0.0, 0.0, 0.0, 1.0]))?;
    render_into(&mut cx.stage, jagged, texture, None)?;

    let sprite = cx.stage.add(Sprite::new(texture))?;
    cx.stage.scene().set_scale(sprite, [2.0, 2.0])?;
    cx.stage.scene().set_position(sprite, [0.0, 32.0])?;
    Ok(())
}

async fn no_batch(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let parent = cx.stage.add(NodeKind::Container)?;
    cx.stage.scene().set_alpha(parent, 0.8)?;
    for (x, mode) in [(0.0, BatchMode::Auto), (64.0, BatchMode::NoBatch)] {
        for (y, tint, alpha) in [(0.0, [255; 3], 1.0), (64.0, [0xff, 0x88, 0x00], 0.5)] {
            let g = SmoothGraphics::new();
            g.set_batch_mode(mode);
            g.rect(4.0, 4.0, 52.0, 52.0)
                .fill(textured(&texture, TextureSpace::Local))
                .circle(30.0, 30.0, 14.0)
                .fill(0xffffff)
                .stroke(StrokeStyle::new(3.0, 0x000000));
            let scene = cx.stage.scene();
            let node = scene.create_view(g);
            scene.set_position(node, [x, y])?;
            scene.set_tint(node, tint)?;
            scene.set_alpha(node, alpha)?;
            scene.add_child(parent, node)?;
        }
    }
    Ok(())
}

fn scale(cx: &mut SceneContext) -> Result<(), SceneError> {
    let mut draw = |pixel_line, color, place: [f32; 2], scale| -> Result<NodeId, SceneError> {
        let g = SmoothGraphics::new();
        g.circle(10.0, 10.0, 8.0)
            .move_to(2.0, 26.0)
            .line_to(18.0, 26.0)
            .stroke(StrokeStyle {
                pixel_line,
                ..StrokeStyle::new(2.0, color)
            });
        let node = add_view(&mut cx.stage, g)?;
        cx.stage.scene().set_scale(node, scale)?;
        cx.stage.scene().set_position(node, place)?;
        Ok(node)
    };
    for (x, scale) in [(4.0, [1.0, 1.0]), (32.0, [2.0, 2.0]), (84.0, [2.0, 0.8])] {
        draw(false, 0xff0000, [x, 4.0], scale)?;
        draw(true, 0xffffff, [x, 68.0], scale)?;
    }
    Ok(())
}

fn stroke_alignment(cx: &mut SceneContext) -> Result<(), SceneError> {
    for (index, alignment) in [1.0, 0.5, 0.0].into_iter().enumerate() {
        let x = 8.0 + index as f32 * 40.0;
        let stroke = |width, color| StrokeStyle {
            alignment,
            ..StrokeStyle::new(width, color)
        };
        let g = SmoothGraphics::new();
        g.rect(x, 10.0, 30.0, 30.0)
            .fill(0x333333)
            .stroke(stroke(8.0, 0xff0000));
        // In the other direction.
        g.poly([x, 60.0, x, 90.0, x + 30.0, 90.0, x + 30.0, 60.0], true)
            .fill(0x333333)
            .stroke(stroke(8.0, 0x00ff00));
        g.circle(x + 15.0, 110.0, 10.0)
            .fill(0x333333)
            .stroke(stroke(6.0, 0xffff00));
        add_view(&mut cx.stage, g)?;
    }
    Ok(())
}

async fn texture_fill(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bunny.png").await?;
    let stops = [(0.0, "#ff0000"), (1.0, "#0000ff")];
    let gradient = linear([0.0, 0.0], [1.0, 1.0], TextureSpace::Local, &stops);
    let g = SmoothGraphics::new();
    g.circle(32.0, 32.0, 26.0)
        .fill(textured(&texture, TextureSpace::Local));
    g.round_rect(70.0, 8.0, 50.0, 50.0, 12.0).fill(&gradient);
    g.rect(8.0, 70.0, 50.0, 50.0)
        .fill(Pattern::new(texture.clone()))
        .stroke(StrokeStyle::new(6.0, &gradient));
    g.texture(&texture, 0xffffff, 74.0, 72.0, Some(40.0), Some(46.0));
    g.move_to(66.0, 66.0)
        .line_to(122.0, 122.0)
        .stroke(StrokeStyle::new(3.0, 0xffff00));
    add_view(&mut cx.stage, g).map(drop)
}

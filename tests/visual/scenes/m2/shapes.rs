// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::{FRAC_PI_4, FRAC_PI_6, PI};

use rpixi_core::color::Color;
use rpixi_core::graphics::{BatchMode, Graphics, GraphicsContext, RoundedPoint};
use rpixi_core::interface::{BlendMode, FillStyle, StrokeStyle};
use rpixi_core::math::Matrix;

use super::graphics;
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const BLEND: Scene = Scene::new("graphics-blend", |cx| {
    Box::pin(async {
        let rect = cx.stage.add(graphics(|g| {
            g.rect(0.0, 0.0, 100.0, 100.0).fill("red");
            g.set_batch_mode(BatchMode::NoBatch);
        }))?;
        cx.stage.scene().set_blend(rect, BlendMode::Erase)?;
        Ok(())
    })
});

pub const CHAMFER_RECT_TRANSFORM: Scene = drawing!("graphics-chamferrect-transform", |g| {
    let mut transform = Matrix::IDENTITY;
    transform
        .translate(-64.0, -64.0)
        .rotate(FRAC_PI_6)
        .translate(64.0, 64.0);
    g.chamfer_rect(24.0, 24.0, 80.0, 80.0, 14.0, Some(transform))
        .fill(0xff9933);
});

pub const CIRCLE_BLACK: Scene = Scene::new("graphics-circle-black", |cx| {
    Box::pin(async {
        let black = cx.stage.add(graphics(|g| {
            g.circle(0.0, 0.0, 25.0).fill(0x000000);
        }))?;
        let white = cx.stage.add(graphics(|g| {
            g.circle(0.0, 0.0, 25.0).fill(0xffffff).stroke(0x000000);
        }))?;
        cx.stage.scene().set_position(black, [50.0, 50.0])?;
        cx.stage.scene().set_position(white, [78.0, 78.0])?;
        Ok(())
    })
});

pub const CIRCLE_CLONE: Scene = Scene::new("graphics-circle-clone", |cx| {
    Box::pin(async {
        let first = graphics(|g| {
            g.circle(0.0, 0.0, 16.0).fill(0xff0000);
        });
        // They share a context, so both get the stroke.
        let second = Graphics::from_context(first.context().clone());
        second
            .circle(0.0, 0.0, 16.0)
            .stroke(StrokeStyle::new(2.0, 0x00ff00));
        let third = Graphics::from_context(second.context().deep_clone());
        third
            .circle(0.0, 0.0, 16.0)
            .fill(0xffffff)
            .stroke(StrokeStyle::new(2.0, 0x0000ff));
        for (circle, position) in [
            (first, [16.0, 16.0]),
            (second, [64.0, 16.0]),
            (third, [40.0, 48.0]),
        ] {
            let node = cx.stage.add(circle)?;
            cx.stage.scene().set_position(node, position)?;
        }
        Ok(())
    })
});

pub const CIRCLE: Scene = Scene::new("graphics-circle", |cx| Box::pin(async { circles(cx) }));

pub const COLOR_ALPHA: Scene = drawing!("graphics-color-alpha", |g| {
    let mut color = Color::new("hsl(17, 100%, 50%)").unwrap_or_default();
    g.rect(0.0, 0.0, 100.0, 100.0).fill(&*color.set_alpha(0.5));
});

pub const ROTATE: Scene = drawing!("graphics-context-rotate", |g| {
    // As upstream, the square turns around the origin and not around its own center.
    g.translate(64.0, 64.0)
        .rotate(FRAC_PI_4)
        .rect(-25.0, -25.0, 50.0, 50.0)
        .fill("blue");
});

pub const SAVE_RESTORE_NESTED: Scene = drawing!("graphics-context-save-restore-nested", |g| {
    let square = |color: &str| {
        g.rect(0.0, 0.0, 20.0, 20.0).fill(color);
    };
    g.translate(10.0, 10.0);
    square("red");
    g.save().translate(30.0, 0.0);
    square("orange");
    g.save().translate(30.0, 0.0);
    square("yellow");
    g.restore().translate(0.0, 30.0);
    square("green");
    g.restore().translate(0.0, 60.0);
    square("blue");
    g.save().translate(60.0, -60.0);
    square("purple");
    g.restore();
});

pub const SAVE_RESTORE: Scene = drawing!("graphics-context-save-restore", |g| {
    let square = |color: &str| {
        g.rect(0.0, 0.0, 30.0, 30.0).fill(color);
    };
    g.translate(20.0, 20.0);
    square("red");
    g.save().translate(40.0, 0.0);
    square("blue");
    g.restore().translate(0.0, 40.0);
    square("green");
});

pub const SCALE: Scene = drawing!("graphics-context-scale", |g| {
    // As upstream, this also scales the translation.
    g.translate(14.0, 14.0)
        .scale(2.0, 2.0)
        .rect(0.0, 0.0, 50.0, 50.0)
        .fill("green");
});

pub const TRANSLATE: Scene = drawing!("graphics-context-translate", |g| {
    g.translate(40.0, 40.0)
        .rect(0.0, 0.0, 50.0, 50.0)
        .fill("red");
});

pub const ELLIPSE_STROKE: Scene = drawing!("graphics-ellipse-stroke", |g| {
    g.ellipse(64.0, 64.0, 45.0, 28.0)
        .fill(0x3366ff)
        .stroke(StrokeStyle::new(4.0, 0x000000));
});

pub const ELLIPSE: Scene = drawing!("graphics-ellipse", |g| {
    g.ellipse(64.0, 64.0, 50.0, 30.0).fill(0xff0000);
});

pub const EXTRAS: Scene = drawing!("graphics-extras", |g| {
    g.round_poly(20.0, 20.0, 20.0, 5, 4.0, 0.0)
        .regular_poly(80.0, 20.0, 20.0, 5, 0.0, None)
        .fillet_rect(5.0, 100.0, 25.0, 25.0, 16.0)
        .chamfer_rect(50.0, 100.0, 25.0, 25.0, 8.0, None)
        .fill("red");
});

pub const FILL_ALPHA: Scene = drawing!("graphics-fill-alpha", |g| {
    g.rect(20.0, 20.0, 80.0, 80.0).fill("blue");
    g.rect(40.0, 40.0, 80.0, 80.0)
        .fill(FillStyle::new("red", 0.5));
});

pub const FILL_CUT: Scene = drawing!("graphics-fill-cut-fill-cut", |g| {
    g.rect(0.0, 0.0, 60.0, 60.0)
        .fill("black")
        .rect(10.0, 10.0, 40.0, 40.0)
        .cut()
        .rect(60.0, 60.0, 60.0, 60.0)
        .fill("blue")
        .rect(70.0, 70.0, 40.0, 40.0)
        .cut();
});

pub const FILLET_RECT_NEGATIVE: Scene = drawing!("graphics-filletrect-negative", |g| {
    g.fillet_rect(14.0, 14.0, 100.0, 100.0, -16.0)
        .fill("orange");
});

pub const HOLES: Scene = Scene::new("graphics-holes", |cx| {
    Box::pin(async {
        let red = graphics(|g| {
            g.rect(0.0, 0.0, 100.0, 100.0)
                .fill("red")
                .rect(60.0, 60.0, 30.0, 30.0)
                .cut()
                .rect(10.0, 10.0, 30.0, 30.0)
                .cut();
        });
        let green = graphics(|g| {
            g.rect(0.0, 0.0, 100.0, 100.0)
                .fill("green")
                .rect(60.0, 60.0, 30.0, 30.0)
                .rect(10.0, 10.0, 30.0, 30.0)
                .cut();
        });
        for (rect, position) in [(red, [0.0, 0.0]), (green, [60.0, 60.0])] {
            let node = cx.stage.add(rect)?;
            cx.stage.scene().set_scale(node, [0.6, 0.6])?;
            cx.stage.scene().set_position(node, position)?;
        }
        Ok(())
    })
});

pub const POLY: Scene = Scene::new("graphics-poly", |cx| {
    Box::pin(async {
        let node = cx.stage.add(graphics(|g| {
            g.poly([0.0, 0.0, 50.0, 0.0, 25.0, 50.0], true)
                .fill(0x0000ff);
        }))?;
        cx.stage.scene().set_position(node, [64.0, 64.0])?;
        Ok(())
    })
});

pub const RECT: Scene = drawing!("graphics-rect", |g| {
    g.rect(0.0, 0.0, 100.0, 100.0).fill("red");
});

pub const REGULAR_POLY: Scene = Scene::new("graphics-regular-poly", |cx| {
    Box::pin(async {
        let node = cx.stage.add(graphics(|g| {
            g.regular_poly(0.0, 0.0, 40.0, 6, 0.0, None)
                .stroke(StrokeStyle::new(16.0, 0xff0000))
                .fill(0x0000ff);
        }))?;
        cx.stage.scene().set_position(node, [64.0, 64.0])?;
        Ok(())
    })
});

pub const REGULAR_POLY_ROTATION: Scene = Scene::new("graphics-regularpoly-rotation", |cx| {
    Box::pin(async {
        let mut transform = Matrix::IDENTITY;
        transform
            .translate(-64.0, -96.0)
            .scale(1.6, 0.8)
            .translate(64.0, 96.0);
        for (x, y, rotation, transform, color) in [
            (32.0, 32.0, 0.0, None, 0xff4466),
            (96.0, 32.0, PI / 5.0, None, 0x44aaff),
            (64.0, 96.0, 0.0, Some(transform), 0x66cc66),
        ] {
            cx.stage.add(graphics(|g| {
                g.regular_poly(x, y, 20.0, 5, rotation, transform)
                    .fill(color);
            }))?;
        }
        Ok(())
    })
});

pub const ROUND_RECT: Scene = drawing!("graphics-roundrect", |g| {
    g.round_rect(14.0, 24.0, 100.0, 80.0, 16.0).fill(0x22bb55);
});

pub const ROUND_SHAPE: Scene = drawing!("graphics-roundshape", |g| {
    for (left, is_quadratic, color) in [(10.0, false, 0xff3366), (72.0, true, 0x33aaff)] {
        let corner = |x, y, radius| RoundedPoint { x, y, radius };
        let right = left + 46.0;
        let corners = [
            corner(left, 20.0, None),
            corner(right, 20.0, None),
            corner(right, 80.0, Some(14.0)),
            corner(left, 80.0, None),
        ];
        g.round_shape(corners, 8.0, is_quadratic, None).fill(color);
    }
});

pub const SHARED_CONTEXT: Scene = Scene::new("graphics-shared-context", |cx| {
    Box::pin(async {
        let context = GraphicsContext::new();
        context.rect(10.0, 10.0, 32.0, 32.0).fill(0xff0000);
        for (position, scale, tint) in [
            (0.0, 1.0, [255; 3]),
            (32.0, 1.0, [255; 3]),
            (64.0, 0.75, [0, 255, 0]),
        ] {
            let node = cx.stage.add(Graphics::from_context(context.clone()))?;
            let scene = cx.stage.scene();
            scene.set_position(node, [position, position])?;
            scene.set_scale(node, [scale, scale])?;
            scene.set_tint(node, tint)?;
        }
        context
            .rect(10.0, 10.0, 32.0, 32.0)
            .stroke(StrokeStyle::new(2.0, 0x0000ff));
        Ok(())
    })
});

pub const STAR: Scene = drawing!("graphics-star", |g| {
    g.star(64.0, 64.0, 5, 50.0, 25.0, 0.0).fill(0xffcc00);
});

pub const TINT: Scene = Scene::new("graphics-tint", |cx| {
    Box::pin(async {
        let rect = cx.stage.add(graphics(|g| {
            g.rect(0.0, 0.0, 100.0, 100.0).fill("black");
        }))?;
        // It stays black.
        cx.stage.scene().set_tint(rect, [255, 0, 0])?;
        Ok(())
    })
});

fn circles(cx: &mut SceneContext) -> Result<(), SceneError> {
    let ellipse = cx.stage.add(graphics(|g| {
        g.move_to(32.0, 32.0)
            .circle(32.0, 32.0, 32.0)
            .fill(0xff0000);
    }))?;
    let ring = cx.stage.add(graphics(|g| {
        g.move_to(32.0, 32.0)
            .circle(32.0, 32.0, 32.0)
            .stroke(StrokeStyle::new(2.0, 0x00ff00));
    }))?;
    let with_hole = cx.stage.add(graphics(|g| {
        g.move_to(32.0, 32.0)
            .circle(32.0, 32.0, 20.0)
            .fill(0xffffff)
            .circle(40.0, 32.0, 10.0)
            .cut();
    }))?;
    // Circles get the points that their size on the screen needs.
    let magnified = cx.stage.add(graphics(|g| {
        g.circle(2.0, 2.0, 1.0)
            .stroke(StrokeStyle::new(0.05, 0x00ffff));
    }))?;
    let scene = cx.stage.scene();
    scene.set_position(ellipse, [20.0, 0.0])?;
    scene.set_scale(ellipse, [2.0, 1.0])?;
    scene.set_angle(ellipse, 30.0)?;
    scene.set_position(ring, [32.0, 32.0])?;
    scene.set_position(with_hole, [5.0, 10.0])?;
    scene.set_scale(magnified, [40.0, 40.0])?;
    Ok(())
}

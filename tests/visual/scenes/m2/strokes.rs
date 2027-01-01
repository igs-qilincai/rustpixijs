// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::graphics::{BatchMode, Graphics};
use rpixi_core::interface::{FillStyle, LineCap, LineJoin, StrokeStyle};

use super::graphics;
use crate::scene::Scene;

/// Strokes with other numbers than the default.
fn aligned(
    width: f32,
    color: impl Into<rpixi_core::color::ColorSource>,
    alignment: f32,
) -> StrokeStyle {
    StrokeStyle {
        alignment,
        ..StrokeStyle::new(width, color)
    }
}

/// Lines with the width of a pixel.
fn pixel_line(color: u32, alpha: f32) -> StrokeStyle {
    StrokeStyle {
        fill: FillStyle::new(color, alpha),
        pixel_line: true,
        ..StrokeStyle::default()
    }
}

pub const PIXEL_LINE: Scene = Scene::new("graphics-pixel-line", |cx| {
    Box::pin(async {
        cx.stage.add(graphics(|g| {
            g.move_to(8.0, 0.0)
                .line_to(0.0, 8.0)
                .move_to(12.0, 20.0)
                .line_to(20.0, 12.0)
                .stroke(pixel_line(0x000000, 1.0))
                .rect(32.0, 32.0, 64.0, 64.0)
                .fill(FillStyle::new(0xff0000, 0.8))
                .stroke(pixel_line(0xffffff, 1.0))
                .circle(64.0, 64.0, 64.0)
                .stroke(pixel_line(0x000000, 0.5));
        }))?;
        cx.stage
            .add(graphics(|g| {
                g.set_batch_mode(BatchMode::NoBatch);
                g.circle(64.0, 64.0, 128.0 / 3.0)
                    .stroke(pixel_line(0x00ff00, 1.0));
            }))
            .map(drop)
    })
});

pub const RECT_ALIGNMENT: Scene = Scene::new("graphics-rect-stroke-alignment", |cx| {
    Box::pin(async {
        cx.stage.add(graphics(|g| {
            g.rect(8.0, 8.0, 50.0, 50.0)
                .stroke(aligned(4.0, "blue", -1.0))
                .fill("red");
        }))?;
        cx.stage
            .add(graphics(|g| {
                g.rect(64.0, 64.0, 50.0, 50.0)
                    .stroke(aligned(4.0, "blue", 1.0))
                    .fill(FillStyle::new("red", 0.5));
            }))
            .map(drop)
    })
});

pub const RECT: Scene = Scene::new("graphics-rect-stroke", |cx| {
    Box::pin(async {
        let blue = StrokeStyle::new(4.0, "blue");
        cx.stage.add(graphics(|g| {
            g.rect(4.0, 4.0, 50.0, 50.0).fill("red").stroke(&blue);
        }))?;
        cx.stage
            .add(graphics(|g| {
                g.rect(64.0, 64.0, 50.0, 50.0).stroke(&blue).fill("red");
            }))
            .map(drop)
    })
});

pub const ALIGNMENT_EXTREME: Scene = Scene::new("graphics-stroke-alignment-extreme", |cx| {
    Box::pin(async {
        cx.stage.add(graphics(|g| {
            g.circle(36.0, 36.0, 20.0)
                .fill(0xffcc00)
                .stroke(aligned(10.0, 0x0000ff, -1.0));
        }))?;
        cx.stage
            .add(graphics(|g| {
                g.regular_poly(92.0, 92.0, 24.0, 6, 0.0, None)
                    .fill(0xffcc00)
                    .stroke(aligned(10.0, 0xff0066, 2.0));
            }))
            .map(drop)
    })
});

pub const ALPHA: Scene = drawing!("graphics-stroke-alpha", |g| {
    g.rect(20.0, 20.0, 80.0, 80.0).fill("white");
    g.rect(30.0, 30.0, 60.0, 60.0)
        .stroke(StrokeStyle::new(10.0, FillStyle::new("red", 0.5)));
});

pub const CAP: Scene = Scene::new("graphics-stroke-cap", |cx| {
    Box::pin(async {
        for (y, color, cap) in [
            (30.0, 0xff0000, LineCap::Butt),
            (60.0, 0x00ff00, LineCap::Round),
            (90.0, 0x0000ff, LineCap::Square),
        ] {
            cx.stage.add(graphics(|g| {
                g.move_to(20.0, y).line_to(108.0, y).stroke(StrokeStyle {
                    cap,
                    ..StrokeStyle::new(15.0, color)
                });
            }))?;
        }
        Ok(())
    })
});

pub const DEFAULT_WIDTH: Scene = Scene::new("graphics-stroke-default-width", |cx| {
    Box::pin(async {
        for shape in [
            graphics(|g| {
                g.circle(32.0, 64.0, 20.0).stroke("black");
            }),
            graphics(|g| {
                g.rect(54.0, 44.0, 40.0, 40.0).stroke("black");
            }),
            graphics(|g| {
                g.circle(108.0, 64.0, 14.0)
                    .stroke(StrokeStyle::new(1.0, "black"));
            }),
        ] {
            cx.stage.add(shape)?;
        }
        Ok(())
    })
});

/// Two lines that meet in a point at the top.
fn peak(left: f32, width: f32, style: StrokeStyle) -> Graphics {
    graphics(|g| {
        g.move_to(left, 100.0)
            .line_to(left + width / 2.0, 20.0)
            .line_to(left + width, 100.0)
            .stroke(style);
    })
}

pub const JOIN: Scene = Scene::new("graphics-stroke-join", |cx| {
    Box::pin(async {
        for (left, color, join) in [
            (10.0, 0xff0000, LineJoin::Miter),
            (50.0, 0x00ff00, LineJoin::Round),
            (90.0, 0x0000ff, LineJoin::Bevel),
        ] {
            let style = StrokeStyle {
                join,
                ..StrokeStyle::new(10.0, color)
            };
            cx.stage.add(peak(left, 40.0, style))?;
        }
        Ok(())
    })
});

pub const MITER_LIMIT: Scene = Scene::new("graphics-stroke-miter-limit", |cx| {
    Box::pin(async {
        for (left, color, miter_limit) in [(10.0, 0xff0000, 10.0), (70.0, 0x0000ff, 1.0)] {
            let style = StrokeStyle {
                miter_limit,
                ..StrokeStyle::new(10.0, color)
            };
            cx.stage.add(peak(left, 60.0, style))?;
        }
        Ok(())
    })
});

pub const PIXEL_LINE_ALIGNMENT: Scene = Scene::new("graphics-stroke-pixel-line-alignment", |cx| {
    Box::pin(async {
        for (y, color, alignment) in [
            (10.0, 0xff0000, 0.0),
            (46.0, 0x00ff00, 0.5),
            (82.0, 0x0000ff, 1.0),
        ] {
            cx.stage.add(graphics(|g| {
                g.rect(20.0, y, 88.0, 24.0).stroke(StrokeStyle {
                    alignment,
                    ..pixel_line(color, 1.0)
                });
            }))?;
        }
        Ok(())
    })
});

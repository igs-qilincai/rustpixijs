// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::FRAC_PI_4;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    Gradient, GradientKind, GradientOptions, NodeKind, StrokeStyle, TextureSpace, WrapMode,
};
use rpixi_core::math::Point;

use super::{color_stops, graphics, linear, with_wrap};
use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

use TextureSpace::{Global, Local};

/// A radial gradient without an inner circle.
fn radial([x, y]: [f32; 2], radius: f32, space: TextureSpace, stops: &[(f32, &str)]) -> Gradient {
    stretched([x, y], radius, [1.0, 0.0], space, stops)
}

/// The same with another height, turned by an angle.
fn stretched(
    [x, y]: [f32; 2],
    radius: f32,
    [scale, rotation]: [f32; 2],
    space: TextureSpace,
    stops: &[(f32, &str)],
) -> Gradient {
    let kind = GradientKind::Radial {
        center: Point::new(x, y),
        inner_radius: 0.0,
        outer_center: Point::new(x, y),
        outer_radius: radius,
        scale,
        rotation,
    };
    let options = GradientOptions {
        space,
        ..GradientOptions::default()
    };
    Gradient::new(kind, color_stops(stops), options)
}

/// Most of the pictures show this square.
fn square(g: &Graphics, gradient: Gradient) {
    g.rect(10.0, 10.0, 108.0, 108.0).fill(gradient);
}

fn two_squares(g: &Graphics, gradient: &Gradient) {
    g.rect(8.0, 8.0, 50.0, 50.0).fill(gradient);
    g.rect(64.0, 64.0, 56.0, 56.0).fill(gradient);
}

fn frame(g: &Graphics, width: f32, gradient: Gradient) {
    g.rect(14.0, 14.0, 100.0, 100.0)
        .stroke(StrokeStyle::new(width, gradient));
}

const MAGENTA_CYAN: [(f32, &str); 2] = [(0.0, "magenta"), (1.0, "cyan")];
const RED_BLUE: [(f32, &str); 2] = [(0.0, "red"), (1.0, "blue")];
const YELLOW_RED: [(f32, &str); 2] = [(0.0, "yellow"), (1.0, "red")];
const WHITE_BLUE: [(f32, &str); 3] = [(0.0, "white"), (0.5, "blue"), (1.0, "darkblue")];

pub const LINEAR_DIAGONAL: Scene = drawing!("graphics-gradient-linear-diagonal", |g| {
    square(&g, linear([0.0, 0.0], [1.0, 1.0], Local, &MAGENTA_CYAN));
});

pub const LINEAR_GLOBAL_MULTI: Scene = drawing!("graphics-gradient-linear-global-multi", |g| {
    let gradient = linear([0.0, 0.0], [128.0, 128.0], Global, &MAGENTA_CYAN);
    two_squares(&g, &gradient);
});

pub const LINEAR_LOCAL_MULTI: Scene = drawing!("graphics-gradient-linear-local-multi", |g| {
    let gradient = linear([0.0, 0.0], [1.0, 1.0], Local, &MAGENTA_CYAN);
    two_squares(&g, &gradient);
});

pub const MIRROR_REPEAT: Scene = drawing!("graphics-gradient-mirror-repeat", |g| {
    let gradient = linear([0.0, 0.0], [32.0, 0.0], Global, &RED_BLUE);
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(with_wrap(&gradient, WrapMode::MirrorRepeat));
});

pub const MULTI_STOP_LOCAL: Scene = drawing!("graphics-gradient-multi-stop-local", |g| {
    let stops = [
        (0.0, "red"),
        (0.25, "yellow"),
        (0.5, "green"),
        (0.75, "blue"),
        (1.0, "purple"),
    ];
    square(&g, linear([0.0, 0.0], [1.0, 0.0], Local, &stops));
});

pub const RADIAL_DONUT: Scene = drawing!("graphics-gradient-radial-donut", |g| {
    let center = Point::new(0.5, 0.5);
    let kind = GradientKind::Radial {
        center,
        inner_radius: 0.2,
        outer_center: center,
        outer_radius: 0.5,
        scale: 1.0,
        rotation: 0.0,
    };
    let stops = [
        (0.0, "rgba(255, 0, 0, 0)"),
        (0.5, "rgba(255, 0, 0, 1)"),
        (1.0, "rgba(0, 0, 255, 0)"),
    ];
    let options = GradientOptions::default();
    square(&g, Gradient::new(kind, color_stops(&stops), options));
});

pub const RADIAL_ELLIPTICAL: Scene = drawing!("graphics-gradient-radial-elliptical", |g| {
    let stops = [(0.0, "lime"), (0.6, "green"), (1.0, "darkgreen")];
    square(&g, stretched([0.5, 0.5], 0.5, [0.5, 0.0], Local, &stops));
});

pub const RADIAL_GLOBAL_MULTI: Scene = drawing!("graphics-gradient-radial-global-multi", |g| {
    let stops = [(0.0, "white"), (0.5, "orange"), (1.0, "red")];
    two_squares(&g, &radial([64.0, 64.0], 50.0, Global, &stops));
});

pub const RADIAL_LARGE_RADIUS: Scene = drawing!("graphics-gradient-radial-large-radius", |g| {
    square(&g, radial([0.5, 0.5], 0.7, Local, &WHITE_BLUE));
});

pub const RADIAL_OFFSET_GLOBAL: Scene = drawing!("graphics-gradient-radial-offset-global", |g| {
    square(&g, radial([60.0, 40.0], 50.0, Global, &WHITE_BLUE));
});

pub const RADIAL_OFFSET: Scene = drawing!("graphics-gradient-radial-offset", |g| {
    square(&g, radial([0.3, 0.3], 0.7, Local, &WHITE_BLUE));
});

pub const RADIAL_ROTATION: Scene = drawing!("graphics-gradient-radial-rotation", |g| {
    let stops = [(0.0, "yellow"), (0.5, "orange"), (1.0, "purple")];
    let shape = [0.4, FRAC_PI_4];
    square(&g, stretched([0.5, 0.5], 0.5, shape, Local, &stops));
});

pub const RADIAL: Scene = drawing!("graphics-gradient-radial", |g| {
    square(&g, radial([0.5, 0.5], 0.5, Local, &YELLOW_RED));
});

pub const STROKE_PATH: Scene = drawing!("graphics-gradient-stroke-path", |g| {
    let stops = [(0.0, "red"), (0.5, "yellow"), (1.0, "blue")];
    let gradient = linear([0.0, 0.0], [1.0, 0.0], Local, &stops);
    g.move_to(14.0, 30.0)
        .line_to(40.0, 90.0)
        .line_to(64.0, 30.0)
        .line_to(88.0, 90.0)
        .line_to(114.0, 30.0)
        .stroke(StrokeStyle::new(8.0, gradient));
});

pub const STROKE_GLOBAL: Scene = drawing!("graphics-stroke-gradient-global", |g| {
    frame(
        &g,
        10.0,
        linear([0.0, 0.0], [128.0, 0.0], Global, &RED_BLUE),
    );
});

pub const STROKE_RADIAL_GLOBAL: Scene = drawing!("graphics-stroke-gradient-radial-global", |g| {
    frame(&g, 12.0, radial([64.0, 64.0], 50.0, Global, &YELLOW_RED));
});

pub const STROKE_RADIAL_LOCAL: Scene = drawing!("graphics-stroke-gradient-radial-local", |g| {
    frame(&g, 12.0, radial([0.5, 0.5], 0.5, Local, &YELLOW_RED));
});

pub const STROKE: Scene = drawing!("graphics-stroke-gradient", |g| {
    frame(&g, 10.0, linear([0.0, 0.0], [1.0, 0.0], Local, &RED_BLUE));
});

pub const GRADIENTS: Scene =
    Scene::new("graphics-gradients", |cx| Box::pin(async { gradients(cx) }));

pub const RECT_FILLS_COMPARE: Scene = Scene::new("graphics-rect-fills-compare-gradients", |cx| {
    Box::pin(async { rect_fills_compare(cx) })
});

fn gradients(cx: &mut SceneContext) -> Result<(), SceneError> {
    const WIDTH: f32 = 360.0;
    const HEIGHT: f32 = 200.0;
    const SPACING: f32 = 50.0;
    let stops = [(0.0, "#000000"), (1.0, "#00000000")];
    let (right, below) = (WIDTH + SPACING * 2.0, HEIGHT + SPACING * 2.0);
    let container = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    for (x, y, start, end, space) in [
        (0.0, SPACING, [0.0, 0.0], [WIDTH, 0.0], Global),
        (0.0, below, [0.0, 0.0], [1.0, 0.0], Local),
        (right, SPACING, [0.0, 1.0], [0.0, 0.0], Local),
        (right, below, [0.0, 0.0], [0.0, 1.0], Local),
    ] {
        let node = scene.create(graphics(|g| {
            g.rect(x, y, WIDTH, HEIGHT)
                .fill(linear(start, end, space, &stops));
        }));
        scene.add_child(container, node)?;
    }
    let bounds = scene.global_bounds(container)?.rectangle();
    scene.set_width(container, 128.0)?;
    scene.set_height(container, 128.0)?;
    let position = [
        -bounds.x * 128.0 / bounds.width,
        -bounds.y * 128.0 / bounds.height,
    ];
    scene.set_position(container, position)?;
    Ok(())
}

fn rect_fills_compare(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stops = [(0.0, "#ff0000"), (0.5, "#00ff00"), (1.0, "#0000ff")];
    for (space, x, y, is_stroke) in [
        (Global, 5.0, 0.0, false),
        (Local, 60.0, 0.0, false),
        (Global, 10.0, 60.0, true),
        (Local, 70.0, 60.0, true),
    ] {
        let end = if space == Local { [1.0; 2] } else { [50.0; 2] };
        let gradient = with_wrap(&linear([0.0, 0.0], end, space, &stops), WrapMode::Repeat);
        cx.stage.add(graphics(|g| {
            g.rect(x, y, 50.0, 50.0);
            if is_stroke {
                g.stroke(StrokeStyle::new(5.0, gradient));
            } else {
                g.fill(gradient);
            }
        }))?;
    }
    Ok(())
}

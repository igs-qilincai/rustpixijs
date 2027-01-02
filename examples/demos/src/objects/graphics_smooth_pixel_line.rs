// Ported from PixiJS v8.24.0 examples/graphics_smooth-pixel-line/index.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi_core::graphics::{Graphics, SmoothGraphics};
use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, LineJoin, Mask, NodeId,
    NodeKind, StrokeStyle,
};
use rpixi_core::math::Point;

use super::graphics_smooth_comparison::Label;
use crate::common::{At, Ease, Repeat, STANDARD_SETUP, Timeline, Tween, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("graphics_smooth-pixel-line", start).with_setup(STANDARD_SETUP);

const A: [i32; 15] = [
    120, 90, 105, 50, 75, 10, 40, -20, 0, -105, -45, -75, -20, -60, -35,
];
const B: [i32; 15] = [
    165, 140, 150, 110, 125, 75, 95, 50, 65, -40, 15, -10, 35, 5, 30,
];
const FOCUS: [usize; 2] = [9, 4];
const PINK: u32 = 0xffb9c8;
const BLUE: u32 = 0xb1e8ff;
const STEP: i32 = 44;

fn point(series: &[i32; 15], i: usize) -> [f32; 2] {
    [((i as i32 - 7) * STEP) as f32, series[i] as f32]
}

fn chart(pixel_line: bool) -> SmoothGraphics {
    let g = SmoothGraphics::new();
    let stroke = |color, width, alpha| StrokeStyle {
        pixel_line,
        join: LineJoin::Round,
        ..StrokeStyle::new(width, FillStyle::new(color, alpha))
    };
    for x in (-440..=440).step_by(STEP as usize) {
        g.move_to(x as f32, -300.0).line_to(x as f32, 350.0);
    }
    for y in (-300..=350).step_by(50) {
        g.move_to(-440.0, y as f32).line_to(440.0, y as f32);
    }
    g.stroke(stroke(0x7d93b2, 1.0, 0.3));

    let points = |series: &[i32; 15]| {
        (0..series.len())
            .flat_map(|i| point(series, i))
            .collect::<Vec<_>>()
    };
    let area = Rc::new(Gradient::new(
        GradientKind::Linear {
            start: Point::ZERO,
            end: Point::new(0.0, 1.0),
        },
        vec![
            ColorStop {
                offset: 0.0,
                color: [1.0, 94.0 / 255.0, 168.0 / 255.0, 0.32],
            },
            ColorStop {
                offset: 1.0,
                color: [1.0, 94.0 / 255.0, 168.0 / 255.0, 0.0],
            },
        ],
        GradientOptions::default(),
    ));
    let mut polygon = points(&A);
    polygon.extend([point(&A, A.len() - 1)[0], 350.0, point(&A, 0)[0], 350.0]);
    g.poly(polygon, true).fill(&area);

    let lines = [(&B, 0x4fe6ff, 4.0), (&A, 0xff5ea8, 5.0)];
    for (series, color, _) in lines {
        g.poly(points(series), false)
            .stroke(stroke(color, 2.0, 1.0));
    }
    for (series, color, radius) in lines {
        for i in 0..series.len() {
            let [x, y] = point(series, i);
            g.circle(x, y, radius)
                .fill(0x0b1220)
                .stroke(stroke(color, 2.0, 1.0));
        }
    }
    for index in FOCUS {
        let [x, y] = point(&A, index);
        g.circle(x, y, 12.0)
            .move_to(x - 20.0, y)
            .line_to(x - 15.0, y)
            .move_to(x + 15.0, y)
            .line_to(x + 20.0, y)
            .move_to(x, y - 20.0)
            .line_to(x, y - 15.0)
            .move_to(x, y + 15.0)
            .line_to(x, y + 20.0)
            .stroke(stroke(0xffd166, 2.0, 1.0));
    }
    g
}

fn panel(
    cx: &mut Context<'_>,
    parent: NodeId,
    x: f32,
    accent: u32,
    pixel_line: bool,
) -> Result<NodeId, Box<dyn std::error::Error>> {
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.set_position(group, [x, 310.0])?;
    let frame = || {
        let shape = Graphics::new();
        shape.round_rect(-240.0, -165.0, 480.0, 330.0, 16.0);
        shape
    };
    let bg = frame();
    bg.fill(FillStyle::new(0x09111a, 0.82));
    let bg = cx.scene.create(bg);
    let chart = cx.scene.create_view(chart(pixel_line));
    let mask = frame();
    mask.fill("white");
    let mask = cx.scene.create(mask);
    let border = frame();
    border.stroke(StrokeStyle::new(2.0, FillStyle::new(accent, 0.3)));
    let border = cx.scene.create(border);
    for child in [bg, chart, mask, border] {
        cx.scene.add_child(group, child)?;
    }
    cx.scene.set_mask(chart, Some(Mask::new(mask)))?;
    cx.scene.add_child(parent, group)?;
    Ok(chart)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Camera {
    x: f64,
    y: f64,
    zoom: f64,
}

impl Camera {
    fn focus(index: usize) -> Self {
        let [x, y] = point(&A, index);
        Self {
            x: x.into(),
            y: f64::from(y) + 20.0,
            zoom: 3.0,
        }
    }

    const REST: Self = Self {
        x: 0.0,
        y: 30.0,
        zoom: 0.65,
    };

    fn movement() -> Timeline<Self> {
        type Move = Tween<Camera>;
        let mut track = Timeline::default();
        track.repeat(Repeat::Forever, false, 0.0);
        let stops = [
            (Self::focus(FOCUS[1]), 1.2, 2.4, Ease::SineInOut),
            (Self::REST, 1.0, 2.6, Ease::SineInOut),
            (Self::focus(FOCUS[0]), 1.4, 2.6, Ease::Power3Out),
        ];
        for (next, delay, duration, pan) in stops {
            track.defaults(duration, Ease::SineInOut);
            track.add(At::After(delay), Move::to(|c| &mut c.x, next.x).ease(pan));
            track.add(At::Together, Move::to(|c| &mut c.y, next.y).ease(pan));
            track.add(At::Together, Move::to(|c| &mut c.zoom, next.zoom));
        }
        track
    }
}

struct Charts {
    stage: NodeId,
    pair: [NodeId; 2],
    width: NodeId,
    zoom: NodeId,
}

impl Charts {
    fn sync(&self, cx: &mut Context<'_>, camera: Camera) -> DemoResult {
        for chart in self.pair {
            cx.scene
                .set_pivot(chart, [camera.x as f32, camera.y as f32])?;
            cx.scene.set_scale(chart, [camera.zoom as f32; 2])?;
        }
        let width = 2.0 * camera.zoom * f64::from(cx.scene.scale(self.stage).x);
        Label::update(cx, self.width, format!("width: 2 → {width:.1}px on screen"))?;
        Label::update(cx, self.zoom, format!("chart.scale = {:.2}", camera.zoom))
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    setup(cx, demo, [], |cx, demo, _| {
        let stage = demo.stage();
        let pair = [
            panel(cx, stage, 380.0, PINK, false)?,
            panel(cx, stage, 900.0, BLUE, true)?,
        ];
        Label::new(22.0, PINK)
            .bold()
            .add(cx, stage, [380.0, 113.0], "pixelLine: false")?;
        Label::new(22.0, BLUE)
            .bold()
            .add(cx, stage, [900.0, 113.0], "pixelLine: true")?;
        Label::new(15.0, 0xffcbd4).add(
            cx,
            stage,
            [380.0, 505.0],
            "strokes grow and shrink with the zoom",
        )?;
        Label::new(15.0, 0xc2fff9).add(
            cx,
            stage,
            [900.0, 505.0],
            "strokes keep their width in screen pixels",
        )?;
        let readout = Label::new(14.0, 0x9fb6cf);
        let width = readout.add(cx, stage, [380.0, 530.0], "")?;
        readout.add(cx, stage, [900.0, 530.0], "width: 2 → 2.0px on screen")?;
        let zoom = Label::new(20.0, 0xffd166)
            .bold()
            .add(cx, stage, [640.0, 578.0], "")?;
        readout.add(
            cx,
            stage,
            [640.0, 610.0],
            "SmoothGraphics keeps the width you pass; a Graphics pixel line is always 1px",
        )?;

        let charts = Charts {
            stage,
            pair,
            width,
            zoom,
        };
        let mut camera = Camera::focus(FOCUS[0]);
        let mut track = Camera::movement();
        charts.sync(cx, camera)?;
        demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            track.advance(&mut camera, tick.delta_ms / 1000.0);
            charts.sync(cx, camera)
        });
        Ok(())
    })
}

#[test]
fn shared_camera_pauses_at_each_point_then_zooms_out_and_returns() {
    let peak = Camera::focus(FOCUS[0]);
    let dip = Camera::focus(FOCUS[1]);
    let mut camera = peak;
    let mut track = Camera::movement();
    for frame in 1..=744 {
        track.advance(&mut camera, 1.0 / 60.0);
        match frame {
            72 | 672 | 744 => assert_eq!(camera, peak),
            216 | 276 => assert_eq!(camera, dip),
            432 | 516 => assert_eq!(camera, Camera::REST),
            594 => {
                assert!((peak.x - camera.x).abs() < 10.0);
                assert_eq!(camera.zoom, 1.825);
            }
            _ => {}
        }
    }
}

// Ported from PixiJS v8.24.0 examples/graphics_smooth-dash-line/index.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{PI, TAU};

use rpixi::app::{Context, UpdatePriority};
use rpixi_core::graphics::{DashLineShader, SmoothGraphics};
use rpixi_core::interface::{FillStyle, NodeId, NodeKind, StrokeStyle};

use super::graphics_smooth_comparison::Label;
use crate::common::{At, Ease, Repeat, STANDARD_SETUP, Timeline, Timing, Tween, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("graphics_smooth-dash-line", start).with_setup(STANDARD_SETUP);

const PINK: u32 = 0xff5ea8;
const CYAN: u32 = 0x20dcff;
const YELLOW: u32 = 0xffd166;

#[derive(Clone, Copy)]
struct Station {
    xy: [f64; 2],
    color: u32,
    radius: f64,
}

const NODES: [Station; 7] = [
    Station {
        xy: [640.0, 365.0],
        color: YELLOW,
        radius: 20.0,
    },
    Station {
        xy: [300.0, 255.0],
        color: PINK,
        radius: 14.0,
    },
    Station {
        xy: [255.0, 450.0],
        color: CYAN,
        radius: 12.0,
    },
    Station {
        xy: [465.0, 505.0],
        color: YELLOW,
        radius: 10.0,
    },
    Station {
        xy: [985.0, 250.0],
        color: CYAN,
        radius: 14.0,
    },
    Station {
        xy: [1030.0, 440.0],
        color: PINK,
        radius: 12.0,
    },
    Station {
        xy: [820.0, 510.0],
        color: YELLOW,
        radius: 10.0,
    },
];
const ROUTES: [(usize, usize, f64); 10] = [
    (0, 1, -40.0),
    (0, 2, 30.0),
    (0, 4, 40.0),
    (0, 5, -30.0),
    (1, 2, -36.0),
    (2, 3, -30.0),
    (4, 5, 36.0),
    (5, 6, 30.0),
    (1, 4, -90.0),
    (3, 6, 50.0),
];

struct Route {
    start: [f64; 2],
    control: [f64; 2],
    end: [f64; 2],
    color: u32,
}

impl Route {
    fn new(from: usize, to: usize, bend: f64) -> Self {
        let [x, y] = NODES[from].xy;
        let [u, v] = NODES[to].xy;
        let (dx, dy) = (u - x, v - y);
        let length = dx.hypot(dy);
        let control = [
            (x + u) / 2.0 - dy / length * bend,
            (y + v) / 2.0 + dx / length * bend,
        ];
        let rim = |index: usize| {
            let node = NODES[index];
            let [x, y] = node.xy;
            let distance = if index == 0 { 68.0 } else { node.radius + 12.0 };
            let (dx, dy) = (control[0] - x, control[1] - y);
            let length = dx.hypot(dy);
            [x + dx / length * distance, y + dy / length * distance]
        };
        Self {
            start: rim(from),
            end: rim(to),
            control,
            color: NODES[if from == 0 { to } else { from }].color,
        }
    }

    fn draw(&self, g: &SmoothGraphics) {
        let [x, y] = self.start.map(|v| v as f32);
        let [cx, cy] = self.control.map(|v| v as f32);
        let [u, v] = self.end.map(|v| v as f32);
        g.move_to(x, y)
            .quadratic_curve_to(cx, cy, u, v, None)
            .stroke(StrokeStyle::new(5.0, self.color));
    }

    fn point(&self, t: f64) -> [f32; 2] {
        let u = 1.0 - t;
        std::array::from_fn(|i| {
            (u * u * self.start[i] + 2.0 * u * t * self.control[i] + t * t * self.end[i]) as f32
        })
    }
}

struct Display {
    dash: f64,
    gap: f64,
    scale: f64,
}

fn presets() -> Timeline<Display> {
    type Change = Tween<Display>;
    let mut track = Timeline::default();
    track
        .repeat(Repeat::Forever, false, 0.0)
        .defaults(1.4, Ease::SineInOut);
    for [dash, gap] in [[4.0, 10.0], [26.0, 8.0], [12.0, 6.0]] {
        track.add(At::After(1.2), Change::to(|d| &mut d.dash, dash));
        track.add(At::Together, Change::to(|d| &mut d.gap, gap));
        track.add(
            At::Together,
            Change::from_to(None, |d| &mut d.scale, 1.06, 1.0)
                .duration(0.4)
                .ease(Ease::BackOut(2.0)),
        );
    }
    track
}

fn labels(cx: &mut Context<'_>, parent: NodeId) -> Result<NodeId, Box<dyn std::error::Error>> {
    let value =
        Label::new(26.0, 0xffb9c8)
            .bold()
            .add(cx, parent, [640.0, 112.0], "dash: 12  gap:  6")?;
    Label::new(14.0, 0x9fb6cf).add(
        cx,
        parent,
        [640.0, 146.0],
        "dash and gap are uniforms: tweening them never rebuilds the geometry",
    )?;
    let caption = Label::new(15.0, 0x9fb6cf);
    caption.add(
        cx,
        parent,
        [640.0, 600.0],
        "one DashLineShader dashes every stroke of the contexts it is set on",
    )?;
    caption.add(
        cx,
        parent,
        [640.0, 628.0],
        "fills are skipped, so the nodes are drawn by their own SmoothGraphics",
    )?;
    Ok(value)
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    setup(cx, demo, [], |cx, demo, _| network(cx, demo))
}

fn network(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(demo.stage(), group)?;
    let dashes = DashLineShader::new(12.0, 6.0);
    let routes = SmoothGraphics::new();
    routes.set_dash_line(Some(&dashes));
    let curves = ROUTES.map(|(from, to, bend)| Route::new(from, to, bend));
    for curve in &curves {
        curve.draw(&routes);
    }
    let routes = cx.scene.create_view(routes);
    cx.scene.add_child(group, routes)?;
    let ring = SmoothGraphics::new();
    ring.set_dash_line(Some(&dashes))
        .circle(0.0, 0.0, 40.0)
        .stroke(StrokeStyle::new(4.0, YELLOW));
    let ring = cx.scene.create_view(ring);
    let hexagon = SmoothGraphics::new();
    hexagon
        .set_dash_line(Some(&dashes))
        .regular_poly(0.0, 0.0, 62.0, 6, 0.0, None)
        .stroke(StrokeStyle::new(3.0, FillStyle::new(0xffffff, 0.6)));
    let hexagon = cx.scene.create_view(hexagon);
    for node in [ring, hexagon] {
        cx.scene.set_position(node, NODES[0].xy.map(|v| v as f32))?;
        cx.scene.add_child(group, node)?;
    }

    // Draw filled shapes separately from the three dashed contexts.
    let mut stations = Vec::new();
    for station in NODES {
        let node = SmoothGraphics::new();
        let r = station.radius as f32;
        node.circle(0.0, 0.0, r + 9.0)
            .fill(FillStyle::new(station.color, 0.18));
        node.circle(0.0, 0.0, r).fill(station.color);
        node.circle(0.0, 0.0, r * 0.4).fill(0xffffff);
        let node = cx.scene.create_view(node);
        cx.scene.set_position(node, station.xy.map(|v| v as f32))?;
        stations.push(node);
    }
    for &node in stations[1..].iter().chain(&stations[..1]) {
        cx.scene.add_child(group, node)?;
    }

    let mut packets = Vec::new();
    for (index, route) in curves.into_iter().take(4).enumerate() {
        let dot = SmoothGraphics::new();
        dot.circle(0.0, 0.0, 12.0)
            .fill(FillStyle::new(route.color, 0.25));
        dot.circle(0.0, 0.0, 6.0).fill(0xffffff);
        let node = cx.scene.create_view(dot);
        cx.scene.set_alpha(node, 0.0)?;
        cx.scene.add_child(group, node)?;
        let travel = Timing {
            delay: index as f64 * 0.6,
            repeat: Repeat::Forever,
            repeat_delay: 1.2,
            ..Timing::new(2.4)
        };
        packets.push((node, route, travel));
    }

    let value = labels(cx, group)?;
    let mut track = presets();
    let mut display = Display {
        dash: 12.0,
        gap: 6.0,
        scale: 1.0,
    };
    let mut elapsed = 0.0;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        let dt = tick.delta_ms / 1000.0;
        elapsed += dt;
        track.advance(&mut display, dt);
        dashes.set_dash(display.dash as f32);
        dashes.set_gap(display.gap as f32);
        cx.scene.set_scale(value, [display.scale as f32; 2])?;
        Label::update(
            cx,
            value,
            format!(
                "dash: {:2}  gap: {:2}",
                display.dash.round() as u32,
                display.gap.round() as u32
            ),
        )?;

        for (node, curve, travel) in &packets {
            if let Some(at) = travel.at(elapsed) {
                let t = Ease::SineInOut.value(0.0, 1.0, at.progress);
                cx.scene.set_position(*node, curve.point(1.0 - t))?;
                cx.scene.set_alpha(*node, (PI * t).sin() as f32)?;
            }
        }
        for (node, duration, angle) in [(ring, 18.0, TAU), (hexagon, 30.0, -TAU)] {
            let spin = Timing {
                repeat: Repeat::Forever,
                ..Timing::new(duration)
            };
            if let Some(at) = spin.at(elapsed) {
                cx.scene
                    .set_rotation(node, Ease::None.value(0.0, angle, at.progress) as f32)?;
            }
        }
        for (index, &node) in stations.iter().enumerate() {
            let pulse = Timing {
                delay: index as f64 * 0.25,
                repeat: Repeat::Forever,
                yoyo: true,
                ..Timing::new(1.3)
            };
            if let Some(at) = pulse.at(elapsed) {
                let scale = Ease::SineInOut.value(1.0, 1.12, at.progress);
                cx.scene.set_scale(node, [scale as f32; 2])?;
            }
        }
        Ok(())
    });
    Ok(())
}

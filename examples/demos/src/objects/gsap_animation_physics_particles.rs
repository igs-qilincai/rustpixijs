// Independent implementation of the ring trajectories in PixiJS v8.24.0
// examples/gsap_animation_physics_particles.ts using constant acceleration.

use rpixi::app::{Context, UpdatePriority};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeId, NodeKind, StrokeStyle};

use crate::common::{Ease, Physics2D, Repeat, Timing};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_animation_physics_particles", start).with_setup(Setup {
    background: "black",
    ..Setup::DEFAULT
});

struct Ring {
    node: NodeId,
    origin: [f64; 2],
    trajectory: Physics2D,
    cycle: Timing,
}

impl Ring {
    fn draw(&self, cx: &mut Context<'_>, elapsed: f64) -> DemoResult {
        if let Some(phase) = self.cycle.at(elapsed) {
            let xy = self.trajectory.at(self.origin, phase.time);
            // The stock demo loads PixiPlugin but never registers the PixiJS
            // namespace with it. In the reference the rings fade at constant size.
            let alpha = Ease::Power1Out.value(1.0, 0.0, phase.progress);
            cx.scene.set_position(self.node, xy.map(|v| v as f32))?;
            cx.scene.set_alpha(self.node, alpha as f32)?;
        }
        Ok(())
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    const RINGS: usize = 160;
    let screen = demo.screen();
    let field = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(demo.stage(), field)?;
    let mut rings = Vec::with_capacity(RINGS);
    for index in 0..RINGS {
        let fraction = index as f64 / RINGS as f64;
        let hue = fraction * 300.0 - 5.0;
        let radius = 5.0 + 35.0 * demo.random();
        let speed = 100.0 + 200.0 * demo.random();
        let direction = -80.0 - 20.0 * demo.random();
        let period = 2.0 + 4.0 * demo.random();

        let node = cx.scene.create(NodeKind::Container);
        let outline = Graphics::new();
        outline
            .circle(0.0, 0.0, radius as f32)
            .fill(FillStyle::new(0, 0.0))
            .stroke(StrokeStyle::new(2.0, format!("hsl({hue},100%,50%)")));
        let circle = cx.scene.create(outline);
        cx.scene.add_child(node, circle)?;
        cx.scene.add_child(field, node)?;
        let ring = Ring {
            node,
            origin: [
                fraction * f64::from(screen.width),
                f64::from(screen.height) + 10.0,
            ],
            trajectory: Physics2D::new(speed, direction, 100.0),
            cycle: Timing {
                repeat: Repeat::Forever,
                delay: -0.2 * index as f64,
                ..Timing::new(period)
            },
        };
        ring.draw(cx, 0.0)?;
        rings.push(ring);
    }
    let mut elapsed = 0.0;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        elapsed += tick.delta_ms / 1000.0;
        for ring in &rings {
            ring.draw(cx, elapsed)?;
        }
        Ok(())
    });
    Ok(())
}

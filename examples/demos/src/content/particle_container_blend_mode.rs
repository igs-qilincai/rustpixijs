// Recreated from the appearance and behavior of the pixijs-site particle-container_blend-mode demo.

use std::f64::consts::TAU;

use rpixi::app::{Context, UpdatePriority};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{BlendMode, FillStyle, NodeId, NodeKind, TextureId};
use rpixi_core::math::Point;
use rpixi_core::objects::{Particle, ParticleContainer, ParticleId};
use rpixi_core::scene::Scene;
use rpixi_render::GenerateTextureOptions;
use rpixi_text::text::Text;

use super::graphics_fill_pattern_space::divider;
use super::graphics_svg_export::{caption, sono};
use crate::common::{At, Repeat, STANDARD_SETUP, Timeline, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("particle-container_blend-mode", start).with_setup(STANDARD_SETUP);

fn glow(cx: &mut Context<'_>) -> Result<TextureId, Box<dyn std::error::Error>> {
    let g = Graphics::new();
    for radius in (1..=13).rev() {
        g.circle(0., 0., 2. * radius as f32)
            .fill(FillStyle::new(0xffffff, 17. / 255.));
    }
    let node = cx.scene.create(g);
    let region = cx.scene.local_bounds(node)?.rectangle();
    let texture = cx.generate_texture(
        node,
        &GenerateTextureOptions {
            resolution: Some(2.),
            ..GenerateTextureOptions::new(region)
        },
    )?;
    cx.scene.destroy(node)?;
    Ok(texture)
}

const COUNT: usize = 420;

struct Orbit {
    radius: f64,
    angle: f64,
    phase: f64,
}

impl Orbit {
    fn new(i: usize, angle: f64, phase: f64) -> Self {
        let radius = 22. + 158. * i as f64 / COUNT as f64;
        let arm = (i % 3) as f64 * TAU / 3.;
        Self {
            radius,
            angle: arm + 0.021 * radius + angle * 0.5,
            phase: TAU * phase,
        }
    }

    fn position(&self, center: f64, seconds: f64) -> Point {
        // Faster near the center. A separate oscillation widens each arm.
        let angle = self.angle + (0.36 + 40.8 / self.radius) * seconds;
        let radius = self.radius + 7. * (1.4 * seconds + self.phase).sin();
        Point::new(
            (center + radius * angle.cos()) as f32,
            (350. + 0.62 * radius * angle.sin()) as f32,
        )
    }
}

struct Cloud {
    center: f64,
    layer: NodeId,
    dots: NodeId,
    particles: Vec<(ParticleId, Orbit)>,
}

impl Cloud {
    fn spawn(
        scene: &mut Scene,
        app: &DemoApp,
        image: TextureId,
        center: f64,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let layer = scene.create(NodeKind::Container);
        scene.add_child(app.stage(), layer)?;
        let mut group = ParticleContainer::new();
        let mut particles = Vec::with_capacity(COUNT);
        let palette = [0x7fd1ff, 0xb892ff, 0xff8fd1, 0xfff0b0];
        for i in 0..COUNT {
            let mut dot = Particle::new(image);
            dot.anchor = Point::splat(0.5);
            dot.set_tint(palette[i % palette.len()])?;
            dot.scale = Point::splat((0.18 + 0.5 * app.random()) as f32);
            dot.set_alpha((0.5 + 0.5 * app.random()) as f32);
            let orbit = Orbit::new(i, app.random(), app.random());
            particles.push((group.add_particle(dot), orbit));
        }
        let dots = scene.create_view(group);
        scene.add_child(layer, dots)?;
        Ok(Self {
            center,
            layer,
            dots,
            particles,
        })
    }

    fn advance(&self, scene: &mut Scene, t: f64) -> DemoResult {
        let group = scene
            .view_mut::<ParticleContainer>(self.dots)
            .ok_or("missing particles")?;
        for (id, orbit) in &self.particles {
            let particle = group.particle_mut(*id).ok_or("missing particle")?;
            particle.position = orbit.position(self.center, t);
        }
        Ok(())
    }
}

const DEFAULT: &str = "parent.blendMode = 'normal'";
const ADD: &str = "parent.blendMode = 'add'";

fn blending() -> Timeline<bool> {
    let mut switches = Timeline::default();
    switches
        .call(At::Seconds(1.5), |add| *add = true)
        .call(At::Seconds(4.5), |add| *add = false)
        .repeat(Repeat::Forever, false, 6.4);
    switches
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    setup(cx, demo, [], |cx, app, _| {
        let stage = app.stage();
        divider(cx, app, 510.)?;
        let image = glow(cx)?;
        let left = Cloud::spawn(cx.scene, app, image, 355.)?;
        let right = Cloud::spawn(cx.scene, app, image, 925.)?;
        caption(cx, stage, [355., 156.], DEFAULT, sono(19., 700, 0xffd4ea))?;
        let title = caption(cx, stage, [925., 156.], DEFAULT, sono(19., 700, 0xffd4ea))?;
        caption(
            cx,
            stage,
            [640., 552.],
            "blend mode set on the parent — the ParticleContainer now inherits it",
            sono(15., 600, 0x9fb6cf),
        )?;

        let mut switches = blending();
        let mut add = false;
        let mut elapsed = 0.;
        app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            let dt = tick.delta_ms / 1000.;
            let previous = add;
            switches.advance(&mut add, dt);
            if add != previous {
                // Only the parent gets a blend mode. The ParticleContainer inherits it.
                cx.scene.set_blend(
                    right.layer,
                    if add {
                        BlendMode::Add
                    } else {
                        BlendMode::Normal
                    },
                )?;
                let title = cx
                    .scene
                    .view_mut::<Text>(title)
                    .ok_or("missing blend mode")?;
                title.set_text(if add { ADD } else { DEFAULT });
                title.style_mut().fill = FillStyle::new(if add { 0x9dffe0 } else { 0xffd4ea }, 1.);
            }
            elapsed += dt;
            left.advance(cx.scene, elapsed)?;
            right.advance(cx.scene, elapsed)
        });
        Ok(())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_parent_repeats_while_the_orbits_keep_moving() {
        let mut switches = blending();
        let mut add = false;
        for frame in 1..=1080 {
            switches.advance(&mut add, 1. / 60.);
            assert_eq!(add, matches!(frame, 90..270 | 744..924));
        }
    }

    #[test]
    fn seeded_orbits_cover_three_arms_and_keep_speed_at_their_rest_radius() {
        let random = crate::player::random::Random::default();
        for (i, point) in [
            [369.76556, 363.49872],
            [328.24112, 356.70004],
            [366.75656, 336.28195],
        ]
        .into_iter()
        .enumerate()
        {
            random.next();
            random.next();
            let orbit = Orbit::new(i, random.next(), random.next());
            let now = orbit.position(355., 1. / 60.);
            assert!((now.x - point[0]).abs() < 0.0001 && (now.y - point[1]).abs() < 0.0001);
        }
    }
}

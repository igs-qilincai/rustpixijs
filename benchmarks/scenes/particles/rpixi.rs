//! See pixi.js for the same positions and speeds.

use rpixi::app::Context;
use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_core::objects::{Particle, ParticleContainer, ParticleId};

use crate::random::Random;
use crate::scene::{Content, Create, Error, Options, SIZE};
use crate::textures::sheet;

pub const CREATE: Option<Create> = Some(create);

struct Motion {
    x: f64,
    y: f64,
    speed_x: f64,
    speed_y: f64,
}

impl Motion {
    fn start(random: &mut Random) -> (Self, f32) {
        let x = random.between(0.0, f64::from(SIZE[0]));
        let y = random.between(0.0, f64::from(SIZE[1]));
        let rotation = random.between(0.0, 6.0);
        let speed_x = random.between(-3.0, 3.0);
        let speed_y = random.between(-3.0, 3.0);
        random.between(-0.1, 0.1); // The spin draw in sprites.
        (
            Self {
                x,
                y,
                speed_x,
                speed_y,
            },
            rotation as f32,
        )
    }

    fn position(&self) -> Point {
        Point::new(self.x as f32, self.y as f32)
    }

    fn advance(&mut self) {
        self.x += self.speed_x;
        self.y += self.speed_y;
        if self.x < 0.0 || self.x > f64::from(SIZE[0]) {
            self.speed_x = -self.speed_x;
        }
        if self.y < 0.0 || self.y > f64::from(SIZE[1]) {
            self.speed_y = -self.speed_y;
        }
    }
}

struct Particles {
    node: NodeId,
    movers: Vec<(ParticleId, Motion)>,
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let textures = sheet(&mut cx.scene.textures, 16)?;
    let mut random = Random::new(1);
    let mut container = ParticleContainer::new();
    let mut movers = Vec::with_capacity(options.count);
    for i in 0..options.count {
        let (motion, rotation) = Motion::start(&mut random);
        let mut p = Particle::new(textures[i % textures.len()].clone());
        p.position = motion.position();
        p.anchor = Point::splat(0.5);
        p.rotation = rotation;
        movers.push((container.add_particle(p), motion));
    }
    let node = cx.scene.create_view(container);
    cx.scene.add_child(stage, node)?;
    Ok(Box::new(Particles { node, movers }))
}

impl Content for Particles {
    fn change(&mut self, cx: &mut Context<'_>, _: u32) -> Result<(), Error> {
        let container = cx
            .scene
            .view_mut::<ParticleContainer>(self.node)
            .ok_or("missing particle container")?;
        for (id, motion) in &mut self.movers {
            motion.advance();
            let particle = container.particle_mut(*id).ok_or("missing particle")?;
            particle.position = motion.position();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_bounce_after_passing_the_edge() {
        let mut motion = Motion {
            x: 0.5,
            y: f64::from(SIZE[1]) - 1.0,
            speed_x: -1.0,
            speed_y: 1.5,
        };
        motion.advance();
        assert_eq!(motion.position(), Point::new(-0.5, SIZE[1] as f32 + 0.5));
        motion.advance();
        assert_eq!(motion.position(), Point::new(0.5, SIZE[1] as f32 - 1.0));
    }
}

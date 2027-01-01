// Ported from PixiJS v8.24.0 tests/visual/scenes/particle-container/{particle,particle-filter}.scene.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::{Effects, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::objects::{Particle, ParticleContainer};
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::ColorMatrixFilter;

use crate::engine::SceneError;
use crate::scene::{Scene, SceneContext};

pub const PARTICLES: Scene = Scene::new("particle", |cx| Box::pin(particles(cx)));
pub const FILTER: Scene = Scene::new("particle-filter", |cx| Box::pin(filter(cx)));

async fn particles(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let bunny: Texture = stage.load("bunny.png").await?;
    let profile: Texture = stage.load("profile-abel@2x.jpg").await?;
    let mut sprites = ParticleContainer::new();
    for i in 0..100 {
        let mut p = Particle::new(bunny.clone());
        p.position = Point::new(((i % 10) * 10) as f32, ((i / 10) * 10) as f32);
        p.rotation = (f64::from(i) * 0.01) as f32;
        p.set_alpha(i as f32 / 100.0);
        if i % 2 == 0 {
            p.set_tint("red")
                .map_err(|e| SceneError::Engine(e.to_string()))?;
        }
        sprites.add_particle(p);
    }
    stage.add(NodeKind::Custom(Box::new(sprites)))?;
    let mut picture = Particle::new(profile);
    picture.anchor = Point::splat(0.5);
    picture.position = Point::splat(64.0);
    picture.scale = Point::splat(0.6);
    let mut front = ParticleContainer::new();
    front.add_particle(picture);
    stage.add(NodeKind::Custom(Box::new(front)))?;
    Ok(())
}

async fn filter(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    let bunny: Texture = stage.load("bunny.png").await?;
    let mut sprites = ParticleContainer::new();
    for i in 0..9 {
        let mut p = Particle::new(bunny.clone());
        p.position = Point::new(((i % 3) * 20) as f32, ((i / 3) * 20) as f32);
        sprites.add_particle(p);
    }
    let node = stage.add(NodeKind::Custom(Box::new(sprites)))?;
    let filter = ColorMatrixFilter::new();
    filter.hue(90.0, true);
    let effects = Effects {
        filters: Some(vec![filter.filter()].into()),
        filter_area: Some(Rectangle::new(30.0, 30.0, 80.0, 80.0)),
        ..Effects::default()
    };
    let scene = stage.scene();
    scene.set_position(node, [30.0, 30.0])?;
    Ok(scene.set_effects(node, effects)?)
}

//! Many equal things that a pipe of their own draws.

use std::cell::RefCell;
use std::rc::Rc;

use crate::bounds::Bounds;
use crate::interface::contract::Stage;
use crate::interface::testing::Step;
use crate::interface::{
    BlendMode, Buffer, BufferUsage, ElementKey, EmitContext, Payload, Pending, PipeId, Structure,
    TextureId, UpdateContext, ValidateContext, View,
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// The payload stays the same, so frames only touch the buffer.
struct Particles {
    texture: RefCell<Option<TextureId>>,
    /// Position of each particle.
    dynamic: Buffer,
}

struct ParticleContainer {
    particles: Vec<[f32; 2]>,
    /// The application gives the bounds, because computing them would be slow.
    bounds: Bounds,
    shared: Rc<Particles>,
}

const PIPE: PipeId = PipeId("particle");

impl ParticleContainer {
    fn payload(&self) -> Payload {
        Payload::from(self.shared.clone())
    }
}

impl View for ParticleContainer {
    fn bounds(&self) -> Bounds {
        self.bounds.clone()
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let floats = self.particles.as_flattened();
        let bytes = floats.iter().flat_map(|value| value.to_le_bytes());
        if let Err(error) = self.shared.dynamic.replace(bytes.collect()) {
            ctx.report(error);
        }
        // The number of particles is no structure.
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        ctx.custom(ElementKey(0), PIPE, BlendMode::Inherit, self.payload());
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        ctx.custom(ElementKey(0), self.payload());
    }
}

#[test]
fn particles_change_without_a_rebuild() {
    let mut stage = Stage::new();
    let shared = Rc::new(Particles {
        texture: RefCell::default(),
        dynamic: Buffer::new(BufferUsage::Vertex, Vec::new()),
    });
    let node = stage.add(ParticleContainer {
        particles: vec![[0.0; 2]; 100],
        bounds: Bounds::new(0.0, 0.0, 100.0, 100.0),
        shared: shared.clone(),
    });
    stage.frame();
    let seen = shared.dynamic.revision();

    let view = stage.scene.view_mut::<ParticleContainer>(node).unwrap();
    view.particles.push([1.0; 2]);
    assert!(!stage.frame());
    let steps = &stage.renderer.recording().steps;
    let drawn = steps.iter().find_map(|step| match step {
        Step::Custom { payload, .. } => payload.get::<Particles>(),
        _ => None,
    });
    let drawn = drawn.unwrap();
    assert_eq!(drawn.dynamic.read(<[u8]>::len), 101 * 8);
    let outdated = drawn
        .dynamic
        .pending(Some(seen), |_, pending| pending == Pending::Everything);
    assert!(outdated && drawn.texture.borrow().is_none());
}

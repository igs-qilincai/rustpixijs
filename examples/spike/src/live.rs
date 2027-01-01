//! Scenes that change in every frame. The page does the same with PixiJS and compares whole frames.
//!
//! Each kind of scene has a module here and a file in `harness/page/scenes`, which also has the cases to measure.

mod filters;
mod graphics;
mod masks;
mod sprites;

use js_sys::{Object, Reflect};
use rpixi_core::interface::{
    FrameInput, NodeId, NodeKind, RenderOptions, RenderTarget, Renderer, TextureDescriptor,
    TextureId,
};
use rpixi_core::scene::Scene;
use rpixi_render::WgpuRenderer;

use crate::run::Error;

const WIDTH: usize = 1024;
const HEIGHT: usize = 768;

/// The content of a scene.
trait Content {
    /// What an application does before the frame `step`, which starts with 1.
    fn change(&mut self, scene: &mut Scene, step: usize) -> Result<(), Error>;
}

/// What a case asks for, by the names in the file of the page.
pub struct Options(pub Object);

impl Options {
    fn number(&self, name: &str) -> Option<usize> {
        let number = Reflect::get(&self.0, &name.into()).ok()?.as_f64()?;
        Some(number as usize)
    }

    fn is(&self, name: &str) -> bool {
        Reflect::get(&self.0, &name.into()).is_ok_and(|value| value.is_truthy())
    }

    fn text(&self, name: &str) -> Option<String> {
        Reflect::get(&self.0, &name.into()).ok()?.as_string()
    }
}

pub struct Live {
    scene: Scene,
    root: NodeId,
    target: TextureId,
    content: Box<dyn Content>,
    step: usize,
}

impl Live {
    pub fn new(options: &Options) -> Result<Self, Error> {
        let mut scene = Scene::new();
        let descriptor = TextureDescriptor::new(WIDTH as u32, HEIGHT as u32);
        let target = scene.textures.create_target(descriptor)?;
        let root = scene.create(NodeKind::Container);
        let content: Box<dyn Content> = match options.text("scene").as_deref() {
            Some("filters") => Box::new(filters::Filters::new(&mut scene, root, options)?),
            Some("graphics") => Box::new(graphics::ManyGraphics::new(&mut scene, root, options)?),
            Some("masks") => Box::new(masks::Masks::new(&mut scene, root, options)?),
            Some("sprites") => Box::new(sprites::Sprites::new(&mut scene, root, options)?),
            other => return Err(format!("unknown scene {other:?}").into()),
        };
        Ok(Self {
            scene,
            root,
            target,
            content,
            step: 0,
        })
    }

    pub fn change(&mut self) -> Result<(), Error> {
        self.step += 1;
        self.content.change(&mut self.scene, self.step)
    }

    pub fn update(&mut self) -> Result<(), Error> {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        if report.errors.is_empty() {
            return Ok(());
        }
        Err(format!("{:?}", report.errors).into())
    }

    /// Draws into a texture, so that no display limits the rate. Returns the number of draw calls.
    pub fn render(&mut self, renderer: &mut WgpuRenderer) -> Result<u32, Error> {
        let options = RenderOptions {
            target: RenderTarget::texture(self.target),
            clear: Some([0.0, 0.0, 0.0, 1.0]),
            transform: None,
        };
        let mut frame = self.scene.render_frame().ok_or("nothing to draw")?;
        renderer.render(&mut frame, &options)?;
        Ok(renderer.stats().draw_calls)
    }
}

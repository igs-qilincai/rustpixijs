//! A scene with nodes, for tests in which the instructions themselves do not matter.

use std::rc::Rc;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    BlendMode, CacheOptions, CaptureOptions, CapturedImage, Effects, Filter, FrameInput, NodeId,
    NodeKind, RenderError, RenderFrame, RenderOptions, Renderer, TextureDescriptor, TextureId,
};
use rpixi_core::scene::Scene;
use rpixi_render::filter::{AlphaFilter, BlurFilter, NoiseFilter};
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};

use crate::harness::{TIMEOUT, image, open, target};
use crate::random::Drawing;

pub struct World {
    pub scene: Scene,
    pub root: NodeId,
    pub renderer: WgpuRenderer,
    pub resolution: f32,
}

impl Drawing for World {
    fn parts(&mut self) -> (&mut WgpuRenderer, RenderFrame<'_>) {
        self.update();
        (&mut self.renderer, self.scene.render_frame().unwrap())
    }
}

impl World {
    pub async fn new(backends: Backends) -> Self {
        Self::of(open(backends).await)
    }

    pub async fn with(options: RendererOptions<'_>) -> Self {
        let resolution = options.resolution;
        let world = Self::of(WgpuRenderer::new(options).await.unwrap());
        Self {
            resolution,
            ..world
        }
    }

    fn of(renderer: WgpuRenderer) -> Self {
        let mut scene = Scene::new();
        let root = scene.create(NodeKind::Container);
        Self {
            scene,
            root,
            renderer,
            resolution: 1.0,
        }
    }

    pub fn add(&mut self, parent: NodeId, kind: impl Into<NodeKind>) -> NodeId {
        let node = self.scene.create(kind.into());
        self.scene.add_child(parent, node).unwrap();
        node
    }

    pub fn container(&mut self, parent: NodeId, x: f32, y: f32) -> NodeId {
        let node = self.add(parent, NodeKind::Container);
        self.scene.set_position(node, [x, y]).unwrap();
        node
    }

    /// Rectangles of the given colors.
    pub fn rects(&mut self, parent: NodeId, rects: &[([f32; 4], u32)]) -> NodeId {
        let graphics = Graphics::new();
        for ([x, y, width, height], color) in rects {
            graphics.rect(*x, *y, *width, *height).fill(*color);
        }
        self.add(parent, graphics)
    }

    pub fn rect(&mut self, parent: NodeId, area: [f32; 4], color: u32) -> NodeId {
        self.rects(parent, &[(area, color)])
    }

    pub fn filter(&mut self, node: NodeId, filters: impl IntoIterator<Item = Filter>) {
        let effects = Effects {
            filters: Some(filters.into_iter().collect::<Rc<[_]>>()),
            ..self.scene.effects(node).cloned().unwrap_or_default()
        };
        self.scene.set_effects(node, effects).unwrap();
    }

    fn update(&mut self) {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: self.resolution,
            delta_ms: 0.0,
        });
        assert!(report.errors.is_empty(), "{:?}", report.errors);
    }

    /// Something to draw with filters, blend modes and caches: everything that keeps textures or pipelines. The middle
    /// one of the `filters` comes between two others.
    pub fn with_effects(&mut self, filters: [Option<Filter>; 3]) -> [NodeId; 3] {
        let [first, second, third] = filters;
        let root = self.root;
        self.rect(root, [0.0, 0.0, 16.0, 16.0], 0x4080c0);
        let cached = self.container(root, 1.0, 1.0);
        let options = CacheOptions::default();
        self.scene.set_cache(cached, Some(options)).unwrap();
        let blurred = self.rect(cached, [0.0, 0.0, 6.0, 6.0], 0xff8000);
        let blur = || BlurFilter::new(2.0).filter();
        self.filter(blurred, first.into_iter().chain([blur()]));
        let noisy = self.rect(root, [8.0, 1.0, 6.0, 6.0], 0x00ff80);
        let noise = NoiseFilter::with_seed(0.5, 0.5).filter();
        self.filter(noisy, [blur()].into_iter().chain(second).chain([noise]));
        let pale = self.container(root, 2.0, 7.0);
        self.rect(pale, [0.0, 0.0, 8.0, 8.0], 0xc0c0c0);
        let inverted = self.rect(pale, [2.0, 2.0, 9.0, 4.0], 0xffc0ff);
        self.scene
            .set_blend(inverted, BlendMode::Difference)
            .unwrap();
        let alpha = AlphaFilter::new(0.5).filter();
        self.filter(pale, third.into_iter().chain([alpha]));
        let above = self.rect(root, [5.0, 5.0, 6.0, 6.0], 0x80ff80);
        self.scene.set_blend(above, BlendMode::Overlay).unwrap();
        [cached, noisy, pale]
    }

    pub async fn capture_with(&mut self, options: &CaptureOptions) -> CapturedImage {
        self.update();
        let mut frame = self.scene.render_frame().unwrap();
        self.renderer.capture(&mut frame, options).await.unwrap()
    }

    /// The size is in pixels.
    pub async fn capture(&mut self, width: u32, height: u32) -> CapturedImage {
        self.capture_with(&image(width, height)).await
    }

    /// Draws into a texture of the library after clearing it.
    pub fn render_to(&mut self, id: TextureId) -> Result<(), RenderError> {
        self.update();
        let mut frame = self.scene.render_frame().unwrap();
        let options = RenderOptions {
            target: target(id),
            clear: Some([0.0; 4]),
            transform: None,
        };
        self.renderer.render(&mut frame, &options)
    }

    pub async fn read(&mut self, id: TextureId) -> CapturedImage {
        let library = &self.scene.textures;
        let image = self.renderer.read_texture(library, id, None, TIMEOUT);
        image.await.unwrap()
    }

    pub fn target(&mut self, width: u32, height: u32) -> TextureId {
        let descriptor = TextureDescriptor::new(width, height);
        self.scene.textures.create_target(descriptor).unwrap()
    }
}

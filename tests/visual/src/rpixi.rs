//! rpixi as an [`Engine`]: an application whose frames are captured instead of shown.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use rpixi::app::{App, AppOptions};
use rpixi::assets::{AssetError, FromAsset, UnresolvedAsset};
use rpixi_core::interface::{
    Backend as UsedBackend, CaptureOptions, NodeId, NodeKind, RenderError, RenderOptions,
    RenderTarget, Renderer, SceneError as TreeError, Texture, TextureDescriptor, TextureError,
    TextureId,
};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_render::gpu::{GpuOptions, Screen};
use rpixi_render::{RendererOptions, wgpu};

use crate::engine::{Backend, Engine, EngineInfo, SceneError, Setup};
use crate::fault::{Fault, injected};
use crate::frame::Frame;
use crate::platform::UpstreamPlatform;
use crate::scene::Assets;

pub struct RpixiEngine {
    /// The first stage takes it.
    app: Option<App>,
    info: EngineInfo,
}

/// What a scene draws into, like the `scene` that the upstream scenes get. It lies in the stage of the application, so
/// it can be hidden.
pub struct RpixiStage {
    pub app: App,
    pub root: NodeId,
    setup: Setup,
    /// Where [`RpixiStage::render`] draws.
    target: Option<TextureId>,
    white: Option<Texture>,
    draw_calls: Option<u32>,
}

impl RpixiStage {
    fn new(mut app: App, setup: &Setup) -> Result<Self, SceneError> {
        let mut cx = app.context();
        cx.resize(setup.width as f32, setup.height as f32, 1.0);
        let root = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(cx.app.stage(), root)?;
        Ok(Self {
            app,
            root,
            setup: *setup,
            target: None,
            white: None,
            draw_calls: None,
        })
    }

    pub const fn scene(&mut self) -> &mut Scene {
        self.app.context().scene
    }

    /// Adds a node to [`RpixiStage::root`].
    pub fn add(&mut self, kind: impl Into<NodeKind>) -> Result<NodeId, SceneError> {
        let root = self.root;
        let scene = self.scene();
        let node = scene.create(kind);
        scene.add_child(root, node)?;
        Ok(node)
    }

    /// Loads an asset with the loaders of rpixi. Names refer to `tests/visual/assets` of the upstream checkout and
    /// those that start with a slash to the checkout itself.
    pub async fn load<T: FromAsset + 'static>(
        &mut self,
        asset: impl Into<UnresolvedAsset>,
    ) -> Result<T, SceneError> {
        let loaded = Rc::new(RefCell::new(None));
        let mut cx = self.app.context();
        let loading = cx.app.assets.load::<T>(asset);
        let slot = Rc::clone(&loaded);
        cx.spawn(loading, move |_, result| *slot.borrow_mut() = Some(result));
        self.app.settled().await;
        let result = loaded.take();
        let result = result.ok_or_else(|| SceneError::Engine("nothing was loaded".to_owned()));
        Ok(result??)
    }

    /// A white pixel, like `Texture.WHITE`.
    pub fn white(&mut self) -> Result<Texture, SceneError> {
        if let Some(white) = &self.white {
            return Ok(white.clone());
        }
        let descriptor = TextureDescriptor::new(1, 1);
        let white = self.scene().textures.create(descriptor, vec![255; 4])?;
        Ok(self.white.insert(white.into()).clone())
    }

    /// Draws everything once before the scene goes on, like `renderer.render(scene)`.
    pub fn render(&mut self) -> Result<(), SceneError> {
        let mut cx = self.app.context();
        let target = match self.target {
            Some(target) => target,
            None => {
                let descriptor = TextureDescriptor {
                    antialias: self.setup.antialias,
                    ..TextureDescriptor::new(self.setup.width, self.setup.height)
                };
                *self
                    .target
                    .insert(cx.scene.textures.create_target(descriptor)?)
            }
        };
        let options = RenderOptions {
            target: RenderTarget::texture(target),
            clear: Some(background(&self.setup)),
            transform: None,
        };
        cx.render(cx.app.stage(), &options)?;
        self.check_nodes()
    }

    /// The root texture of the last [`RpixiStage::render`], for scenes that copy from the canvas.
    pub(crate) const fn rendered_target(&self) -> Option<TextureId> {
        self.target
    }

    /// Fails the capture if it takes another number of draw calls.
    pub const fn expect_draw_calls(&mut self, count: u32) {
        self.draw_calls = Some(count);
    }

    /// Fails if something was wrong with a node since the last call.
    fn check_nodes(&mut self) -> Result<(), SceneError> {
        let errors = self.app.context().app.take_report().errors;
        let errors: Vec<_> = errors.iter().map(ToString::to_string).collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(SceneError::Engine(errors.join("; ")))
        }
    }

    async fn capture(&mut self) -> Result<Frame, SceneError> {
        let options = CaptureOptions {
            width: self.setup.width,
            height: self.setup.height,
            clear: background(&self.setup),
            transform: None,
            antialias: self.setup.antialias,
            timeout: Duration::from_secs(10),
        };
        let mut cx = self.app.context();
        let image = cx.capture(cx.app.stage(), 1.0, &options);
        let renderer = cx.app.wgpu();
        let actual = renderer.map_or(0, |renderer| renderer.stats().draw_calls);
        let image = image.await?;
        self.check_nodes()?;
        if let Some(expected) = self.draw_calls
            && actual != expected
        {
            let message = format!("{actual} draw calls instead of {expected}");
            return Err(SceneError::Engine(message));
        }
        Ok(Frame::new(image.width, image.height, image.pixels)?)
    }
}

/// The background color as `RenderOptions::clear`. Upstream also clears textures with it.
pub fn background(setup: &Setup) -> [f32; 4] {
    let [r, g, b] = setup.background;
    [r, g, b, 255].map(|channel| f32::from(channel) / 255.0)
}

/// Lets scenes use `?` with everything that rpixi returns.
macro_rules! engine_errors {
    ($($error:ty),+) => {
        $(impl From<$error> for SceneError {
            fn from(error: $error) -> Self {
                Self::Engine(error.to_string())
            }
        })+
    };
}

engine_errors!(AssetError, RenderError, TextureError, TreeError);

impl Engine for RpixiEngine {
    const NAME: &'static str = "rpixi";

    type Stage = RpixiStage;

    async fn open(backend: Backend, assets: &Assets) -> Result<Self, SceneError> {
        let backend = match (injected(), backend) {
            (Some(Fault::Fallback), Backend::WebGpu) => Backend::WebGl2,
            (Some(Fault::Fallback), Backend::WebGl2) => Backend::WebGpu,
            _ => backend,
        };
        open(backend, assets)
            .await
            .map_err(|message| SceneError::Backend { backend, message })
    }

    fn info(&self) -> EngineInfo {
        self.info.clone()
    }

    /// Nothing has to be done for `Setup::depth`, because targets get a depth buffer as soon as something needs one.
    async fn stage(&mut self, setup: &Setup) -> Result<RpixiStage, SceneError> {
        let app = self.app.take();
        let app = app.ok_or_else(|| SceneError::Engine("there is a stage already".to_owned()))?;
        RpixiStage::new(app, setup)
    }

    async fn capture(&mut self, mut stage: RpixiStage) -> Result<Frame, SceneError> {
        if let Some(fault) = injected() {
            show(fault, &mut stage)?;
        }
        let result = stage.capture().await;
        // Browsers report some errors late, and they explain a failed capture better than what it reports itself.
        let mut problems = Vec::new();
        if let Some(renderer) = stage.app.context().app.wgpu() {
            problems = renderer.gpu().take_errors();
            problems.extend(renderer.lost());
        }
        match result {
            Ok(frame) if problems.is_empty() => Ok(frame),
            Ok(_) => Err(SceneError::Engine(problems.join("; "))),
            Err(error) => {
                problems.insert(0, error.to_string());
                Err(SceneError::Engine(problems.join("; ")))
            }
        }
    }
}

/// Opens exactly the asked backend, without the fallback a game would want.
async fn open(backend: Backend, assets: &Assets) -> Result<RpixiEngine, String> {
    #[cfg(target_arch = "wasm32")]
    let screen = Some(Screen::Canvas(crate::web::create_canvas()?));
    #[cfg(not(target_arch = "wasm32"))]
    let screen: Option<Screen<'_>> = None;
    let options = AppOptions {
        renderer: RendererOptions {
            screen,
            gpu: GpuOptions {
                backends: match backend {
                    Backend::Metal => wgpu::Backends::METAL,
                    Backend::WebGpu => wgpu::Backends::BROWSER_WEBGPU,
                    Backend::WebGl2 => wgpu::Backends::GL,
                },
                ..GpuOptions::default()
            },
            ..RendererOptions::default()
        },
        auto_start: false,
        assets: rpixi::assets::Assets::with_platform(UpstreamPlatform::new(assets.clone())),
        ..AppOptions::default()
    };
    let mut app = App::open(options)
        .await
        .map_err(|error| error.to_string())?;
    let info = app.context().app.wgpu().map(|renderer| renderer.info());
    let info = info.ok_or("this is not the renderer of rpixi")?;
    let used = match info.backend {
        UsedBackend::Metal => Backend::Metal,
        UsedBackend::WebGpu => Backend::WebGpu,
        UsedBackend::WebGl2 => Backend::WebGl2,
        other => return Err(format!("wgpu opened {other:?} instead")),
    };
    #[cfg(target_arch = "wasm32")]
    let adapter = if info.adapter.is_empty() {
        // wgpu only passes on the description, which Chrome leaves empty.
        crate::web::adapter(used)
            .await
            .map_err(|error| error.to_string())?
    } else {
        info.adapter.clone()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let adapter = info.adapter.clone();
    Ok(RpixiEngine {
        app: Some(app),
        info: EngineInfo {
            backend: used,
            adapter,
        },
    })
}

/// Damages the sprite in the middle of the drawing order. The scenes of M0 consist of nothing but sprites.
fn show(fault: Fault, stage: &mut RpixiStage) -> Result<(), SceneError> {
    let root = stage.root;
    let scene = stage.scene();
    let sprites = scene.children(root).to_vec();
    let Some(&sprite) = sprites.get(sprites.len() / 2) else {
        return Ok(());
    };
    match fault {
        Fault::MissingSprite => scene.detach(sprite)?,
        Fault::WrongTexture => {
            let texture = |node| scene.view::<Sprite>(node).and_then(Sprite::texture);
            let source = texture(sprite).map(Texture::source);
            let mut textures = sprites.iter().filter_map(|&node| texture(node));
            let other = textures.find(|texture| Some(texture.source()) != source);
            if let Some(other) = other.cloned()
                && let Some(sprite) = scene.view_mut::<Sprite>(sprite)
            {
                sprite.set_texture(other);
            }
        }
        Fault::MovedSprite => {
            let position = scene.position(sprite);
            scene.set_position(sprite, [position.x + 1.0, position.y])?;
        }
        Fault::WrongTint => {
            let [r, g, b] = scene.tint(sprite);
            scene.set_tint(sprite, [r, g ^ 0x20, b])?;
        }
        // The others belong to the test double.
        _ => {}
    }
    Ok(())
}

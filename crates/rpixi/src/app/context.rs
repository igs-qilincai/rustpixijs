use std::any::Any;
use std::rc::Rc;

use rpixi_core::color::Color;
#[cfg(feature = "text")]
use rpixi_core::interface::Texture;
use rpixi_core::interface::{
    CaptureOptions, CapturedImage, FrameInput, FrameReport, LocalFuture, NodeId, NodeKind,
    RenderError, RenderFrame, RenderOptions, RenderTarget, TextureId,
};
use rpixi_core::scene::Scene;
use rpixi_core::shapes::Rectangle;
use rpixi_render::registry::Clock;
#[cfg(feature = "text")]
use rpixi_render::text::copy_texture;
use rpixi_render::texture::TexturePool;
use rpixi_render::{GenerateTextureOptions, WgpuRenderer};
#[cfg(all(feature = "text", feature = "bitmap-text"))]
use rpixi_text::TextError;
#[cfg(feature = "text")]
use rpixi_text::atlas::{GlyphAtlas, UnfilteredPicture};
#[cfg(feature = "bitmap-text")]
use rpixi_text::bitmap_library::BitmapFontLibrary;
#[cfg(all(feature = "text", feature = "bitmap-text"))]
use rpixi_text::bitmap_library::{BitmapFontId, BitmapFontInstallOptions};
#[cfg(feature = "text")]
use rpixi_text::font::FontLibrary;

use super::device::Device;
use super::resize::ResizeListeners;
use super::tasks::{Finish, Tasks};
use super::{Animations, AppRenderer, CullerOptions, ResizeTo, TaskId, Ticker};
use crate::assets::{AssetStores, Assets};
use crate::events::EventSystem;

/// What event handlers, callbacks of the ticker and finished tasks can work with.
///
/// It only exists between two updates of the scene, so all of it can be used at any time. Handlers get it as
/// `&mut Context<'_>` and can pass it on, for example to [`notify_listeners`](crate::events::notify_listeners).
///
/// The two fields can be borrowed at the same time, such as the textures of the scene and the pool of the application.
#[non_exhaustive]
pub struct Context<'a> {
    pub scene: &'a mut Scene,
    pub app: &'a mut Services,
}

/// Everything of an application but its scene.
pub struct Services {
    pub ticker: Ticker,
    pub animations: Animations,
    pub(super) prepare: super::prepare::Queue,
    pub assets: Assets,
    /// Textures for a short time. It knows the size of the screen.
    pub pool: TexturePool,
    /// What the screen is filled with before the stage is drawn.
    pub background: Color,
    /// Whether to do that. Otherwise the stage is drawn on top of what was drawn into the screen since it was last
    /// shown, and the rest is transparent, which looks black without a page behind it.
    pub clear_before_render: bool,
    /// Applies to the stage, including [`Context::render_stage`], before the scene update.
    pub culler: Option<CullerOptions>,
    /// Input and the mouse cursor.
    pub events: EventSystem,
    /// Metadata, activation and keyboard focus for the last screen draw.
    pub accessibility: super::Accessibility,
    pub(super) stage: NodeId,
    pub(super) drawn: Option<NodeId>,
    pub(super) resize_listeners: ResizeListeners,
    pub(super) resize_to: Option<ResizeTo>,
    pub(super) is_resize_queued: bool,
    #[cfg(target_arch = "wasm32")]
    pub(super) page: super::web::Page,
    #[cfg(target_arch = "wasm32")]
    pub(super) dom: super::dom::Overlay,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) window: Option<std::sync::Arc<winit::window::Window>>,
    pub(super) renderer: Box<dyn AppRenderer>,
    pub(super) device: Device,
    pub(super) clock: Rc<dyn Clock>,
    pub(super) tasks: Tasks,
    /// Of everything that was drawn since the last frame.
    pub(super) report: FrameReport,
    pub(super) has_ended: bool,
}

/// The screen among those that a [`TexturePool`] knows.
const SCREEN: u64 = 0;

impl Services {
    /// The node that the application draws.
    pub const fn stage(&self) -> NodeId {
        self.stage
    }

    /// Draws another node from now on. The old one stays in the scene.
    pub const fn set_stage(&mut self, node: NodeId) {
        self.stage = node;
    }

    /// What was last drawn into the screen. It gets the events.
    pub const fn drawn(&self) -> Option<NodeId> {
        self.drawn
    }

    /// The visible area in logical units.
    pub fn screen(&self) -> Rectangle {
        self.renderer.screen()
    }

    /// Pixels per logical unit of the screen.
    pub fn resolution(&self) -> f32 {
        self.renderer.resolution()
    }

    /// The time on the clock of the application, on which the ticker runs, too.
    pub fn now_ms(&self) -> f64 {
        self.clock.now_ms()
    }

    pub fn renderer(&mut self) -> &mut dyn AppRenderer {
        &mut *self.renderer
    }

    /// The renderer with everything that is special about it, such as its extensions. `None` in tests that use another
    /// one.
    pub fn wgpu(&mut self) -> Option<&mut WgpuRenderer> {
        let renderer: &mut dyn Any = &mut *self.renderer;
        renderer.downcast_mut()
    }

    /// Shows what was drawn into the screen. Returns whether there was anything.
    pub(super) fn present(&mut self) -> bool {
        let is_presented = self.renderer.present();
        if is_presented {
            self.device.end_redraw();
        }
        is_presented
    }

    /// Whether whoever runs the application should call for a frame.
    pub(super) fn wants_frame(&self) -> bool {
        self.ticker.is_started()
            || self.is_resize_queued
            || self.device.is_redraw_due()
            || (self.accessibility.last_screen.is_some() && self.accessibility.has_requests())
    }

    /// How to draw something into the screen like the stage: on top of the background, or of what is there if
    /// [`Services::clear_before_render`] is off.
    pub const fn screen_options(&self) -> RenderOptions {
        RenderOptions {
            target: RenderTarget::Screen,
            clear: if self.clear_before_render {
                Some(self.background.to_array())
            } else {
                None
            },
            transform: None,
        }
    }

    /// What went wrong with nodes, and what else happened, in everything that was drawn since the last frame. The next
    /// frame does not have it any more. For whoever draws without frames.
    pub fn take_report(&mut self) -> FrameReport {
        std::mem::take(&mut self.report)
    }

    /// Stops waiting for what [`Context::spawn`] has started. Returns whether it was still going on.
    pub fn cancel(&mut self, task: TaskId) -> bool {
        self.tasks.cancel(task)
    }

    /// Ends the application after the present callback, others do not run any more. The window is closed. A canvas stays
    /// as it is.
    pub const fn exit(&mut self) {
        self.has_ended = true;
    }
}

impl Context<'_> {
    /// Draws a node with everything below it at once, for example into a texture.
    ///
    /// The scene is updated for it, with the resolution of the target. The node becomes a render group, and callbacks
    /// from `set_on_render` run below it. They are told that no time has passed. What went wrong with nodes is
    /// reported together with the next frame of the application.
    ///
    /// Nothing happens if the node is hidden, not even the clearing. What is drawn into the screen appears once the
    /// callback has returned, and the stage covers it if it is drawn before that.
    pub fn render(&mut self, node: NodeId, options: &RenderOptions) -> Result<(), RenderError> {
        self.draw(node, options, 0.0)
    }

    /// Draws the stage into the screen without waiting for the next frame.
    pub fn render_stage(&mut self) -> Result<(), RenderError> {
        self.draw_stage(0.0)
    }

    pub(super) fn draw_stage(&mut self, delta_ms: f32) -> Result<(), RenderError> {
        if let Some(options) = self.app.culler {
            // Like CullerPlugin in PixiJS v8.24.0 src/culling/CullerPlugin.ts.
            // A deleted stage is reported by Scene::update, just as without the culler.
            let _ = self
                .scene
                .cull(self.app.stage, self.app.screen(), !options.update_transform);
        }
        self.draw(self.app.stage, &self.app.screen_options(), delta_ms)
    }

    fn draw(
        &mut self,
        node: NodeId,
        options: &RenderOptions,
        delta_ms: f32,
    ) -> Result<(), RenderError> {
        if options.target == RenderTarget::Screen {
            self.app.drawn = Some(node);
        }
        let resolution = match options.target {
            RenderTarget::Attachments {
                id,
                mip_level,
                layer,
                ..
            } => {
                self.scene
                    .textures
                    .render_attachments(id, mip_level, layer)?
                    .1
                    .resolution
            }
            RenderTarget::Texture {
                id,
                mip_level,
                layer,
                ..
            } => {
                self.scene
                    .textures
                    .render_color(id, mip_level, layer)?
                    .descriptor()
                    .resolution
            }
            _ => self.app.renderer.resolution(),
        };
        let result = self
            .with_frame(node, resolution, delta_ms, |renderer, frame| {
                renderer.render(frame, options)
            })
            .unwrap_or(Ok(()));
        if options.target == RenderTarget::Screen && result.is_ok() {
            if self.app.accessibility.options().is_some() {
                self.sync_accessibility(node, options.transform);
            }
            #[cfg(target_arch = "wasm32")]
            self.app
                .dom
                .sync(self.scene, self.app.screen(), node, options.transform);
        }
        result
    }

    /// Draws a part of a node into a new texture. It is transparent if the node is hidden.
    ///
    /// Everything else is like [`Context::render`].
    pub fn generate_texture(
        &mut self,
        node: NodeId,
        options: &GenerateTextureOptions,
    ) -> Result<TextureId, RenderError> {
        let screen = self.app.renderer.resolution();
        let resolution = options.resolution.unwrap_or(screen);
        self.with_picture(node, resolution, |renderer, frame, is_hidden| {
            if is_hidden {
                let options = GenerateTextureOptions {
                    clear: [0.0; 4],
                    ..options.clone()
                };
                return renderer.generate_texture(frame, &options);
            }
            renderer.generate_texture(frame, options)
        })
        .unwrap_or(Err(RenderError::Hidden))
    }

    /// Draws a node into an image as it is now, with so many pixels per logical unit. The future only waits for the
    /// pixels, so [`Context::spawn`] can take it. The image of a hidden node is transparent.
    ///
    /// Everything else is like [`Context::render`].
    pub fn capture(
        &mut self,
        node: NodeId,
        resolution: f32,
        options: &CaptureOptions,
    ) -> LocalFuture<'static, Result<CapturedImage, RenderError>> {
        self.with_picture(node, resolution, |renderer, frame, is_hidden| {
            let clear = if is_hidden { [0.0; 4] } else { options.clear };
            renderer.capture(frame, &CaptureOptions { clear, ..*options })
        })
        .unwrap_or_else(|| Box::pin(std::future::ready(Err(RenderError::Hidden))))
    }

    /// Like `with_frame` for results that need a picture, even if the node is hidden. PixiJS creates a texture then and
    /// does not touch it, not even to clear it. `None` if there is no such node.
    fn with_picture<T>(
        &mut self,
        node: NodeId,
        resolution: f32,
        draw: impl FnOnce(&mut dyn AppRenderer, &mut RenderFrame<'_>, bool) -> T,
    ) -> Option<T> {
        if !self.scene.contains(node) || self.scene.visible(node) {
            return self.with_frame(node, resolution, 0.0, |renderer, frame| {
                draw(renderer, frame, false)
            });
        }
        let nothing = self.scene.create(NodeKind::Container);
        let result = self.with_frame(nothing, resolution, 0.0, |renderer, frame| {
            draw(renderer, frame, true)
        });
        // It was just created.
        _ = self.scene.destroy(nothing);
        result
    }

    /// Updates the scene for a node. `None` if there is nothing to draw.
    fn with_frame<T>(
        &mut self,
        root: NodeId,
        resolution: f32,
        delta_ms: f32,
        draw: impl FnOnce(&mut dyn AppRenderer, &mut RenderFrame<'_>) -> T,
    ) -> Option<T> {
        let mut report = self.scene.update(&FrameInput {
            root,
            resolution,
            delta_ms,
        });
        report.include_earlier(std::mem::take(&mut self.app.report));
        self.app.report = report;
        #[cfg(feature = "text")]
        self.filter_texts();
        let mut frame = self.scene.render_frame()?;
        Some(draw(&mut *self.app.renderer, &mut frame))
    }

    /// Applies the filters in the styles of texts that were painted for this frame.
    #[cfg(feature = "text")]
    fn filter_texts(&mut self) {
        let atlas = self.scene.resources.get_mut::<GlyphAtlas>();
        let pictures = atlas.map(|mut atlas| atlas.take_unfiltered());
        let library = &mut self.scene.textures;
        for picture in pictures.into_iter().flatten() {
            let UnfilteredPicture {
                texture,
                target,
                filters,
                ..
            } = picture;
            let painted = Texture::from(texture);
            let filtered = match self.app.wgpu() {
                Some(renderer) => renderer.filter_texture(library, &painted, &filters),
                None => Ok(None),
            };
            let result = filtered.and_then(|filtered| {
                let shown = filtered.map_or(painted, Texture::from);
                let result = copy_texture(&mut *self.app.renderer, library, &shown, target);
                if let Some(filtered) = filtered {
                    library.destroy(filtered);
                }
                result
            });
            // It is only needed again with a new device.
            _ = library.unload(texture);
            // With a new device, all of them are drawn again.
            if let Err(error) = result
                && self.app.renderer.lost().is_none()
            {
                log::error!("the filters of a text could not be applied: {error}");
            }
        }
    }

    /// Lets the application wait for something, and calls `finish` with the result and a new context. In the meantime,
    /// everything else goes on.
    ///
    /// The future can be a capture, assets, or an `async` block that does one thing after the other. It has a clone of
    /// [`Services::assets`] for that, but no access to the scene.
    ///
    /// ```
    /// # use rpixi::app::Context;
    /// # use rpixi_core::interface::Texture;
    /// # use rpixi_core::scene::Sprite;
    /// fn add_bunny(cx: &mut Context<'_>) {
    ///     let bunny = cx.app.assets.load::<Texture>("bunny.png");
    ///     cx.spawn(bunny, |cx, texture| match texture {
    ///         Ok(texture) => {
    ///             let sprite = cx.scene.create(Sprite::new(texture));
    ///             _ = cx.scene.add_child(cx.app.stage(), sprite);
    ///         }
    ///         Err(error) => log::error!("{error}"),
    ///     });
    /// }
    /// ```
    pub fn spawn<T: 'static>(
        &mut self,
        future: impl Future<Output = T> + 'static,
        finish: impl FnOnce(&mut Context<'_>, T) + 'static,
    ) -> TaskId {
        self.app.tasks.spawn(Box::pin(async move {
            let result = future.await;
            let finish: Finish = Box::new(move |cx| finish(cx, result));
            finish
        }))
    }

    pub(super) fn update_pool(&mut self) {
        let (width, height) = self.app.renderer.size();
        let resolution = self.app.renderer.resolution();
        let textures = &mut self.scene.textures;
        self.app
            .pool
            .set_screen_size(textures, SCREEN, width, height, resolution);
    }

    /// Lends the fonts that were loaded. They are a resource of the scene, where text finds them.
    #[cfg(feature = "text")]
    pub fn with_fonts<R>(&mut self, use_fonts: impl FnOnce(&mut FontLibrary) -> R) -> R {
        let resources = &mut self.scene.resources;
        if resources.get_mut::<FontLibrary>().is_err() {
            // Somebody has taken them away.
            resources.insert(FontLibrary::new());
        }
        match resources.get_mut::<FontLibrary>() {
            Ok(mut fonts) => use_fonts(&mut fonts),
            Err(_) => use_fonts(&mut FontLibrary::new()),
        }
    }

    /// Makes a bitmap font from a vector font that was loaded, like `BitmapFont.install`. It replaces one with the same
    /// name.
    #[cfg(all(feature = "text", feature = "bitmap-text"))]
    pub fn install_bitmap_font(
        &mut self,
        options: &BitmapFontInstallOptions<'_>,
    ) -> Result<BitmapFontId, TextError> {
        let Scene {
            resources,
            textures,
            ..
        } = &mut *self.scene;
        if resources.get_mut::<BitmapFontLibrary>().is_err() {
            resources.insert(BitmapFontLibrary::new());
        }
        let fonts = resources.get_mut::<FontLibrary>();
        let library = resources.get_mut::<BitmapFontLibrary>();
        match (library, fonts) {
            (Ok(mut library), Ok(mut fonts)) => library.install(options, &mut fonts, textures),
            _ => Err(TextError::NoFonts),
        }
    }

    /// Removes the bitmap font under a name and destroys the textures that were made for it.
    #[cfg(feature = "bitmap-text")]
    pub fn uninstall_bitmap_font(&mut self, name: &str) -> bool {
        let library = self.scene.resources.get_mut::<BitmapFontLibrary>();
        library.is_ok_and(|mut library| library.uninstall(name, &mut self.scene.textures))
    }

    pub(super) fn update_assets(&mut self) {
        #[cfg(feature = "bitmap-text")]
        let mut bitmap_fonts = self.scene.resources.get_mut::<BitmapFontLibrary>();
        #[cfg(feature = "text")]
        let mut fonts = self.scene.resources.get_mut::<FontLibrary>();
        let stores = AssetStores::new(&mut self.scene.textures);
        #[cfg(feature = "text")]
        let stores = match &mut fonts {
            Ok(fonts) => stores.with_fonts(fonts),
            Err(_) => stores,
        };
        #[cfg(feature = "bitmap-text")]
        let stores = match &mut bitmap_fonts {
            Ok(fonts) => stores.with_bitmap_fonts(fonts),
            Err(_) => stores,
        };
        self.app.assets.update(stores);
    }
}

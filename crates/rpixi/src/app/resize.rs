//! Ported from PixiJS v8.24.0 src/app/ResizePlugin.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::listeners::Listeners;
use super::{Context, ResizeTo, Services};

/// Identifies a listener for new sizes. Never used twice in an application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResizeListenerId(u64);

pub(super) type ResizeListeners = Listeners<dyn FnMut(&mut Context<'_>)>;

impl Services {
    /// Calls `callback` whenever [`Context::resize`] is called, by the application, its window or the page. This is the
    /// event `resize` of the renderer in PixiJS.
    pub fn on_resize(
        &mut self,
        callback: impl FnMut(&mut Context<'_>) + 'static,
    ) -> ResizeListenerId {
        ResizeListenerId(self.resize_listeners.add(Box::new(callback)))
    }

    /// Returns whether there was such a listener.
    pub fn off_resize(&mut self, id: ResizeListenerId) -> bool {
        self.resize_listeners.remove(id.0)
    }

    /// What the size of the screen follows. In a window of the desktop, this is always the window.
    pub const fn resize_to(&self) -> Option<&ResizeTo> {
        self.resize_to.as_ref()
    }

    /// Calls [`Context::fit`] before the next frame, however often this is called until then.
    pub const fn queue_resize(&mut self) {
        self.is_resize_queued = true;
    }

    /// Forgets [`Services::queue_resize`].
    pub const fn cancel_resize(&mut self) {
        self.is_resize_queued = false;
    }

    /// Whether the screen has so many pixels, and so many per logical unit.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn has_size(&self, pixels: (u32, u32), resolution: f32) -> bool {
        self.renderer.size() == pixels && self.resolution() == resolution
    }

    /// Width, height and resolution that the screen should have. `None` if it can stay as it is.
    fn wanted_size(&self) -> Option<(f32, f32, f32)> {
        let resize_to = self.resize_to.as_ref()?;
        #[cfg(target_arch = "wasm32")]
        let size = {
            let (width, height) = resize_to.measure()?;
            (width, height, self.resolution())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let size = {
            let ResizeTo::Window = resize_to;
            super::desktop::measure(self.window()?)?
        };
        Some(size)
    }
}

impl Context<'_> {
    /// Lets the screen have the size of something else from now on, or leaves it as it is.
    #[cfg(target_arch = "wasm32")]
    pub fn set_resize_to(&mut self, resize_to: Option<ResizeTo>) {
        self.app.page.watch_window(resize_to.is_some());
        self.app.resize_to = resize_to;
        self.fit();
    }

    /// Gives the screen the size that [`Services::resize_to`] has now. This is `resize` of the application in PixiJS. It
    /// draws the stage at once if the ticker does not do so anyway.
    pub fn fit(&mut self) {
        self.app.cancel_resize();
        let Some((width, height, resolution)) = self.app.wanted_size() else {
            return;
        };
        self.resize(width, height, resolution);
        if !self.app.ticker.is_started()
            && let Err(error) = self.render_stage()
        {
            log::warn!("{error}");
        }
    }

    /// Changes the size of the screen, given in logical units, and its resolution. The stage has to be drawn again
    /// after that, which the next frame does if the ticker runs. If not, a canvas is empty until then.
    pub fn resize(&mut self, width: f32, height: f32, resolution: f32) {
        self.app.renderer.resize(width, height, resolution);
        #[cfg(target_arch = "wasm32")]
        {
            let screen = self.app.screen();
            self.app.page.set_size(screen.width, screen.height);
            // Without a size in CSS, a canvas is as large as its pixels, and input needs to know that. If the ticker
            // runs, the renderer sets them with the next frame, so that the canvas is never empty.
            if !self.app.ticker.is_started() {
                let size = self.app.renderer.size();
                self.app.page.set_pixels(size);
            }
        }
        self.update_pool();
        self.call_listeners(|app| &mut app.resize_listeners, |callback, cx| callback(cx));
    }
}

//! Ported from PixiJS v8.24.0 src/app/ResizePlugin.ts and src/rendering/renderers/shared/view/ViewSystem.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

use js_sys::Function;
use web_sys::{HtmlCanvasElement, HtmlElement};

use super::input::{Listeners, Target};
use crate::app::{Context, ResizeTo, Services};
use crate::events::CursorStyle;

/// What an application has to do with the page that it is on.
#[derive(Default)]
pub(in crate::app) struct Page {
    /// Nothing for a canvas that is not an element.
    canvas: Option<HtmlCanvasElement>,
    auto_density: bool,
    resize_to: Option<ResizeTo>,
    resize_listener: Option<ResizeListener>,
    pub(super) is_resize_queued: bool,
    pub(super) input: Option<Listeners>,
    /// Gets the events of the page.
    sink: Option<Function>,
}

struct ResizeListener(Function);

impl ResizeListener {
    fn new(sink: &Function) -> Option<Self> {
        let window = web_sys::window()?;
        window
            .add_event_listener_with_callback("resize", sink)
            .ok()?;
        Some(Self(sink.clone()))
    }
}

impl Drop for ResizeListener {
    fn drop(&mut self) {
        if let Some(window) = web_sys::window() {
            _ = window.remove_event_listener_with_callback("resize", &self.0);
        }
    }
}

impl ResizeTo {
    /// Width and height on the page.
    pub(super) fn measure(&self) -> Option<(f32, f32)> {
        let (width, height) = match self {
            Self::Window => {
                let window = web_sys::window()?;
                let width = window.inner_width().ok()?.as_f64()?;
                (width, window.inner_height().ok()?.as_f64()?)
            }
            Self::Element(element) => (
                element.client_width().into(),
                element.client_height().into(),
            ),
        };
        Some((width as f32, height as f32))
    }
}

impl Page {
    pub(super) fn new(
        canvas: Option<HtmlCanvasElement>,
        auto_density: bool,
        resize_to: Option<ResizeTo>,
        sink: Function,
    ) -> Self {
        let target = match &canvas {
            Some(canvas) => Target::Element(canvas.clone().into()),
            None => Target::Offscreen,
        };
        let listener = resize_to.as_ref().and_then(|_| ResizeListener::new(&sink));
        Self {
            canvas,
            auto_density,
            resize_to,
            resize_listener: listener,
            is_resize_queued: false,
            input: Some(Listeners::new(target, sink.clone())),
            sink: Some(sink),
        }
    }

    /// Gives the canvas its size on the page.
    pub(in crate::app) fn set_size(&self, width: f32, height: f32) {
        if let Some(canvas) = self.canvas.as_ref().filter(|_| self.auto_density) {
            let style = canvas.style();
            _ = style.set_property("width", &format!("{width}px"));
            _ = style.set_property("height", &format!("{height}px"));
        }
    }

    /// Removes all listeners, and the canvas if wanted.
    pub(super) fn close(self, removes_canvas: bool) {
        if let Some(canvas) = self.canvas.as_ref().filter(|_| removes_canvas) {
            canvas.remove();
        }
    }

    pub(super) fn show_cursor(&self, style: &CursorStyle) {
        let Some(Target::Element(element)) = self.input.as_ref().map(|input| &input.target) else {
            return;
        };
        let set = |name: &str, value: &str| _ = element.style().set_property(name, value);
        match style {
            CursorStyle::Css(value) => set("cursor", value),
            CursorStyle::Properties(properties) => {
                for (name, value) in properties {
                    set(name, value);
                }
            }
            CursorStyle::Call(_) => {}
        }
    }
}

impl Services {
    /// The canvas on the page. `None` for an `OffscreenCanvas`, and for an application that was not opened with
    /// [`WebApp`](crate::app::WebApp).
    pub const fn canvas(&self) -> Option<&HtmlCanvasElement> {
        self.page.canvas.as_ref()
    }

    /// Takes the input from another element than the canvas, for example from one that covers it, or from the canvas on
    /// the page if the application draws into its `OffscreenCanvas`. Without an element, there is no input. The
    /// element also shows the cursor.
    pub fn set_target_element(&mut self, element: Option<HtmlElement>) {
        // First, so that it does not clean up after the new one.
        self.page.input = None;
        if let (Some(element), Some(sink)) = (element, &self.page.sink) {
            let input = Listeners::new(Target::Element(element), sink.clone());
            self.page.input = Some(input);
        }
    }

    pub const fn resize_to(&self) -> Option<&ResizeTo> {
        self.page.resize_to.as_ref()
    }

    /// Calls [`Context::fit`] before the next frame, however often this is called until then.
    pub const fn queue_resize(&mut self) {
        self.page.is_resize_queued = true;
    }

    /// Forgets [`Services::queue_resize`].
    pub const fn cancel_resize(&mut self) {
        self.page.is_resize_queued = false;
    }
}

impl Context<'_> {
    /// Lets the screen have the size of something else from now on, or leaves it as it is.
    pub fn set_resize_to(&mut self, resize_to: Option<ResizeTo>) {
        let page = &mut self.app.page;
        page.resize_listener = None;
        page.resize_to = resize_to;
        if page.resize_to.is_some() {
            page.resize_listener = page.sink.as_ref().and_then(ResizeListener::new);
            self.fit();
        }
    }

    /// Gives the screen the size that [`Services::resize_to`] has now. This is `resize` of the application in PixiJS. It
    /// draws the stage at once if the ticker does not do so anyway.
    pub fn fit(&mut self) {
        let Some(resize_to) = &self.app.page.resize_to else {
            return;
        };
        let size = resize_to.measure();
        self.app.cancel_resize();
        let Some((width, height)) = size else {
            return;
        };
        self.resize(width, height, self.app.resolution());
        if !self.app.ticker.is_started()
            && let Err(error) = self.render_stage()
        {
            log::warn!("{error}");
        }
    }
}

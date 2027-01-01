//! Ported from PixiJS v8.24.0 src/app/ResizePlugin.ts and src/rendering/renderers/shared/view/ViewSystem.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

use js_sys::Function;
use web_sys::{HtmlCanvasElement, HtmlElement};

use super::input::{Listeners, Target};
use crate::app::{ResizeTo, Services};
use crate::events::CursorStyle;

/// What an application has to do with the page that it is on.
#[derive(Default)]
pub(in crate::app) struct Page {
    /// Nothing for a canvas that is not an element.
    canvas: Option<HtmlCanvasElement>,
    auto_density: bool,
    resize_listener: Option<ResizeListener>,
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
    pub(in crate::app) fn measure(&self) -> Option<(f32, f32)> {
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
        sink: Function,
    ) -> Self {
        let target = match &canvas {
            Some(canvas) => Target::Element(canvas.clone().into()),
            None => Target::Offscreen,
        };
        Self {
            canvas,
            auto_density,
            resize_listener: None,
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

    /// Changes the canvas itself, which is empty after that.
    pub(in crate::app) fn set_pixels(&self, (width, height): (u32, u32)) {
        if let Some(canvas) = &self.canvas
            && (canvas.width(), canvas.height()) != (width, height)
        {
            canvas.set_width(width);
            canvas.set_height(height);
        }
    }

    /// Whether to tell when the window gets another size.
    pub(in crate::app) fn watch_window(&mut self, is_wanted: bool) {
        self.resize_listener = None;
        if let Some(sink) = self.sink.as_ref().filter(|_| is_wanted) {
            self.resize_listener = ResizeListener::new(sink);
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
}

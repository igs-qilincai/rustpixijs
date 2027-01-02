// Based on PixiJS v8.24.0 src/dom (MIT, see THIRD_PARTY_NOTICES.md).
mod overlay;

pub(super) use overlay::Overlay;

use indexmap::IndexMap;
use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    ChangeNotifier, EmitContext, NodeId, PrepareContext, RemoveContext, SharedResource, Structure,
    UpdateContext, ValidateContext, View,
};
use rpixi_core::math::Point;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlCanvasElement, HtmlElement};

use super::Services;

/// An HTML element that follows a scene node on the page.
///
/// Pass the view to [`Scene::create_view`](rpixi_core::scene::Scene::create_view).
/// It appears above the canvas when the application draws the screen. Browser
/// input still reaches the element. Canvas filters, masks and captures do not
/// include it. Destroying the node also removes its element from the page.
pub struct DomContainer {
    element: HtmlElement,
    anchor: Point,
}

fn div() -> Result<HtmlElement, JsValue> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("a DOM container needs a document"))?;
    Ok(document.create_element("div")?.dyn_into()?)
}

impl DomContainer {
    /// An empty div with its origin in the top left.
    pub fn new() -> Result<Self, JsValue> {
        Ok(Self::from_element(div()?))
    }

    /// Takes over placement of the element on the first draw.
    pub fn from_element(element: HtmlElement) -> Self {
        Self {
            element,
            anchor: Point::ZERO,
        }
    }

    pub fn with_anchor(mut self, anchor: impl Into<Point>) -> Self {
        self.set_anchor(anchor);
        self
    }

    /// The origin as fractions of the element's width and height.
    pub const fn anchor(&self) -> Point {
        self.anchor
    }

    /// Use `Point::splat(0.5)` to center the element on the node.
    pub fn set_anchor(&mut self, anchor: impl Into<Point>) {
        self.anchor = anchor.into();
    }

    pub const fn element(&self) -> &HtmlElement {
        &self.element
    }

    /// Removes the old element immediately. The next draw places the new one.
    pub fn set_element(&mut self, element: HtmlElement) {
        if self.element != element {
            self.element.remove();
            self.element = element;
        }
    }
}

impl Drop for DomContainer {
    fn drop(&mut self) {
        self.element.remove();
    }
}

// Register views as they enter the scene. A screen draw only visits these
// nodes, including on frames when their own instructions did not change.
#[derive(Default)]
struct Views(IndexMap<NodeId, ChangeNotifier>);

impl SharedResource for Views {}

impl View for DomContainer {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        if let Ok(mut views) = ctx.resources().get_mut::<Views>() {
            views.0.entry(ctx.node()).or_insert_with(|| ctx.notifier());
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds::new(
            0.,
            0.,
            self.element.offset_width() as f32,
            self.element.offset_height() as f32,
        )
    }

    fn validate(&mut self, _: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, _: &mut EmitContext<'_>) {}

    fn update(&self, _: &mut UpdateContext<'_>) {}

    fn removed(&mut self, ctx: &mut RemoveContext<'_>) {
        if let Ok(mut views) = ctx.resources.get_mut::<Views>() {
            views.0.shift_remove(&ctx.node());
        }
        self.element.remove();
    }

    fn default_label(&self) -> Option<&'static str> {
        Some("DOMContainer")
    }
}

impl Services {
    /// The same div before and after rendering the first [`DomContainer`].
    /// The application attaches the div next to the canvas as needed.
    pub fn dom_container_root(&mut self) -> Result<HtmlElement, JsValue> {
        self.dom.root()
    }

    /// The HTML canvas that [`DomContainer`]s follow. Set this for a custom
    /// renderer or after transferring drawing to an offscreen canvas.
    /// [`App::open`](super::App::open) sets it for an ordinary canvas.
    /// Passing `None` removes the overlay.
    pub fn set_dom_canvas(&mut self, canvas: Option<HtmlCanvasElement>) {
        self.accessibility
            .set_canvas(canvas.clone(), self.tasks.work());
        self.dom.set_canvas(canvas);
    }
}

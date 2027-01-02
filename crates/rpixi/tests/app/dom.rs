// Covers the kept cases of PixiJS v8.24.0 src/dom/__tests__
// (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::{App, Context, DestroyOptions, DomContainer, WebApp};
use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{NodeId, NodeKind};
use rpixi_core::math::{Matrix, Point};
use rpixi_render::gpu::Screen;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;
use std::rc::Rc;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{HtmlCanvasElement, HtmlElement, OffscreenCanvas};

use crate::canvas::{new_canvas, next_frame, window};
use crate::drawing::{on_all_backends, options};
use crate::support::Stand;

fn div() -> HtmlElement {
    let document = window().document().unwrap();
    use wasm_bindgen::JsCast;
    document.create_element("div").unwrap().dyn_into().unwrap()
}

fn element(width: u32, height: u32) -> HtmlElement {
    let element = div();
    element
        .style()
        .set_css_text(&format!("width:{width}px;height:{height}px"));
    element
}

struct Page {
    parent: HtmlElement,
    canvas: HtmlCanvasElement,
}

impl Page {
    fn new() -> Self {
        let parent = div();
        parent
            .style()
            .set_css_text("position:absolute;top:19px;left:27px;width:100px;height:100px");
        let canvas = new_canvas();
        canvas
            .style()
            .set_css_text("position:absolute;top:5px;left:8px;width:200px;height:200px");
        parent.append_child(&canvas).unwrap();
        window()
            .document()
            .unwrap()
            .body()
            .unwrap()
            .append_child(&parent)
            .unwrap();
        Self { parent, canvas }
    }

    fn attach(&self, cx: &mut Context<'_>) {
        cx.resize(100., 100., 2.);
        cx.app.set_dom_canvas(Some(self.canvas.clone()));
    }

    // Expected logical bounds, relative to a 100 by 100 screen.
    fn check(&self, element: &HtmlElement, [x, y, w, h]: [f64; 4]) {
        let canvas = self.canvas.get_bounding_client_rect();
        let rect = element.get_bounding_client_rect();
        let (sx, sy) = (canvas.width() / 100., canvas.height() / 100.);
        let actual = [rect.x(), rect.y(), rect.width(), rect.height()];
        let expected = [canvas.x() + x * sx, canvas.y() + y * sy, w * sx, h * sy];
        for (got, want) in actual.into_iter().zip(expected) {
            assert!(
                (want - got).abs() <= 1.,
                "expected {expected:?}, got {actual:?}"
            );
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.parent.remove();
    }
}

fn mount(cx: &mut Context<'_>, element: &HtmlElement) -> NodeId {
    let view = DomContainer::from_element(element.clone()).with_anchor(Point::splat(0.5));
    let node = cx.scene.create_view(view);
    cx.scene.add_child(cx.app.stage(), node).unwrap();
    cx.scene.set_position(node, (50., 50.)).unwrap();
    node
}

#[wasm_bindgen_test]
fn constructors_anchor_and_element() {
    let mut view = DomContainer::new().unwrap();
    assert_eq!(view.element().tag_name(), "DIV");
    assert_eq!(view.anchor(), Point::ZERO);
    view.set_anchor(Point::splat(0.5));
    assert_eq!(view.anchor(), Point::new(0.5, 0.5));
    view.set_anchor(Point::new(0.3, 0.7));
    assert_eq!(view.anchor(), Point::new(0.3, 0.7));
    let first = div();
    let mut custom = DomContainer::from_element(first.clone()).with_anchor([0.4, 0.8]);
    assert_eq!(custom.element(), &first);
    assert_eq!(custom.anchor(), Point::new(0.4, 0.8));
    let second = div();
    custom.set_element(second.clone());
    assert_eq!(custom.element(), &second);
    let parent = div();
    parent.append_child(&second).unwrap();
    drop(custom);
    assert!(second.parent_node().is_none());
}

#[wasm_bindgen_test]
fn bounds_follow_the_replacement_and_visibility_controls_attachment() {
    let page = Page::new();
    let mut stand = Stand::new();
    let first = element(100, 200);
    let second = element(20, 10);
    let mut cx = stand.app.context();
    page.attach(&mut cx);
    let count = cx.app.ticker.count();
    cx.render_stage().unwrap();
    assert_eq!(cx.app.ticker.count(), count);
    assert!(page.canvas.next_sibling().is_none());
    let root = cx.app.dom_container_root().unwrap();
    assert_eq!(root.tag_name(), "DIV");
    assert_eq!(root, cx.app.dom_container_root().unwrap());
    let node = mount(&mut cx, &first);
    cx.render_stage().unwrap();
    assert_eq!(cx.app.dom_container_root().unwrap(), root);
    assert_eq!(first.parent_element().unwrap(), root.clone().into());
    assert_eq!(
        cx.scene.local_bounds(node).unwrap(),
        Bounds::new(0., 0., 100., 200.)
    );
    let view = cx.scene.view_mut::<DomContainer>(node).unwrap();
    view.set_element(second.clone());
    assert!(first.parent_element().is_none());
    cx.render_stage().unwrap();
    assert_eq!(
        cx.scene.local_bounds(node).unwrap(),
        Bounds::new(0., 0., 20., 10.)
    );
    page.check(&second, [40., 45., 20., 10.]);
    cx.scene.set_visible(node, false).unwrap();
    cx.render_stage().unwrap();
    assert!(second.parent_node().is_none());
    assert!(root.parent_node().is_none());
    cx.scene.set_visible(node, true).unwrap();
    cx.render_stage().unwrap();
    assert_eq!(second.parent_element().unwrap(), root.clone().into());
    cx.scene.detach(node).unwrap();
    cx.render_stage().unwrap();
    assert!(second.parent_node().is_none());
    cx.scene.add_child(cx.app.stage(), node).unwrap();
    cx.render_stage().unwrap();
    assert!(second.is_connected());
    cx.scene.destroy(node).unwrap();
    assert!(second.parent_node().is_none());
    cx.render_stage().unwrap();
    assert_eq!(cx.app.ticker.count(), count);
    assert!(root.parent_node().is_none());
}

#[wasm_bindgen_test]
fn nested_rotation_alpha_and_screen_transform() {
    let page = Page::new();
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    page.attach(&mut cx);
    let child = element(100, 100);
    let node = mount(&mut cx, &child);
    let parent = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(cx.app.stage(), parent).unwrap();
    cx.scene.add_child(parent, node).unwrap();
    cx.scene.set_position(parent, (50., 50.)).unwrap();
    cx.scene.set_alpha(parent, 0.5).unwrap();
    cx.render_stage().unwrap();
    let style = child.style();
    assert_eq!(
        style.get_property_value("transform").unwrap(),
        "matrix(1, 0, 0, 1, 50, 50)"
    );
    assert_eq!(
        style.get_property_value("transform-origin").unwrap(),
        "50px 50px"
    );
    assert_eq!(style.get_property_value("opacity").unwrap(), "0.5");
    cx.scene.set_alpha(node, 0.5).unwrap();
    cx.scene.set_scale(node, (0.4, 0.2)).unwrap();
    cx.scene
        .set_rotation(node, std::f32::consts::FRAC_PI_2)
        .unwrap();
    cx.render_stage().unwrap();
    page.check(&child, [90., 80., 20., 40.]);
    assert_eq!(style.get_property_value("opacity").unwrap(), "0.25");
    let mut options = cx.app.screen_options();
    options.transform = Some(Matrix::new(1., 0., 0., 1., -20., -40.));
    cx.render(parent, &options).unwrap();
    page.check(&child, [20., -10., 20., 40.]);
    cx.app.set_dom_canvas(None);
    assert!(child.parent_node().is_none());
}

#[wasm_bindgen_test]
async fn percentage_css_and_element_resizes_without_another_tick_and_stop_on_destroy() {
    let page = Page::new();
    let mut stand = Stand::new();
    let child = element(20, 10);
    let (node, root) = stand.app.with(|cx| {
        page.attach(cx);
        (mount(cx, &child), cx.app.dom_container_root().unwrap())
    });
    page.canvas.style().set_property("width", "200%").unwrap();
    page.canvas.style().set_property("height", "200%").unwrap();
    stand.step(17.);
    page.check(&child, [40., 45., 20., 10.]);
    page.parent.style().set_property("width", "150px").unwrap();
    page.parent.style().set_property("height", "80px").unwrap();
    child.style().set_property("width", "40px").unwrap();
    next_frame().await;
    next_frame().await;
    page.check(&child, [30., 45., 40., 10.]);
    let bounds = stand.app.context().scene.local_bounds(node).unwrap();
    assert_eq!(bounds, Bounds::new(0., 0., 40., 10.));
    let count = stand.app.context().app.ticker.count();
    assert_eq!(count, Stand::new().app.context().app.ticker.count());
    let scene = stand.app.destroy(&DestroyOptions::default());
    assert!(scene.view::<DomContainer>(node).is_some());
    assert!(root.parent_node().is_none());
    assert!(child.parent_node().is_none());
    let transform = root.style().get_property_value("transform").unwrap();
    let origin = child
        .style()
        .get_property_value("transform-origin")
        .unwrap();
    page.parent.style().set_property("width", "50px").unwrap();
    page.parent.append_child(&child).unwrap();
    child.style().set_property("width", "80px").unwrap();
    next_frame().await;
    next_frame().await;
    assert_eq!(
        root.style().get_property_value("transform").unwrap(),
        transform
    );
    assert_eq!(
        child
            .style()
            .get_property_value("transform-origin")
            .unwrap(),
        origin
    );
}

#[wasm_bindgen_test]
fn web_app_with_existing_renderer_uses_its_canvas() {
    let page = Page::new();
    let child = element(20, 10);
    let app = WebApp::with_app(Stand::new().app, page.canvas.clone(), |cx| {
        cx.app.ticker.stop();
        cx.resize(100., 100., 1.);
        mount(cx, &child);
        cx.render_stage().unwrap();
    });
    page.check(&child, [40., 45., 20., 10.]);
    app.destroy();
    assert!(child.parent_node().is_none());
}

async fn manual_app_follows_the_canvas_and_the_node(backends: Backends) {
    let page = Page::new();
    let mut options = options(backends);
    let clock = ManualClock::default();
    options.renderer.clock = Rc::new(clock.clone());
    options.renderer.width = 100.;
    options.renderer.height = 100.;
    options.renderer.resolution = 2.;
    options.renderer.screen = Some(Screen::Canvas(page.canvas.clone()));
    let mut app = App::open(options).await.unwrap();
    let child = element(20, 10);
    let node = app.with(|cx| mount(cx, &child));
    clock.advance(17.);
    assert!(app.frame().unwrap().is_presented);
    page.check(&child, [40., 45., 20., 10.]);
    page.canvas.style().set_property("left", "21px").unwrap();
    app.context().scene.set_position(node, (35., 20.)).unwrap();
    clock.advance(17.);
    assert!(app.frame().unwrap().is_presented);
    page.check(&child, [25., 15., 20., 10.]);
    drop(app);
    assert!(child.parent_node().is_none());
}

async fn offscreen_has_no_html_parent(backends: Backends) {
    let mut options = options(backends);
    let clock = ManualClock::default();
    options.renderer.clock = Rc::new(clock.clone());
    options.renderer.screen = Some(Screen::OffscreenCanvas(OffscreenCanvas::new(4, 2).unwrap()));
    let mut app = App::open(options).await.unwrap();
    let child = element(20, 10);
    app.with(|cx| mount(cx, &child));
    clock.advance(17.);
    assert!(app.frame().unwrap().is_presented);
    assert!(child.parent_node().is_none());
}

on_all_backends!(
    manual_app_follows_the_canvas_and_the_node,
    offscreen_has_no_html_parent
);

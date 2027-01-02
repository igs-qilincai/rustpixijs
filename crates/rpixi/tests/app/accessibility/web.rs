// Browser controls for the scene in the desktop AccessKit tests.
use std::rc::Rc;

use rpixi::app::{App, DestroyOptions, WebApp};
use rpixi::events::{EventType, SceneEvents};
use rpixi_core::interface::EventMode;
use rpixi_render::gpu::Screen;
use rpixi_render::registry::ManualClock;
use rpixi_render::wgpu::Backends;
use serde_json::json;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{HtmlCanvasElement, HtmlElement};

use super::{AccessRole, Accessibility, AccessibilityOptions, Stand, add, sample, target};
use crate::canvas::{new_canvas, next_frame, window};
use crate::drawing::{on_all_backends, options};
use crate::events::web::drive;
use crate::support::Log;

struct Page {
    parent: HtmlElement,
    canvas: HtmlCanvasElement,
}

impl Page {
    fn new() -> Self {
        let document = window().document().unwrap();
        let parent: HtmlElement = document.create_element("div").unwrap().unchecked_into();
        let canvas = new_canvas();
        canvas
            .style()
            .set_css_text("position:fixed;left:10px;top:16px;width:200px;height:200px");
        parent.append_child(&canvas).unwrap();
        document.body().unwrap().append_child(&parent).unwrap();
        Self { parent, canvas }
    }
    fn stand(&self, settings: AccessibilityOptions) -> Stand {
        let mut stand = Stand::new();
        let mut cx = stand.app.context();
        cx.resize(100., 100., 2.);
        cx.app.accessibility = Accessibility::new(settings);
        cx.app.set_dom_canvas(Some(self.canvas.clone()));
        stand
    }
    fn hook(&self) -> Option<HtmlElement> {
        self.parent
            .query_selector("[data-rpixi-touch-hook]")
            .unwrap()
            .map(JsCast::unchecked_into)
    }
    fn has_mirror(&self) -> bool {
        self.parent
            .query_selector("[data-rpixi-accessibility]")
            .unwrap()
            .is_some()
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.parent.remove();
    }
}

async fn tab(reverse: bool) {
    drive(&json!({"kind":"tab","shift":reverse})).await;
}

async fn move_mouse() {
    for x in [10., 80.] {
        drive(&json!({"kind":"mouseMove","x":x,"y":25.,"button":"none","buttons":0})).await;
    }
}

async fn manual_app_projects_the_tree_and_accepts_browser_focus(backends: Backends) {
    let page = Page::new();
    let mut opts = options(backends);
    opts.accessibility = Some(AccessibilityOptions::default());
    let clock = ManualClock::default();
    opts.renderer.clock = Rc::new(clock.clone());
    opts.renderer.width = 100.;
    opts.renderer.height = 100.;
    opts.renderer.resolution = 2.;
    opts.renderer.screen = Some(Screen::Canvas(page.canvas.clone()));
    let mut app = App::open(opts).await.unwrap();
    let [group, title, plain, button, link] = app.with(sample);
    clock.advance(16.);
    assert!(app.frame().unwrap().is_presented);
    assert!(!page.has_mirror());
    // The first key opens the mirror. Subsequent keys use the browser's
    // own focus order, including the two targets with the same index.
    for (reverse, id) in [
        (false, button),
        (false, link),
        (false, plain),
        (true, link),
        (true, button),
    ] {
        tab(reverse).await;
        clock.advance(16.);
        assert!(app.frame().unwrap().is_presented);
        let tree = &app.context().app.accessibility;
        assert_eq!(tree.focus_order(), [button, link, plain, title]);
        assert_eq!(tree.focused(), Some(id));
        let control = tree.element(id).unwrap();
        assert!(control.is_same_node(window().document().unwrap().active_element().as_deref()));
    }
    let cx = app.context();
    let tree = &cx.app.accessibility;
    let button = tree.element(button).unwrap();
    let heading = tree.element(title).unwrap();
    let parent = tree.element(group).unwrap();
    assert_eq!(button.tag_name(), "BUTTON");
    assert_eq!(button.tab_index(), 1);
    assert_eq!(button.title(), "Share");
    assert_eq!(
        button.get_attribute("aria-label").as_deref(),
        Some("Make public")
    );
    assert_eq!(button.inner_text(), "Publish");
    assert_eq!(
        button.style().get_property_value("color").unwrap(),
        "transparent"
    );
    assert_eq!(heading.tag_name(), "H2");
    assert_eq!(parent.get_attribute("role").as_deref(), Some("group"));
    assert_eq!(
        parent
            .get_attribute("aria-owns")
            .unwrap()
            .split_whitespace()
            .next(),
        Some(heading.id().as_str())
    );
    assert_eq!(
        tree.element(link).unwrap().get_attribute("role").as_deref(),
        Some("link")
    );
    let rect = button.get_bounding_client_rect();
    for (got, want) in [
        (rect.x(), 20.),
        (rect.y(), 30.),
        (rect.width(), 56.),
        (rect.height(), 40.),
    ] {
        assert!((got - want).abs() <= 1., "{got} vs {want}");
    }
    button.blur().unwrap();
    clock.advance(16.);
    app.frame().unwrap();
    assert_eq!(app.context().app.accessibility.focused(), None);
    app.destroy(&DestroyOptions::default());
    assert!(!page.has_mirror());
    assert!(button.parent_node().is_none());
}

on_all_backends!(manual_app_projects_the_tree_and_accepts_browser_focus);

#[wasm_bindgen_test]
async fn activation_repeats_and_stops_after_destroy() {
    let page = Page::new();
    let mut stand = page.stand(AccessibilityOptions::default());
    let [_, _, _, button, _] = sample(&mut stand.app.context());
    let cx = stand.app.context();
    cx.scene.set_event_mode(button, EventMode::Static).unwrap();
    let events = Log::default();
    for kind in [
        EventType::MouseOver,
        EventType::MouseOut,
        EventType::Click,
        EventType::PointerTap,
        EventType::Tap,
    ] {
        let events = events.clone();
        cx.scene
            .on(button, kind, move |_, event| events.add(event.kind))
            .unwrap();
    }
    stand.step(16.);
    for _ in 0..2 {
        tab(false).await;
        stand.step(16.);
        let tree = &stand.app.context().app.accessibility;
        assert!(tree.is_active());
        let control = tree.element(button).unwrap();
        control.click();
        stand.step(16.);
        move_mouse().await;
        stand.step(16.);
        assert!(!page.has_mirror());
        assert!(!stand.app.context().app.accessibility.is_active());
        assert_eq!(
            events.take(),
            [
                EventType::MouseOver,
                EventType::Click,
                EventType::PointerTap,
                EventType::Tap,
                EventType::MouseOut
            ]
        );
    }
    stand.app.destroy(&DestroyOptions::default());
    // A surviving listener would still consume the first Tab.
    let document = window().document().unwrap();
    let first: HtmlElement = document.create_element("button").unwrap().unchecked_into();
    let second = document.create_element("button").unwrap();
    page.parent.append_child(&first).unwrap();
    page.parent.append_child(&second).unwrap();
    first.focus().unwrap();
    tab(false).await;
    assert_eq!(document.active_element(), Some(second));
    assert!(!page.has_mirror());
}

#[wasm_bindgen_test]
async fn enter_activates_a_button_and_a_link_once_each() {
    let page = Page::new();
    let mut stand = page.stand(AccessibilityOptions::default());
    let [_, _, _, button, link] = sample(&mut stand.app.context());
    let clicks = Log::default();
    let cx = stand.app.context();
    for node in [button, link] {
        cx.scene.set_event_mode(node, EventMode::Static).unwrap();
        let events = clicks.clone();
        cx.scene
            .on(node, EventType::Click, move |_, event| {
                events.add(event.target)
            })
            .unwrap();
    }
    stand.step(16.);
    for node in [button, link] {
        tab(false).await;
        stand.step(16.);
        assert_eq!(stand.app.context().app.accessibility.focused(), Some(node));
        drive(&json!({"kind":"enter"})).await;
        stand.step(16.);
        assert_eq!(clicks.take(), [Some(node)]);
    }
}

#[wasm_bindgen_test]
async fn browser_input_wakes_an_application_with_a_stopped_ticker() {
    let page = Page::new();
    let stand = page.stand(AccessibilityOptions::default());
    let app = WebApp::with_app(stand.app, page.canvas.clone(), |cx| {
        cx.app.ticker.stop();
        sample(cx);
        cx.render_stage().unwrap();
    });
    assert!(!page.has_mirror());
    tab(false).await;
    for _ in 0..10 {
        if page.has_mirror() {
            break;
        }
        next_frame().await;
    }
    assert!(page.has_mirror());
    assert_eq!(app.with(|cx| cx.app.ticker.is_started()), Some(false));
    app.destroy();
    assert!(!page.has_mirror());
}

#[wasm_bindgen_test]
async fn settings_disable_tab_activation_and_mouse_deactivation() {
    let page = Page::new();
    let mut stand = page.stand(AccessibilityOptions {
        activate_on_tab: false,
        deactivate_on_mouse_move: false,
        debug: true,
        ..Default::default()
    });
    let [_, _, _, button, _] = sample(&mut stand.app.context());
    stand.step(16.);
    tab(false).await;
    stand.step(16.);
    assert!(!page.has_mirror());
    stand.app.context().app.ticker.stop();
    stand.app.context().app.accessibility.set_active(true);
    stand.step(16.);
    move_mouse().await;
    stand.step(16.);
    let tree = &stand.app.context().app.accessibility;
    assert!(tree.is_active());
    let control = tree.element(button).unwrap();
    assert_eq!(
        control.text_content().as_deref(),
        Some("type: button\ntitle: Share\ntabIndex: 1")
    );
    assert_eq!(control.style().get_property_value("color").unwrap(), "");
    assert_eq!(control.get_attribute("type").as_deref(), Some("button"));
    assert_eq!(control.title(), "Share");
    assert_eq!(control.tab_index(), 1);
    assert_eq!(
        control.get_attribute("aria-label").as_deref(),
        Some("Make public")
    );
    stand.app.context().app.accessibility.set_active(false);
    stand.step(16.);
    assert!(!page.has_mirror());
}

#[wasm_bindgen_test]
fn recycled_controls_keep_the_new_text_role_and_metadata() {
    let page = Page::new();
    let mut stand = page.stand(AccessibilityOptions {
        enabled_by_default: true,
        ..Default::default()
    });
    let mut cx = stand.app.context();
    let root = cx.app.stage();
    let mut first = target(AccessRole::Button, "Previous", 2);
    first.title = Some("Old title".into());
    first.hint = Some("Old hint".into());
    let a = add(&mut cx, root, first);
    stand.step(16.);
    let mut cx = stand.app.context();
    let old = cx.app.accessibility.element(a).unwrap();
    assert_eq!(old.inner_text(), "Previous");
    cx.app.accessibility.remove(a);
    let b = add(&mut cx, root, target(AccessRole::Button, "After", 0));
    stand.step(16.);
    let mut cx = stand.app.context();
    let new = cx.app.accessibility.element(b).unwrap();
    assert_eq!(new.inner_text(), "After");
    assert_eq!(new.title(), "container 0");
    assert_eq!(new.get_attribute("aria-label"), None);
    assert_eq!(new.tab_index(), 0);
    cx.app.accessibility.remove(b);
    let h = add(&mut cx, root, target(AccessRole::Heading(1), "Top", 0));
    stand.step(16.);
    let cx = stand.app.context();
    assert_eq!(cx.app.accessibility.element(h).unwrap().tag_name(), "H1");
    assert!(old.parent_node().is_none());
    cx.app.set_dom_canvas(None);
    assert!(!page.has_mirror());
    let other = Page::new();
    cx.app.set_dom_canvas(Some(other.canvas.clone()));
    stand.step(16.);
    assert!(other.has_mirror());
    assert!(!page.has_mirror());
}

#[wasm_bindgen_test]
fn the_touch_hook_can_activate_and_is_removed_on_destroy() {
    let page = Page::new();
    let settings = AccessibilityOptions {
        touch_hook: true,
        ..Default::default()
    };
    let stand = page.stand(settings);
    let hook = page.hook().unwrap();
    stand.app.destroy(&DestroyOptions::default());
    assert!(hook.parent_node().is_none());
    let mut stand = page.stand(settings);
    sample(&mut stand.app.context());
    page.hook().unwrap().focus().unwrap();
    stand.step(16.);
    assert!(stand.app.context().app.accessibility.is_active());
    assert!(page.hook().is_none());
    assert!(page.has_mirror());
}

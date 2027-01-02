// Ported from PixiJS v8.24.0 examples/dom-container_html_text-area.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("dom-container_html_text-area", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

#[cfg(not(target_arch = "wasm32"))]
fn start(_cx: &mut Context<'_>, _demo: &DemoApp) -> DemoResult {
    Err("the HTML text area requires a browser".into())
}

#[cfg(target_arch = "wasm32")]
fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    use rpixi::app::DomContainer;
    use rpixi_core::math::Point;
    use wasm_bindgen::JsCast;

    let field = demo
        .document()?
        .create_element("textarea")
        .map_err(|e| format!("could not create the text area: {e:?}"))?
        .dyn_into::<web_sys::HtmlElement>()
        .map_err(|_| "expected an HTML element")?;
    field.set_text_content(Some("Type here..."));
    let view = DomContainer::from_element(field).with_anchor(Point::splat(0.5));
    let node = cx.scene.create_view(view);
    let screen = demo.screen();
    cx.scene
        .set_position(node, [screen.width / 2., screen.height / 2.])?;
    cx.scene.add_child(demo.stage(), node)?;
    // The browser applies edits to the element itself, including scripted input.
    demo.on_control("textarea", |_, _| Ok(()));
    let mut angle = 0.;
    demo.on_tick(cx, move |cx, _| {
        angle += 0.01;
        cx.scene.set_rotation(node, angle as f32)?;
        Ok(())
    });
    Ok(())
}

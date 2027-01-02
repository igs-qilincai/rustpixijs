// Ported from PixiJS v8.24.0 examples/graphics_svg_export.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

use rpixi::app::Context;
use rpixi_core::color::Color;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, StrokeStyle,
};
use rpixi_core::math::Point;
use rpixi_core::shapes::Rectangle;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};
use crate::player::random::Random;

pub const DEMO: Demo = Demo::new("graphics_svg_export", start)
    .with_split_view()
    .with_setup(Setup {
        background: "white",
        ..Setup::DEFAULT
    });

const ADD: &str = "button:nth-of-type(1)";
const CLEAR: &str = "button:nth-of-type(2)";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let drawing = Graphics::new();
    let g = drawing.context().clone();
    let node = cx.scene.create(drawing);
    cx.scene.add_child(demo.stage(), node)?;
    let preview = Preview::new(demo, &g)?;
    let screen = demo.screen();
    add(&g, screen, &demo.shared.random)?;
    preview.show(&g)?;
    for target in [ADD, CLEAR] {
        // Controls belong to the shared state, so don't retain it through the listener.
        let shared = Rc::downgrade(&demo.shared);
        let g = g.clone();
        let preview = preview.clone();
        demo.on_control(target, move |_, _| {
            if target == ADD {
                let app = shared.upgrade().ok_or("missing demo")?;
                add(&g, screen, &app.random)?;
            } else {
                g.clear();
            }
            preview.show(&g)
        });
    }
    Ok(())
}

fn add(g: &GraphicsContext, screen: Rectangle, random: &Random) -> DemoResult {
    let pick = |min: f64, max: f64| min + random.next() * (max - min);
    let color = || pick(0., f64::from(0xffffff)) as u32;
    for _ in 0..pick(4., 10.) as usize {
        let shape = pick(0., 7.) as u32;
        let (x, y) = (
            pick(50., f64::from(screen.width) - 50.),
            pick(50., f64::from(screen.height) - 50.),
        );
        let alpha = pick(0.4, 1.) as f32;
        let fill = random.next() > 0.25;
        let stroke = random.next() > 0.5;
        let (left, top) = (x as f32, y as f32);
        match shape {
            0 => {
                g.rect(left, top, pick(40., 200.) as f32, pick(40., 150.) as f32);
            }
            1 => {
                g.round_rect(
                    left,
                    top,
                    pick(40., 200.) as f32,
                    pick(40., 150.) as f32,
                    pick(5., 25.) as f32,
                );
            }
            2 => {
                g.circle(left, top, pick(20., 80.) as f32);
            }
            3 => {
                g.ellipse(left, top, pick(30., 100.) as f32, pick(20., 60.) as f32);
            }
            4 => {
                let n = pick(3., 7.) as usize;
                let radius = pick(30., 80.);
                let mut corners = Vec::with_capacity(2 * n);
                for i in 0..n {
                    let angle = i as f64 / n as f64 * TAU - FRAC_PI_2;
                    corners.extend([
                        (x + radius * angle.cos()) as f32,
                        (y + radius * angle.sin()) as f32,
                    ]);
                }
                g.poly(corners, true);
            }
            5 => {
                g.move_to(left, top).bezier_curve_to(
                    (x + pick(-80., 80.)) as f32,
                    (y + pick(-80., 80.)) as f32,
                    (x + pick(40., 160.)) as f32,
                    (y + pick(-80., 80.)) as f32,
                    (x + pick(60., 180.)) as f32,
                    (y + pick(20., 100.)) as f32,
                    None,
                );
            }
            _ => {
                if random.next() > 0.5 {
                    let (w, h) = (pick(80., 200.), pick(80., 150.));
                    g.rect(left, top, w as f32, h as f32)
                        .fill(FillStyle::new(color(), alpha));
                    let radius = w.min(h) * pick(0.15, 0.35);
                    g.circle((x + w * 0.5) as f32, (y + h * 0.5) as f32, radius as f32);
                } else {
                    let radius = pick(40., 80.);
                    g.circle(left, top, radius as f32)
                        .fill(FillStyle::new(color(), alpha));
                    let side = radius * pick(0.4, 0.7);
                    g.rect(
                        (x - side * 0.5) as f32,
                        (y - side * 0.5) as f32,
                        side as f32,
                        side as f32,
                    );
                }
                g.cut();
                continue;
            }
        }
        if fill && random.next() > 0.7 {
            let kind = GradientKind::Linear {
                start: Point::ZERO,
                end: Point::new(0., 1.),
            };
            let mut stops = Vec::new();
            for offset in [0., 1.] {
                stops.push(ColorStop {
                    offset,
                    color: Color::new(color())?.to_array(),
                });
            }
            let gradient = Rc::new(Gradient::new(kind, stops, GradientOptions::default()));
            g.fill(FillStyle::new(&gradient, alpha));
        } else if fill || !stroke {
            g.fill(FillStyle::new(color(), alpha));
        }
        if stroke {
            let ink = FillStyle::new(color(), alpha);
            g.stroke(StrokeStyle::new(pick(1., 5.) as f32, ink));
        }
    }
    Ok(())
}

// The native run uses the same SVG, parsing it into a second Graphics
// for the preview outside the canvas.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct Preview(Rc<Graphics>);

#[cfg(not(target_arch = "wasm32"))]
impl Preview {
    fn new(_: &DemoApp, _: &GraphicsContext) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self(Rc::new(Graphics::new())))
    }
    fn show(&self, g: &GraphicsContext) -> DemoResult {
        self.0.context().clear().svg(&g.to_svg()?)?;
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
use web::Preview;

#[cfg(target_arch = "wasm32")]
mod web {
    use js_sys::Array;
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use wasm_bindgen_futures::{JsFuture, spawn_local};
    use web_sys::{
        Blob, BlobPropertyBag, Document, Element, Event, HtmlAnchorElement, HtmlElement, Url,
    };

    use super::{DemoApp, DemoResult, GraphicsContext};

    const PAGE: &str = r#"
    <style>
      #svg-panes { height:100vh; width:100vw; display:flex; }
      #svg-panes section { background:white; position:relative; flex:1; overflow:hidden; }
      #svg-panes .divider { flex:0 0 2px; background:#ccc; }
      #svg-panes .caption { position:absolute; bottom:12px; left:50%; transform:translateX(-50%);
        pointer-events:none; color:white; font:600 13px sans-serif; border-radius:4px; padding:4px 12px;
        background:rgb(0 0 0 / 60%); z-index:5; }
      #svg-preview, #svg-preview svg { width:100%; height:100%; }
      #svg-tools { display:flex; position:fixed; top:12px; left:50%; transform:translateX(-50%);
        gap:8px; font-family:sans-serif; z-index:10; }
      #svg-tools button { cursor:pointer; color:white; font-weight:600; font-size:14px;
        border:0; padding:8px 16px; border-radius:6px; }
    </style>
    <div id="svg-panes">
      <section id="svg-source"><div class="caption">PixiJS</div></section>
      <div class="divider"></div>
      <section><div class="caption">SVG Export</div><div id="svg-preview"></div></section>
    </div>
    <div id="svg-tools">
      <button style="color:#1a1a2e;background:#4fc3f7">Add Random Shapes</button>
      <button style="background:#ef5350">Clear</button>
      <button style="background:#66bb6a" id="copy-svg">Copy SVG</button>
      <button style="background:#7e57c2" id="save-svg">Download .svg</button>
    </div>"#;

    #[derive(Clone)]
    pub(super) struct Preview(Element);

    impl Preview {
        pub(super) fn new(
            demo: &DemoApp,
            g: &GraphicsContext,
        ) -> Result<Self, Box<dyn std::error::Error>> {
            let document = demo.document()?;
            let body = document.body().ok_or("missing page body")?;
            body.insert_adjacent_html("beforeend", PAGE)
                .map_err(dom_error)?;
            let find = |id| {
                document
                    .get_element_by_id(id)
                    .ok_or_else(|| format!("missing {id}"))
            };
            let canvas = demo.canvas()?;
            find("svg-source")?
                .append_child(&canvas)
                .map_err(dom_error)?;
            for id in ["copy-svg", "save-svg"] {
                let button = find(id)?
                    .dyn_into::<HtmlElement>()
                    .map_err(|_| format!("invalid {id}"))?;
                let drawing = g.clone();
                // These manual actions must start on the original user gesture.
                let click = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
                    let result = drawing
                        .to_svg()
                        .map_err(|error| error.to_string())
                        .and_then(|svg| {
                            if id == "copy-svg" {
                                copy(event, &svg)
                            } else {
                                download(&svg)
                            }
                        });
                    if let Err(error) = result {
                        log::error!("SVG export failed: {error}");
                    }
                })
                .into_js_value();
                button.set_onclick(Some(click.unchecked_ref()));
            }
            Ok(Self(find("svg-preview")?))
        }

        pub(super) fn show(&self, g: &GraphicsContext) -> DemoResult {
            self.0.set_inner_html(&g.to_svg()?);
            Ok(())
        }
    }

    fn dom_error(error: JsValue) -> String {
        format!("SVG page: {error:?}")
    }

    fn copy(event: Event, svg: &str) -> Result<(), String> {
        let button = event
            .current_target()
            .and_then(|target| target.dyn_into::<HtmlElement>().ok())
            .ok_or("missing copy button")?;
        let window = web_sys::window().ok_or("missing window")?;
        let clipboard = window.navigator().clipboard();
        if clipboard.is_undefined() || clipboard.is_null() {
            return Err("clipboard is unavailable".into());
        }
        let writing = clipboard.write_text(svg);
        spawn_local(async move {
            if let Err(error) = JsFuture::from(writing).await {
                log::error!("writing SVG to the clipboard: {error:?}");
                return;
            }
            button.set_text_content(Some("Copied!"));
            let target = button.clone();
            let reset =
                Closure::<dyn FnMut()>::new(move || target.set_text_content(Some("Copy SVG")))
                    .into_js_value();
            if let Err(error) = window
                .set_timeout_with_callback_and_timeout_and_arguments_0(reset.unchecked_ref(), 1500)
            {
                button.set_text_content(Some("Copy SVG"));
                log::error!("resetting the copy button: {error:?}");
            }
        });
        Ok(())
    }

    fn download(svg: &str) -> Result<(), String> {
        let document: Document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or("missing document")?;
        let link = document
            .create_element("a")
            .map_err(dom_error)?
            .dyn_into::<HtmlAnchorElement>()
            .map_err(|_| "missing download link")?;
        let options = BlobPropertyBag::new();
        options.set_type("image/svg+xml");
        let parts = Array::of1(&JsValue::from_str(svg));
        let file = Blob::new_with_str_sequence_and_options(&parts, &options).map_err(dom_error)?;
        let url = Url::create_object_url_with_blob(&file).map_err(dom_error)?;
        link.set_download("pixi-export.svg");
        link.set_href(&url);
        link.click();
        Url::revoke_object_url(&url).map_err(dom_error)
    }
}
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn each_preview_reads_back_the_current_shapes_including_an_empty_document() {
        let random = Random::default();
        let screen = Rectangle::new(0., 0., 639., 720.);
        let drawing = GraphicsContext::new();
        let preview = Preview(Rc::new(Graphics::new()));
        let mut count = 0;
        for clear in [false, false, true, false] {
            if clear {
                drawing.clear();
            } else {
                add(&drawing, screen, &random).unwrap();
            }
            preview.show(&drawing).unwrap();
            let exported = drawing.to_svg().unwrap();
            let parsed = preview.0.context().instructions().len();
            if clear {
                assert_eq!(parsed, 0);
                assert!(!exported.contains("<path"));
            } else {
                assert!(parsed > count);
                assert!(exported.contains("<path"));
            }
            count = parsed;
        }
    }
}

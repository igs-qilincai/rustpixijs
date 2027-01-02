// Ported from PixiJS v8.24.0 examples/html-source_interactive_form.ts (MIT, see THIRD_PARTY_NOTICES.md).
use crate::demo::{Demo, DemoApp, DemoResult, Setup};
use rpixi::app::Context;

pub const DEMO: Demo = Demo::new("html-source_interactive_form", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

#[cfg(not(target_arch = "wasm32"))]
fn start(_cx: &mut Context<'_>, _demo: &DemoApp) -> DemoResult {
    Err("the HTML form requires a browser".into())
}

#[cfg(target_arch = "wasm32")]
use browser::start;

#[cfg(any(target_arch = "wasm32", test))]
fn form(name: &str, blur: u8) -> String {
    // Both the live HTML inputs and the SVG foreignObject use the same layout.
    // An edited name is always a string value in the XML representation.
    let name = name
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<div xmlns="http://www.w3.org/1999/xhtml" style="
          position:absolute;top:0;left:0;transform-origin:0 0;padding:20px;background:#fff;
          border-radius:12px;font-family:system-ui,sans-serif;font-size:16px;
          display:flex;flex-direction:column;gap:12px;width:260px">
        <label style="display:flex;flex-direction:column;gap:4px;color:#333">Name
            <input type="text" value="{name}" style="padding:6px;border:1px solid #ccc;border-radius:6px;font:14px Arial" />
        </label>
        <label style="display:flex;flex-direction:column;gap:4px;color:#333">Blur
            <input type="range" min="0" max="100" value="{blur}" />
        </label>
    </div>"#
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn tilt(x: f32, y: f32) -> [f64; 2] {
    [y, x].map(|difference| (f64::from(difference) / 10.).clamp(-18., 18.))
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::super::mesh_perspective_3d::projected;
    use super::{Context, DemoApp, DemoResult, form, tilt};
    use rpixi::assets::{AssetError, ImageData, SvgOptions};
    use rpixi::events::EventType;
    use rpixi_core::interface::{
        Effects, EventMode, HitArea, LocalFuture, NodeId, TextureDescriptor, TextureId,
    };
    use rpixi_core::math::Point;
    use rpixi_core::objects::PerspectiveMesh;
    use rpixi_render::filter::BlurFilter;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use wasm_bindgen::{JsCast, closure::Closure};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{Document, HtmlElement, PointerEvent};

    const DISTANCE: f64 = 300.;
    const ARIAL: &str = "fonts/arimo/Arimo[wght].ttf";

    // The scripted pointer is delivered to the stage. A real pointer also
    // moves over the HTML controls, so listen on the page while it is open.
    struct Controls {
        element: HtmlElement,
        document: Document,
        listener: Closure<dyn FnMut(PointerEvent)>,
        angles: Rc<Cell<[f64; 2]>>,
    }

    impl Controls {
        fn new(
            document: Document,
            element: HtmlElement,
            center: Point,
        ) -> Result<Self, Box<dyn std::error::Error>> {
            let angles = Rc::new(Cell::new([0.; 2]));
            let moved = Rc::clone(&angles);
            let listener = Closure::<dyn FnMut(PointerEvent)>::new(move |event: PointerEvent| {
                moved.set(tilt(
                    center.x - event.client_x() as f32,
                    center.y - event.client_y() as f32,
                ));
            });
            document
                .add_event_listener_with_callback("pointermove", listener.as_ref().unchecked_ref())
                .map_err(|_| "could not watch the pointer")?;
            Ok(Self {
                element,
                document,
                listener,
                angles,
            })
        }
    }

    impl Drop for Controls {
        fn drop(&mut self) {
            self.element.remove();
            _ = self.document.remove_event_listener_with_callback(
                "pointermove",
                self.listener.as_ref().unchecked_ref(),
            );
        }
    }

    fn picture(
        cx: &Context<'_>,
        [w, h]: [i32; 2],
        font: &str,
        contents: &str,
    ) -> LocalFuture<'static, Result<ImageData, AssetError>> {
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">
            <style>@font-face {{font-family:Arial;src:url(data:font/ttf;base64,{font});font-weight:400 700}}</style>
            <foreignObject width="{w}" height="{h}">{contents}</foreignObject></svg>"#
        );
        let files = cx.app.assets.context();
        let options = SvgOptions {
            width: None,
            height: None,
            resolution: 1.,
            limits: files.limits(),
        };
        files.draw_svg(source, options)
    }

    pub(super) fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
        let fail = |e| format!("could not create the HTML form: {e:?}");
        let document = demo.document()?;
        let wrapper = document.create_element("div").map_err(fail)?;
        let contents = form("Pixi", 0);
        wrapper.set_inner_html(&contents);
        let element = wrapper
            .first_element_child()
            .ok_or("missing form")?
            .dyn_into::<HtmlElement>()
            .map_err(|_| "invalid form element")?;
        let style = element.get_attribute("style").ok_or("missing form style")?;
        element
            .set_attribute("style", &format!("{style};opacity:0"))
            .map_err(fail)?;
        let screen = demo.screen();
        let center = Point::new(screen.width / 2., screen.height / 2.);
        let controls = Controls::new(document, element, center)?;
        controls
            .document
            .body()
            .ok_or("missing document body")?
            .append_child(&controls.element)
            .map_err(fail)?;
        // Wait for the same web font as the reference page before measuring the
        // live input. An SVG used as an image cannot load the page's stylesheet,
        // so give it its own copy of that face from the local reference folder.
        let ready = controls.document.fonts().load("14px Arial");
        let bytes = cx.app.assets.context().fetch(&DemoApp::reference(ARIAL));
        let load = async move {
            JsFuture::from(ready)
                .await
                .map_err(|_| "could not load the form font")?;
            let bytes = bytes.await?.into_vec();
            let binary = bytes.into_iter().map(char::from).collect::<String>();
            web_sys::window()
                .ok_or("missing window")?
                .btoa(&binary)
                .map_err(|_| Box::<dyn std::error::Error>::from("could not encode the form font"))
        };
        let app = demo.clone();
        demo.wait_for(cx, load, move |cx, font| {
            let bounds = [
                controls.element.offset_width(),
                controls.element.offset_height(),
            ];
            let image = picture(cx, bounds, &font, &contents);
            let copy = app.clone();
            app.wait_for(cx, image, move |cx, image| {
                mount(cx, &copy, controls, bounds, font, image)
            });
            Ok(())
        });
        Ok(())
    }

    fn mount(
        cx: &mut Context<'_>,
        app: &DemoApp,
        controls: Controls,
        bounds: [i32; 2],
        font: String,
        image: ImageData,
    ) -> DemoResult {
        let texture = cx.scene.textures.create(
            TextureDescriptor::new(image.width, image.height),
            image.pixels,
        )?;
        let size = Point::new(bounds[0] as f32, bounds[1] as f32);
        let corners = projected(size, [0.; 2], DISTANCE);
        let mesh = PerspectiveMesh::with_grid(texture, corners, [10, 10])?;
        let mesh = cx.scene.create_view(mesh);
        let screen = app.screen();
        let center = Point::new(screen.width / 2., screen.height / 2.);
        cx.scene.set_position(mesh, center)?;
        cx.scene.set_pivot(mesh, [size.x / 2., size.y / 2.])?;
        cx.scene.add_child(app.stage(), mesh)?;
        listen(app, mesh, texture, bounds, font.into());
        let scripted = Rc::clone(&controls.angles);
        cx.scene.set_event_mode(app.stage(), EventMode::Static)?;
        cx.scene
            .set_hit_area(app.stage(), Some(HitArea::Rectangle(screen)))?;
        app.on_event(cx, app.stage(), EventType::PointerMove, move |_, event| {
            scripted.set(tilt(center.x - event.global.x, center.y - event.global.y));
            Ok(())
        })?;
        let style = controls
            .element
            .get_attribute("style")
            .ok_or("missing form style")?;
        app.on_tick(cx, move |cx, _| {
            let mesh = cx
                .scene
                .view_mut::<PerspectiveMesh>(mesh)
                .ok_or("missing perspective mesh")?;
            let angles = controls.angles.get();
            mesh.set_corners(projected(size, angles, DISTANCE))?;
            // Reproduce the mesh projection on the transparent hit target.
            // Its CSS axes use the opposite sign for the rotation around Y.
            let [pitch, yaw] = angles;
            let transform = format!(
                "translate({}px,{}px) perspective({DISTANCE}px) \
                    rotateX({pitch}deg) rotateY({}deg) translate(-50%,-50%)",
                center.x, center.y, -yaw
            );
            controls
                .element
                .set_attribute("style", &format!("{style};transform:{transform}"))
                .map_err(|_| "could not position the HTML inputs")?;
            Ok(())
        });
        Ok(())
    }

    fn listen(app: &DemoApp, mesh: NodeId, texture: TextureId, bounds: [i32; 2], font: Rc<str>) {
        let values = Rc::new(RefCell::new((String::from("Pixi"), 0u8)));
        let filter = BlurFilter::new(0.);
        for (target, is_range) in [("input[type=text]", false), ("input[type=range]", true)] {
            let values = Rc::clone(&values);
            let filter = filter.clone();
            let font = Rc::clone(&font);
            app.on_control(target, move |cx, value| {
                let (name, blur) = &mut *values.borrow_mut();
                if is_range {
                    *blur = value.parse::<u8>()?.min(100);
                    filter.set_strength(f32::from(*blur) / 100. * 4.);
                    let filters = (*blur > 0).then(|| [filter.filter()].into());
                    cx.scene.set_effects(
                        mesh,
                        Effects {
                            filters,
                            ..Effects::default()
                        },
                    )?;
                } else {
                    value.clone_into(name);
                }
                let image = picture(cx, bounds, &font, &form(name, *blur));
                cx.spawn(image, move |cx, result| {
                    let status: DemoResult = match result {
                        Ok(image) => cx
                            .scene
                            .textures
                            .replace(texture, image.width, image.height, image.pixels)
                            .map_err(Into::into),
                        Err(error) => Err(error.into()),
                    };
                    crate::demo::report(status);
                });
                Ok(())
            });
        }
    }
}

#[test]
fn interactive_input_stays_in_its_attribute_and_the_angles_are_bounded() {
    let xml = form(r#"A&B"><b>"#, 60);
    assert!(xml.contains(r#"value="A&amp;B&quot;&gt;&lt;b&gt;""#));
    assert!(xml.contains(r#"value="60""#));
    assert_eq!(tilt(80., 60.), [6., 8.]);
    assert_eq!(tilt(-260., -240.), [-18., -18.]);
}

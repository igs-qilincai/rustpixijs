//! An application without a GPU that gets its input where the platform delivers it: from the events of a window on the
//! desktop, and from those of a canvas in the browser.

use std::rc::Rc;

use rpixi::app::testing::TestRenderer;
use rpixi::app::{App, Context};
use rpixi::events::PointerKind;
use rpixi_core::interface::{EventMode, NodeId};
use rpixi_render::registry::ManualClock;

use super::{rect, set_modes};
pub use platform::Desk;

fn new_app() -> (App, ManualClock) {
    let clock = ManualClock::default();
    let app = App::with_renderer(TestRenderer::new(), Rc::new(clock.clone()));
    (app, clock)
}

impl Desk {
    /// With an interactive square that is 50 wide, and the stage around it.
    pub fn with_square() -> (Self, NodeId, NodeId) {
        let mut desk = Self::new();
        let (stage, square) = desk.add_square();
        (desk, stage, square)
    }

    pub fn add_square(&mut self) -> (NodeId, NodeId) {
        self.with(|cx| {
            let stage = cx.app.stage();
            let square = rect(cx, stage, [0.0, 0.0, 50.0, 50.0]);
            set_modes(cx, EventMode::Static, [square]);
            cx.render_stage().unwrap();
            (stage, square)
        })
    }

    pub fn click(&mut self, x: f32, y: f32) {
        self.press(x, y);
        self.release(x, y);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use rpixi::app::WindowInput;
    use rpixi::events::CursorStyle;
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    use winit::event::{DeviceId, ElementState, MouseButton, Touch, TouchPhase, WindowEvent};

    use super::*;

    pub struct Desk {
        app: App,
        pub clock: ManualClock,
        pub input: WindowInput,
        cursor: String,
    }

    impl Desk {
        pub fn new() -> Self {
            let (app, clock) = new_app();
            Self {
                app,
                clock,
                input: WindowInput::new(PhysicalSize::new(800, 600), 1.0),
                cursor: String::new(),
            }
        }

        pub fn with<R>(&mut self, action: impl FnOnce(&mut Context<'_>) -> R) -> R {
            self.app.with(action)
        }

        pub fn send(&mut self, event: &WindowEvent) {
            self.input.handle(event);
            let input = &mut self.input;
            self.app.with(|cx| input.send(cx));
            if let Some(CursorStyle::Css(css)) = self.app.context().app.events.take_cursor_style() {
                self.cursor = css;
            }
        }

        pub fn move_to(&mut self, x: f32, y: f32) {
            self.send(&WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position: PhysicalPosition::new(x.into(), y.into()),
            });
        }

        pub fn button(&mut self, button: MouseButton, state: ElementState) {
            self.send(&WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                state,
                button,
            });
        }

        pub fn press(&mut self, x: f32, y: f32) {
            self.move_to(x, y);
            self.button(MouseButton::Left, ElementState::Pressed);
        }

        pub fn release(&mut self, x: f32, y: f32) {
            self.move_to(x, y);
            self.button(MouseButton::Left, ElementState::Released);
        }

        /// Somewhere else, but the event says so at the given place.
        pub fn release_outside(&mut self) {
            self.release(-10.0, 25.0);
        }

        pub fn leave(&mut self) {
            self.send(&WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            });
        }

        pub fn open_menu(&mut self, x: f32, y: f32) -> bool {
            self.move_to(x, y);
            self.button(MouseButton::Right, ElementState::Pressed);
            self.button(MouseButton::Right, ElementState::Released);
            false
        }

        pub fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32) {
            self.send(&WindowEvent::Touch(Touch {
                device_id: DeviceId::dummy(),
                phase,
                location: PhysicalPosition::new(x.into(), y.into()),
                force: None,
                id,
            }));
        }

        pub fn press_with(&mut self, kind: PointerKind, x: f32, y: f32) {
            match kind {
                PointerKind::Touch => self.touch(5, TouchPhase::Started, x, y),
                _ => self.press(x, y),
            }
        }

        /// The value of `cursor` in CSS.
        pub fn cursor(&self) -> String {
            self.cursor.clone()
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use rpixi::app::WebApp;
    use wasm_bindgen::JsCast;
    use web_sys::{
        HtmlCanvasElement, HtmlElement, MouseEventInit, Node, PointerEvent, PointerEventInit,
        ShadowRootInit, ShadowRootMode,
    };

    use super::*;

    pub struct Desk {
        app: WebApp,
        pub clock: ManualClock,
        pub canvas: HtmlCanvasElement,
        /// What was added to the page.
        pub outside: HtmlElement,
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            self.app.destroy();
            self.outside.remove();
        }
    }

    fn element(name: &str) -> HtmlElement {
        let document = web_sys::window().unwrap().document().unwrap();
        document.create_element(name).unwrap().unchecked_into()
    }

    impl Desk {
        pub fn new() -> Self {
            let canvas = element("canvas");
            Self::on(canvas.clone().unchecked_into(), canvas)
        }

        /// If the mode is closed, the page does not see the canvas itself.
        pub fn in_shadow(mode: ShadowRootMode) -> Self {
            let host = element("div");
            let options = ShadowRootInit::new(mode);
            let root = host.attach_shadow(&options).unwrap();
            let canvas = element("canvas");
            root.append_child(&canvas).unwrap();
            Self::on(canvas.unchecked_into(), host)
        }

        fn on(canvas: HtmlCanvasElement, outside: HtmlElement) -> Self {
            let style = "position:fixed;left:0;top:0;width:800px;height:600px";
            canvas.style().set_css_text(style);
            let body: Node = body().into();
            body.append_child(&outside).unwrap();
            let (app, clock) = new_app();
            Self {
                app: WebApp::with_app(app, canvas.clone(), |_| ()),
                clock,
                canvas,
                outside,
            }
        }

        pub fn with<R>(&mut self, action: impl FnOnce(&mut Context<'_>) -> R) -> R {
            self.app.with(action).unwrap()
        }

        /// Returns whether its default action was prevented.
        pub fn send(
            &self,
            target: &HtmlElement,
            kind: &str,
            pointer: PointerKind,
            [x, y]: [f32; 2],
        ) -> bool {
            let options = PointerEventInit::new();
            options.set_client_x(x as i32);
            options.set_client_y(y as i32);
            options.set_bubbles(true);
            options.set_composed(true);
            options.set_cancelable(true);
            options.set_pointer_id(if pointer == PointerKind::Touch { 5 } else { 1 });
            options.set_pointer_type(match pointer {
                PointerKind::Mouse => "mouse",
                PointerKind::Pen => "pen",
                _ => "touch",
            });
            let event = PointerEvent::new_with_event_init_dict(kind, &options).unwrap();
            target.dispatch_event(&event).unwrap();
            event.default_prevented()
        }

        fn mouse(&self, kind: &str, x: f32, y: f32) {
            self.send(&self.canvas, kind, PointerKind::Mouse, [x, y]);
        }

        pub fn move_to(&mut self, x: f32, y: f32) {
            self.mouse("pointermove", x, y);
        }

        pub fn press(&mut self, x: f32, y: f32) {
            self.mouse("pointerdown", x, y);
        }

        pub fn release(&mut self, x: f32, y: f32) {
            self.mouse("pointerup", x, y);
        }

        /// Somewhere else, but the event says so at the given place.
        pub fn release_outside(&mut self) {
            self.send(&body(), "pointerup", PointerKind::Mouse, [25.0, 25.0]);
        }

        pub fn leave(&mut self) {
            self.mouse("pointerleave", 150.0, 150.0);
        }

        pub fn open_menu(&mut self, x: f32, y: f32) -> bool {
            let options = MouseEventInit::new();
            options.set_client_x(x as i32);
            options.set_client_y(y as i32);
            options.set_bubbles(true);
            options.set_cancelable(true);
            let event =
                web_sys::MouseEvent::new_with_mouse_event_init_dict("contextmenu", &options);
            let event = event.unwrap();
            self.canvas.dispatch_event(&event).unwrap();
            event.default_prevented()
        }

        pub fn press_with(&mut self, kind: PointerKind, x: f32, y: f32) {
            self.send(&self.canvas, "pointerdown", kind, [x, y]);
        }

        /// The value of `cursor` in CSS.
        pub fn cursor(&self) -> String {
            let value = self.canvas.style().get_property_value("cursor");
            value.unwrap()
        }
    }

    pub fn body() -> HtmlElement {
        web_sys::window()
            .unwrap()
            .document()
            .unwrap()
            .body()
            .unwrap()
    }
}

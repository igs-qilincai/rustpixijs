// Based on PixiJS v8.24.0 src/dom/{CanvasObserver,DOMPipe}.ts
// (MIT, see THIRD_PARTY_NOTICES.md).
use std::cell::Cell;
use std::rc::Rc;

use indexmap::{IndexMap, map::Entry};
use rpixi_core::interface::{ChangeNotifier, NodeId};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::scene::Scene;
use rpixi_core::shapes::Rectangle;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{Element, HtmlCanvasElement, HtmlElement, ResizeObserver};

use super::{DomContainer, Views, div};

struct Observer {
    observer: ResizeObserver,
    _callback: Closure<dyn FnMut()>,
}

impl Observer {
    fn new(element: &Element, callback: impl FnMut() + 'static) -> Result<Self, JsValue> {
        let callback = Closure::<dyn FnMut()>::new(callback);
        let observer = ResizeObserver::new(callback.as_ref().unchecked_ref())?;
        observer.observe(element);
        Ok(Self {
            observer,
            _callback: callback,
        })
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

#[derive(Default)]
pub(in crate::app) struct Overlay {
    canvas: Option<HtmlCanvasElement>,
    root: Option<HtmlElement>,
    placement: Option<CanvasPlacement>,
    attached: IndexMap<NodeId, Child>,
}

impl Overlay {
    pub(in crate::app) fn new(scene: &mut Scene) -> Self {
        scene.resources.insert(Views::default());
        Self::default()
    }

    pub(super) fn set_canvas(&mut self, canvas: Option<HtmlCanvasElement>) {
        if self.canvas != canvas {
            self.detach();
            self.canvas = canvas;
        }
    }

    pub(super) fn root(&mut self) -> Result<HtmlElement, JsValue> {
        if let Some(root) = &self.root {
            return Ok(root.clone());
        }
        let root = div()?;
        root.style().set_css_text(
            "position:absolute;top:0;left:0;transform-origin:0 0;pointer-events:none;z-index:1000",
        );
        self.root = Some(root.clone());
        Ok(root)
    }

    fn detach(&mut self) {
        self.attached.clear();
        self.placement = None;
        if let Some(root) = &self.root {
            root.remove();
        }
    }

    pub(in crate::app) fn sync(
        &mut self,
        scene: &Scene,
        screen: Rectangle,
        node: NodeId,
        transform: Option<Matrix>,
    ) {
        if self.canvas.is_none() {
            return;
        }
        if let Err(error) = self.place(scene, screen, node, transform) {
            self.detach();
            log::warn!("Could not place the DOM overlay: {error:?}");
        }
    }

    fn place(
        &mut self,
        scene: &Scene,
        screen: Rectangle,
        node: NodeId,
        transform: Option<Matrix>,
    ) -> Result<(), JsValue> {
        let Ok(views) = scene.resources.get::<Views>() else {
            self.detach();
            return Ok(());
        };
        if views.0.is_empty() && self.attached.is_empty() {
            return Ok(());
        }
        let mut visible = views
            .0
            .iter()
            .filter_map(|(&id, notifier)| {
                let matrix = scene.drawn_transform(id)?;
                Some((id, notifier, matrix, scene.view::<DomContainer>(id)?))
            })
            .peekable();
        if visible.peek().is_none() {
            self.detach();
            return Ok(());
        }
        let root = self.root()?;
        let Some(canvas) = &self.canvas else {
            return Ok(());
        };
        let Some(parent) = canvas.parent_node() else {
            self.detach();
            return Ok(());
        };
        if root.parent_node().as_ref() != Some(&parent) {
            parent.append_child(&root)?;
        }
        let placement = match &mut self.placement {
            Some(placement) => placement,
            None => self
                .placement
                .insert(CanvasPlacement::new(canvas, &root, screen)?),
        };
        placement.screen.set(screen);
        align(canvas, &root, screen, &placement.offset);

        self.attached.retain(|&id, child| {
            views.0.contains_key(&id)
                && scene.drawn_transform(id).is_some()
                && scene
                    .view::<DomContainer>(id)
                    .is_some_and(|view| view.element == child.element)
                && child
                    .element
                    .parent_node()
                    .is_some_and(|parent| parent.is_same_node(Some(&root)))
        });
        // RenderOptions replaces the transform of the root for this draw.
        let replacement = transform.and_then(|mut replacement| {
            let mut original = scene.drawn_transform(node)?;
            replacement.append(original.invert());
            replacement.a.is_finite().then_some(replacement)
        });
        for (id, notifier, mut matrix, view) in visible {
            if let Some(replacement) = replacement {
                matrix.prepend(&replacement);
            }
            let child = match self.attached.entry(id) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(Child::new(&root, view, notifier)?),
            };
            child.placement.set((view.anchor, matrix));
            place_element(&view.element, view.anchor, matrix);
            let alpha = scene.drawn_alpha(id).unwrap_or(1.);
            view.element
                .style()
                .set_property("opacity", &alpha.to_string())?;
        }
        Ok(())
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.detach();
    }
}

struct CanvasPlacement {
    screen: Rc<Cell<Rectangle>>,
    offset: Rc<Cell<(f64, f64)>>,
    _observer: Observer,
}

impl CanvasPlacement {
    fn new(
        canvas: &HtmlCanvasElement,
        root: &HtmlElement,
        screen: Rectangle,
    ) -> Result<Self, JsValue> {
        let screen = Rc::new(Cell::new(screen));
        let offset = Rc::new(Cell::new((0., 0.)));
        root.style().remove_property("transform")?;
        let observer = {
            let size = Rc::clone(&screen);
            let previous = Rc::clone(&offset);
            let watched = canvas.clone();
            let root = root.clone();
            Observer::new(canvas, move || {
                align(&watched, &root, size.get(), &previous)
            })?
        };
        Ok(Self {
            screen,
            offset,
            _observer: observer,
        })
    }
}

// Determine the offset in the root's containing block, even if the canvas
// parent is itself positioned or scrolled. The screen is in logical units.
fn align(
    canvas: &HtmlCanvasElement,
    root: &HtmlElement,
    screen: Rectangle,
    offset: &Cell<(f64, f64)>,
) {
    let rect = canvas.get_bounding_client_rect();
    let origin = root.get_bounding_client_rect();
    let (x, y) = offset.get();
    let (x, y) = (
        x + rect.left() - origin.left(),
        y + rect.top() - origin.top(),
    );
    offset.set((x, y));
    let scale = |pixels: f64, length: f32| {
        if length > 0. {
            pixels / f64::from(length)
        } else {
            0.
        }
    };
    let (sx, sy) = (
        scale(rect.width(), screen.width),
        scale(rect.height(), screen.height),
    );
    let transform = format!("matrix({sx},0,0,{sy},{x},{y})");
    _ = root.style().set_property("transform", &transform);
}

struct Child {
    element: HtmlElement,
    placement: Rc<Cell<(Point, Matrix)>>,
    _observer: Observer,
}

impl Child {
    fn new(
        root: &HtmlElement,
        view: &DomContainer,
        notifier: &ChangeNotifier,
    ) -> Result<Self, JsValue> {
        let element = &view.element;
        let style = element.style();
        style.set_property("position", "absolute")?;
        style.set_property("pointer-events", "auto")?;
        style.set_property("top", "0")?;
        style.set_property("left", "0")?;
        let placement = Rc::new(Cell::new((view.anchor, Matrix::IDENTITY)));
        let observer = {
            let watched = element.clone();
            let current = Rc::clone(&placement);
            let changed = notifier.clone();
            Observer::new(element, move || {
                let (anchor, matrix) = current.get();
                place_element(&watched, anchor, matrix);
                changed.notify();
            })?
        };
        root.append_child(element)?;
        // Measurements made before the element entered the document can be zero.
        notifier.notify();
        Ok(Self {
            element: element.clone(),
            placement,
            _observer: observer,
        })
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.element.remove();
    }
}

fn place_element(element: &HtmlElement, anchor: Point, matrix: Matrix) {
    let Matrix { a, b, c, d, tx, ty } = matrix;
    let ax = element.offset_width() as f32 * anchor.x;
    let ay = element.offset_height() as f32 * anchor.y;
    let origin = format!("{ax}px {ay}px");
    let transform = format!("matrix({a},{b},{c},{d},{},{})", tx - ax, ty - ay);
    let style = element.style();
    _ = style.set_property("transform-origin", &origin);
    _ = style.set_property("transform", &transform);
}

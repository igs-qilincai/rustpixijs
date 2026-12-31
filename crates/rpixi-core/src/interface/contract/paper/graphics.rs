//! Graphics with a context that several nodes share.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::bounds::Bounds;
use crate::interface::contract::Stage;
use crate::interface::contract::views::UVS;
use crate::interface::{
    ChangeNotifier, Counters, ElementColor, ElementDesc, ElementKey, EmitContext, FillStyle,
    GeometryRef, Observers, Paint, PrepareContext, RemoveContext, Structure, TextureId,
    UpdateContext, ValidateContext, View,
};
use crate::math::Point;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

struct Shape {
    rect: Rectangle,
    fill: FillStyle,
}

struct Batch {
    positions: Vec<[f32; 2]>,
    texture: Option<TextureId>,
    color: [f32; 4],
}

/// Shared by all nodes that show it. The triangles are only computed once.
#[derive(Default)]
struct GraphicsContext {
    shapes: RefCell<Vec<Shape>>,
    observers: Observers,
    /// Counts new structures.
    structure: Cell<u32>,
    batches: RefCell<Option<Rc<[Batch]>>>,
}

impl GraphicsContext {
    fn rect(&self, rect: Rectangle, fill: FillStyle) {
        self.shapes.borrow_mut().push(Shape { rect, fill });
        self.structure.update(|structure| structure + 1);
        self.changed();
    }

    fn set_color(&self, index: usize, color: [f32; 3]) {
        self.shapes.borrow_mut()[index].fill.color = color;
        self.changed();
    }

    fn changed(&self) {
        self.batches.take();
        self.observers.notify();
    }

    fn batches(&self, counters: &mut Counters) -> Rc<[Batch]> {
        let mut batches = self.batches.borrow_mut();
        let batches = batches.get_or_insert_with(|| {
            let shapes = self.shapes.borrow();
            counters.triangulations += shapes.len() as u32;
            let batch = |shape: &Shape| {
                let (left, top) = (shape.rect.left(), shape.rect.top());
                let (right, bottom) = (shape.rect.right(), shape.rect.bottom());
                let [red, green, blue] = shape.fill.color;
                Batch {
                    positions: vec![[left, top], [right, top], [right, bottom], [left, bottom]],
                    texture: match &shape.fill.paint {
                        Paint::Texture { texture, .. } => Some(texture.source()),
                        _ => None,
                    },
                    color: [red, green, blue, shape.fill.alpha],
                }
            };
            shapes.iter().map(batch).collect()
        });
        Rc::clone(batches)
    }
}

struct Graphics {
    context: Rc<GraphicsContext>,
    observing: Option<ChangeNotifier>,
    structure: Option<u32>,
    batches: Rc<[Batch]>,
}

impl Graphics {
    fn new(context: &Rc<GraphicsContext>) -> Self {
        Self {
            context: context.clone(),
            observing: None,
            structure: None,
            batches: Rc::new([]),
        }
    }

    fn elements(&self) -> impl Iterator<Item = ElementDesc<'_>> {
        (0..).zip(&*self.batches).map(|(key, batch)| ElementDesc {
            texture: batch.texture,
            color: ElementColor::Uniform(batch.color),
            ..ElementDesc::new(
                ElementKey(key),
                GeometryRef::Mesh {
                    positions: &batch.positions,
                    uvs: &UVS,
                    indices: &[0, 1, 2, 0, 2, 3],
                },
            )
        })
    }
}

impl View for Graphics {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let notifier = ctx.notifier();
        self.context.observers.subscribe(&notifier);
        self.observing = Some(notifier);
    }

    fn bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        for shape in &*self.context.shapes.borrow() {
            bounds.add_rect(&shape.rect, None);
        }
        bounds
    }

    fn contains_point(&self, point: Point) -> bool {
        let shapes = self.context.shapes.borrow();
        shapes
            .iter()
            .any(|shape| shape.rect.contains(point.x, point.y))
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        self.batches = self.context.batches(ctx.counters());
        let structure = Some(self.context.structure.get());
        if std::mem::replace(&mut self.structure, structure) == structure {
            Structure::Unchanged
        } else {
            Structure::Changed
        }
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        for element in self.elements() {
            ctx.element(&element);
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        for element in self.elements() {
            ctx.element(&element);
        }
    }

    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
        if let Some(notifier) = self.observing.take() {
            self.context.observers.unsubscribe(&notifier);
        }
        self.structure = None;
    }
}

#[test]
fn nodes_share_a_context_that_changes_without_the_scene() {
    let mut stage = Stage::new();
    let context = Rc::new(GraphicsContext::default());
    context.rect(Rectangle::new(0.0, 0.0, 10.0, 10.0), FillStyle::default());
    let a = stage.add(Graphics::new(&context));
    let b = stage.add(Graphics::new(&context));
    stage.move_to(b, 100.0, 0.0);
    let report = stage.update();
    assert_eq!(report.counters.triangulations, 1);

    context.set_color(0, [0.0, 1.0, 0.0]);
    let report = stage.update();
    assert!(report.rebuilt_groups.is_empty());
    assert_eq!(report.updated_views, [a, b]);
    stage.draw();
    assert_eq!(stage.element(b, 0).colors[0], [0.0, 1.0, 0.0, 1.0]);

    context.rect(Rectangle::new(20.0, 0.0, 10.0, 10.0), FillStyle::default());
    let hit = |stage: &mut Stage, x| {
        let point = Point::new(x, 5.0);
        stage.scene.view_contains(a, point).unwrap()
    };
    assert!(hit(&mut stage, 25.0) && !hit(&mut stage, 15.0));
    assert!(stage.frame());
    assert_eq!(stage.element(b, 1).positions[0], [120.0, 0.0]);

    stage.scene.detach(b).unwrap();
    assert_eq!(context.observers.len(), 1);
}

//! Changes graphics and the contexts that they share at random. They have to behave like new ones with the same shapes.
//!
//! More seeds: `RPIXI_SEEDS=0..20000 cargo test --release -p rpixi-core --test scene random`.

use std::rc::Rc;

use rpixi_core::graphics::{BatchMode, DashLineShader, Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::testing::RecordingRenderer;
use rpixi_core::interface::{
    BlendMode, ColorStop, EventMode, FillStyle, Gradient, GradientKind, GradientOptions, Mask,
    NodeId, Paint, StrokeStyle, Texture, TextureDescriptor, TextureId, TextureSpace,
};
use rpixi_core::math::Point;
use rpixi_core::scene::RenderLayer;

use crate::random::{assert_same, copy, describe, seeds};
use crate::support::{Random, World};

const FRAMES: usize = 8;
const TEXTURES: usize = 3;

#[derive(Clone, Copy, Debug)]
enum Ink {
    Solid,
    /// Position in the list of textures.
    Texture(usize, TextureSpace),
    Gradient,
}

#[derive(Clone, Copy, Debug)]
struct Shape {
    /// A rectangle, a circle, a star or an open path.
    outline: usize,
    area: [f32; 4],
    alpha: f32,
    ink: Ink,
    /// The width, for shapes that are not filled.
    stroke: Option<f32>,
    has_hole: bool,
}

/// What a context contains.
#[derive(Clone, Debug)]
struct Content {
    shapes: Vec<Shape>,
    mode: BatchMode,
    dash: Option<f32>,
}

#[derive(Clone, Copy)]
struct Shown {
    node: NodeId,
    /// Position in [`Run::contexts`].
    context: usize,
    is_smooth: bool,
}

struct Run {
    seed: u64,
    random: Random,
    world: World,
    textures: Vec<TextureId>,
    /// The size of each texture, or nothing if it was destroyed.
    sizes: Vec<Option<[u32; 2]>>,
    gradient: Rc<Gradient>,
    contexts: Vec<(Content, GraphicsContext)>,
    graphics: Vec<Shown>,
    /// The first one is the root.
    containers: Vec<NodeId>,
    layer: NodeId,
    renderer: RecordingRenderer,
    trace: Vec<String>,
}

fn random_shape(random: &mut Random) -> Shape {
    let outline = random.below(4);
    let is_stroke = outline == 3 || random.one_in(3);
    let space = random.pick(&[TextureSpace::Local, TextureSpace::Global]);
    Shape {
        outline,
        area: [0, 0, 1, 1].map(|least| (least + random.below(12)) as f32 * 4.0),
        alpha: random.pick(&[1.0, 1.0, 0.5, 0.0]),
        ink: match random.below(5) {
            0 | 1 => Ink::Texture(random.below(TEXTURES), space),
            2 => Ink::Gradient,
            _ => Ink::Solid,
        },
        stroke: is_stroke.then(|| random.pick(&[1.0, 4.0])),
        has_hole: !is_stroke && random.one_in(5),
    }
}

fn random_content(random: &mut Random) -> Content {
    let count = random.pick(&[0, 1, 1, 2, 9]);
    Content {
        shapes: (0..count).map(|_| random_shape(random)).collect(),
        mode: random_mode(random),
        dash: random.one_in(5).then_some(3.0),
    }
}

fn random_mode(random: &mut Random) -> BatchMode {
    let modes = [BatchMode::Auto, BatchMode::Batch, BatchMode::NoBatch];
    random.pick(&modes)
}

fn draw(context: &GraphicsContext, shape: &Shape, textures: &[TextureId], ramp: &Rc<Gradient>) {
    let [x, y, width, height] = shape.area;
    match shape.outline {
        0 => context.rect(x, y, width, height),
        1 => context.circle(x, y, width),
        2 => context.star(x, y, 7, width, height, 0.0),
        _ => context
            .move_to(x, y)
            .line_to(width, y)
            .line_to(x, height)
            .line_to(width, height),
    };
    let fill = FillStyle {
        paint: match shape.ink {
            Ink::Solid => Paint::Solid,
            Ink::Texture(index, space) => Paint::Texture {
                texture: Texture::from(textures[index]),
                matrix: None,
                space,
            },
            Ink::Gradient => Paint::Gradient(ramp.clone()),
        },
        ..FillStyle::new(0xff8000, shape.alpha)
    };
    if let Some(width) = shape.stroke {
        let fill_and_width = StrokeStyle {
            width,
            fill,
            ..StrokeStyle::default()
        };
        context.stroke(fill_and_width);
    } else {
        context.fill(fill);
    }
    if shape.has_hole {
        context.rect(x + 1.0, y + 1.0, 2.0, 2.0).cut();
    }
}

fn new_context(
    content: &Content,
    textures: &[TextureId],
    gradient: &Rc<Gradient>,
) -> GraphicsContext {
    let context = GraphicsContext::new();
    for shape in &content.shapes {
        draw(&context, shape, textures, gradient);
    }
    let dash = content.dash.map(|dash| DashLineShader::new(dash, 2.0));
    context.set_dash_line(dash.as_ref());
    context.set_batch_mode(content.mode);
    context
}

fn new_node(world: &mut World, context: GraphicsContext, is_smooth: bool) -> NodeId {
    let node = if is_smooth {
        world.create_view(SmoothGraphics::from_context(context))
    } else {
        world.create(Graphics::from_context(context))
    };
    world.set_event_mode(node, EventMode::Static).unwrap();
    node
}

impl Run {
    fn new(seed: u64) -> Self {
        let mut world = World::new();
        let [root, layer] = [world.container(), world.create(RenderLayer::new())];
        world.add(root, [layer]);
        let gradient = Gradient::new(
            GradientKind::Linear {
                start: Point::ZERO,
                end: Point::new(1.0, 1.0),
            },
            vec![ColorStop {
                offset: 0.0,
                color: [1.0, 0.0, 0.0, 1.0],
            }],
            GradientOptions::default(),
        );
        let mut run = Self {
            seed,
            random: Random::new(seed),
            world,
            textures: Vec::new(),
            sizes: vec![Some([8, 4]); TEXTURES],
            gradient: Rc::new(gradient),
            contexts: Vec::new(),
            graphics: Vec::new(),
            containers: vec![root],
            layer,
            renderer: RecordingRenderer::new(),
            trace: Vec::new(),
        };
        run.textures = new_textures(&mut run.world, &run.sizes);
        for _ in 0..4 {
            let content = random_content(&mut run.random);
            let context = new_context(&content, &run.textures, &run.gradient);
            run.contexts.push((content, context));
        }
        for _ in 0..3 {
            let (node, parent) = (run.world.container(), run.random.pick(&run.containers));
            run.world.add(parent, [node]);
            run.containers.push(node);
        }
        for _ in 0..9 {
            run.create();
        }
        run
    }

    fn create(&mut self) {
        let index = self.random.below(self.contexts.len());
        let is_smooth = self.random.one_in(3);
        let context = self.contexts[index].1.clone();
        let node = new_node(&mut self.world, context, is_smooth);
        self.world.add(self.random.pick(&self.containers), [node]);
        self.graphics.push(Shown {
            node,
            context: index,
            is_smooth,
        });
    }

    fn change_context(&mut self) -> String {
        let index = self.random.below(self.contexts.len());
        let random = &mut self.random;
        let (content, context) = &mut self.contexts[index];
        let action = random.below(6);
        match action {
            0..3 => {
                let shape = random_shape(random);
                draw(context, &shape, &self.textures, &self.gradient);
                content.shapes.push(shape);
            }
            3 => {
                context.clear();
                content.shapes.clear();
            }
            4 => {
                content.mode = random_mode(random);
                context.set_batch_mode(content.mode);
            }
            _ => {
                content.dash = random.one_in(2).then_some(5.0);
                let dash = content.dash.map(|dash| DashLineShader::new(dash, 2.0));
                context.set_dash_line(dash.as_ref());
            }
        }
        format!("context {index}: {action} {content:?}")
    }

    fn change(&mut self) {
        let index = self.random.below(self.graphics.len());
        let Shown {
            node, is_smooth, ..
        } = self.graphics[index];
        let container = self.random.pick(&self.containers);
        let (random, world) = (&mut self.random, &mut self.world);
        let action = random.below(20);
        let result = match action {
            0..6 => self.change_context(),
            6 | 7 => {
                let shown = random.below(self.contexts.len());
                self.graphics[index].context = shown;
                let context = self.contexts[shown].1.clone();
                if is_smooth {
                    let view = world.view_mut::<SmoothGraphics>(node);
                    view.unwrap().set_context(context);
                } else {
                    let view = world.view_mut::<Graphics>(node);
                    view.unwrap().set_context(context);
                }
                format!("shows {shown}")
            }
            8 | 9 => {
                let moved = random.pick(&[node, container]);
                let [x, y] = [(); 2].map(|()| random.below(9) as f32);
                world.move_to(moved, x, y);
                format!("{moved:?} {x} {y}")
            }
            10 => {
                let scale = random.pick(&[-1.0, 0.5, 1.0, 3.0]);
                world.set_scale(node, (scale, 1.0)).unwrap();
                format!("{scale}")
            }
            11 => {
                let (tint, alpha) = (random.pick(&[[255; 3], [9; 3]]), random.pick(&[1.0, 0.5]));
                let blend = random.pick(&[BlendMode::Inherit, BlendMode::Add]);
                world.set_tint(node, tint).unwrap();
                world.set_alpha(node, alpha).unwrap();
                world.set_blend(node, blend).unwrap();
                format!("{tint:?} {alpha} {blend:?}")
            }
            12 => {
                let (hidden, shown) = (random.pick(&self.containers[1..]), !random.one_in(3));
                let hidden = random.pick(&[node, hidden]);
                world.set_visible(hidden, shown).unwrap();
                format!("{hidden:?} {shown}")
            }
            13 if self.graphics.len() > 6 => {
                self.graphics.swap_remove(index);
                world.destroy(node).unwrap();
                String::new()
            }
            13 => {
                self.create();
                String::new()
            }
            14 => format!("{:?}", world.add_child(container, node)),
            15 => {
                let is_group = world.render_group(container).is_some();
                format!("{:?}", world.set_render_group(container, !is_group))
            }
            16 if world.layer_of(node).is_some() => {
                format!("{:?}", world.detach_from_layer(node))
            }
            16 => format!("{:?}", world.attach_to_layer(self.layer, node)),
            17 => {
                let mask = (!random.one_in(3)).then(|| Mask::new(node));
                format!("{mask:?} {:?}", world.set_mask(container, mask))
            }
            18 => {
                let index = random.below(TEXTURES);
                if self.sizes[index].is_some() {
                    let size = [(); 2].map(|()| 1 + random.below(9) as u32);
                    let (id, textures) = (self.textures[index], &mut world.textures);
                    textures.resize_target(id, size[0], size[1]).unwrap();
                    self.sizes[index] = Some(size);
                }
                format!("{index}")
            }
            _ if random.one_in(6) => {
                let index = random.below(TEXTURES);
                world.textures.destroy(self.textures[index]);
                self.sizes[index] = None;
                format!("{index}")
            }
            _ => return,
        };
        self.trace.push(format!("{action}: {node:?} {result}"));
    }

    fn frame(&mut self) {
        for _ in 0..self.random.pick(&[0, 1, 2, 4, 12]) {
            self.change();
            if self.random.one_in(6) {
                // The scene may remember the answer.
                let node = self.random.pick(&self.graphics).node;
                self.trace.push(format!("query {node:?}"));
                self.world.global_bounds(node).unwrap();
            }
        }
        self.trace.push("frame".into());
        let graphics = self.graphics.iter().map(|shown| shown.node);
        let containers = self.containers.iter().copied();
        let nodes: Vec<_> = containers.chain([self.layer]).chain(graphics).collect();

        let mut new = World::new();
        let sizes = self.sizes.iter().map(|size| size.or(Some([8, 4])));
        let textures = new_textures(&mut new, &sizes.collect::<Vec<_>>());
        for (id, size) in textures.iter().zip(&self.sizes) {
            if size.is_none() {
                new.textures.destroy(*id);
            }
        }
        let contexts: Vec<_> = self.contexts.iter().collect();
        let contexts = contexts
            .iter()
            .map(|(content, _)| new_context(content, &textures, &self.gradient));
        let contexts: Vec<_> = contexts.collect();
        let copies = copy(&self.world, &nodes, &mut new, |new, node| {
            let shown = self.graphics.iter().find(|shown| shown.node == node);
            let shown = shown.unwrap();
            new_node(new, contexts[shown.context].clone(), shown.is_smooth)
        });

        let root = self.containers[0];
        self.world.frame(root);
        new.frame(copies[0]);
        let actual = describe(&mut self.world, &nodes, &self.textures);
        assert_same(&actual, &describe(&mut new, &copies, &textures));
        // This one finds out itself whether all changes were listed. It misses some frames.
        if !self.random.one_in(4) {
            self.world.draw(&mut self.renderer);
        }
        for (index, (_, context)) in self.contexts.iter().enumerate() {
            let same = &contexts[index];
            let point = Point::new(self.random.below(40) as f32, self.random.below(40) as f32);
            assert_eq!(context.contains_point(point), same.contains_point(point));
        }
        for (&node, &copy) in nodes.iter().zip(&copies) {
            let bounds = self.world.global_bounds(node).unwrap().rectangle();
            assert_eq!(bounds, new.global_bounds(copy).unwrap().rectangle());
            let bounds = self.world.local_bounds(node).unwrap().rectangle();
            assert_eq!(bounds, new.local_bounds(copy).unwrap().rectangle());
        }
        let [x, y] = [(); 2].map(|()| self.random.below(50) as f32);
        let hit = |world: &mut World, root| {
            let hits = world.hit_test_all(root, Point::new(x, y));
            hits.unwrap().target
        };
        let position = |nodes: &[NodeId], hit: Option<NodeId>| {
            hit.map(|hit| nodes.iter().position(|node| *node == hit))
        };
        let actual = position(&nodes, hit(&mut self.world, root));
        assert_eq!(actual, position(&copies, hit(&mut new, copies[0])));
        let idle = self.world.frame(root);
        assert_eq!(idle.counters.triangulations, 0);
        assert!(idle.rebuilt_groups.is_empty() && idle.updated_views.is_empty());
    }
}

fn new_textures(world: &mut World, sizes: &[Option<[u32; 2]>]) -> Vec<TextureId> {
    let sizes = sizes.iter().flatten().map(|[width, height]| {
        let descriptor = TextureDescriptor::new(*width, *height);
        world.textures.create_target(descriptor).unwrap()
    });
    sizes.collect()
}

impl Drop for Run {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let trace = &self.trace[self.trace.len().saturating_sub(60)..];
            println!("{}\nseed {}", trace.join("\n"), self.seed);
        }
    }
}

#[test]
fn changed_graphics_look_like_new_ones() {
    for seed in seeds() {
        let mut run = Run::new(seed);
        for _ in 0..FRAMES {
            run.frame();
        }
    }
}

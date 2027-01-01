//! Random changes of graphics. The same scene made from scratch has to look the same.
//!
//! More seeds: `RPIXI_SEEDS=0..400 cargo test -p rpixi-render --test gpu random`, see the other random scenes.

use std::rc::Rc;

use rpixi_core::graphics::{BatchMode, DashLineShader, Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::{
    BlendMode, CaptureOptions, CapturedImage, ColorStop, FillStyle, Gradient, GradientKind,
    GradientOptions, LineCap, LineJoin, NodeId, NodeKind, Paint, Pattern, Renderer, SamplerStyle,
    ScaleMode, StrokeStyle, Texture, TextureDescriptor, TextureSpace, WrapMode,
};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_render::wgpu::Backends;

use crate::graphics::Play;
use crate::harness::{self, on_all_backends};
use crate::random::{Random, seeds};

const SIZE: u32 = 64;
const STEPS: usize = 8;

#[derive(Clone, Copy, Debug)]
enum Ink {
    Solid,
    /// Position in the list of images.
    Texture(usize, TextureSpace),
    /// Position in the list of gradients.
    Gradient(usize),
    /// Position in the list of images. All repeat, because that changes the image for everybody who shows it.
    Pattern(usize, TextureSpace, Matrix),
}

#[derive(Clone, Copy, Debug)]
enum Outline {
    Rect,
    Circle,
    Star,
    Line,
}

#[derive(Clone, Copy, Debug)]
struct Line {
    width: f32,
    alignment: f32,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f32,
    pixel_line: bool,
}

#[derive(Clone, Debug)]
struct Shape {
    outline: Outline,
    area: [f32; 4],
    color: [f32; 3],
    alpha: f32,
    ink: Ink,
    /// Without one, the shape is filled.
    stroke: Option<Line>,
    has_hole: bool,
}

/// What a context contains.
#[derive(Clone, Debug)]
struct Content {
    shapes: Vec<Shape>,
    mode: BatchMode,
    dash: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    /// Position in the list of contexts.
    Graphics(usize),
    Smooth(usize),
    Sprite(usize),
}

#[derive(Clone, Copy, Debug)]
struct Look {
    transform: Matrix,
    tint: [u8; 3],
    alpha: f32,
    blend: BlendMode,
    is_visible: bool,
}

#[derive(Clone, Debug)]
struct Item {
    kind: Kind,
    /// Position in the list of containers.
    parent: usize,
    look: Look,
}

#[derive(Clone, Debug)]
struct Group {
    is_render_group: bool,
    look: Look,
}

#[derive(Clone, Debug)]
struct Image {
    side: u32,
    pixels: Vec<u8>,
    exists: bool,
}

/// Everything from which the scene can be made again.
#[derive(Clone, Debug, Default)]
struct Model {
    images: Vec<Image>,
    contexts: Vec<Content>,
    /// All are children of the root, in this order.
    groups: Vec<Group>,
    /// In the order of drawing within their parents.
    items: Vec<Item>,
}

/// The parts of a scene in the order of the model.
struct Parts {
    textures: Vec<Texture>,
    contexts: Vec<GraphicsContext>,
    groups: Vec<NodeId>,
    items: Vec<NodeId>,
}

fn random_look(random: &mut Random) -> Look {
    let [x, y] = [(); 2].map(|()| random.below(40) as f32);
    let transform = match random.below(7) {
        // Hardly anything is left, and a small part of everything.
        0 => {
            let scale = random.pick(&[0.0, 0.02, 0.2]);
            Matrix::new(scale, 0.0, 0.0, -scale, x, y)
        }
        1 => {
            let scale = random.pick(&[-30.0, 9.0, 200.0]);
            Matrix::new(scale, 0.0, 0.5, scale.abs(), -x * scale, -y * scale.abs())
        }
        2 => Matrix::new(0.5, 0.3, -0.3, 0.5, x + 8.5, y),
        3 => Matrix::new(-1.0, 0.0, 0.0, 1.5, x + 20.0, y),
        4 => Matrix::new(2.0, 0.0, 0.0, 2.0, x, y),
        _ => Matrix::new(1.0, 0.0, 0.0, 1.0, x, y),
    };
    Look {
        transform,
        tint: [(); 3].map(|()| random.pick(&[255, 255, 128])),
        alpha: random.pick(&[1.0, 1.0, 0.5]),
        blend: random.pick(&[
            BlendMode::Inherit,
            BlendMode::Inherit,
            BlendMode::Inherit,
            BlendMode::Add,
            BlendMode::Multiply,
            BlendMode::Erase,
        ]),
        is_visible: random.chance(85),
    }
}

fn random_shape(random: &mut Random, images: usize, gradients: usize) -> Shape {
    let space = random.pick(&[TextureSpace::Local, TextureSpace::Global]);
    let outlines = [Outline::Rect, Outline::Circle, Outline::Star, Outline::Line];
    let outline = random.pick(&outlines);
    let is_stroke = matches!(outline, Outline::Line) || random.chance(35);
    Shape {
        outline,
        area: [0, 0, 4, 4].map(|least| (least + random.below(20)) as f32),
        color: [(); 3].map(|()| random.pick(&[1.0, 0.5, 0.0])),
        alpha: random.pick(&[1.0, 1.0, 0.5]),
        ink: match random.below(6) {
            5 => {
                let transform = random.pick(&[
                    Matrix::IDENTITY,
                    Matrix::new(0.5, 0.5, -0.5, 0.5, 3.0, 0.0),
                    Matrix::new(-2.0, 0.0, 0.0, 1.0, 0.0, 1.0),
                ]);
                Ink::Pattern(random.below(images), space, transform)
            }
            0 | 1 => Ink::Texture(random.below(images), space),
            2 => Ink::Gradient(random.below(gradients)),
            _ => Ink::Solid,
        },
        stroke: is_stroke.then(|| Line {
            width: random.pick(&[1.0, 3.0, 6.0]),
            alignment: random.pick(&[0.5, 0.5, 0.0, 1.0]),
            cap: random.pick(&[LineCap::Butt, LineCap::Round, LineCap::Square]),
            join: random.pick(&[LineJoin::Miter, LineJoin::Round, LineJoin::Bevel]),
            miter_limit: random.pick(&[10.0, 1.0]),
            pixel_line: random.chance(25),
        }),
        has_hole: !is_stroke && random.chance(15),
    }
}

fn random_content(random: &mut Random, images: usize, gradients: usize) -> Content {
    // Enough to be large, sometimes.
    let count = random.pick(&[0, 1, 1, 2, 3, 8]);
    Content {
        shapes: (0..count)
            .map(|_| random_shape(random, images, gradients))
            .collect(),
        mode: random_mode(random),
        dash: random_dash(random),
    }
}

fn random_mode(random: &mut Random) -> BatchMode {
    let modes = [BatchMode::Auto, BatchMode::Batch, BatchMode::NoBatch];
    random.pick(&modes)
}

fn random_dash(random: &mut Random) -> Option<[f32; 2]> {
    random.chance(20).then(|| [random.pick(&[1.0, 4.0]), 2.0])
}

fn random_image(random: &mut Random, side: u32) -> Image {
    let pixels = (0..side * side).flat_map(|_| {
        let alpha = random.pick(&[0, 128, 255, 255, 255]);
        [random.below(256) as u8, 0, random.below(256) as u8, alpha]
    });
    Image {
        side,
        pixels: pixels.collect(),
        exists: true,
    }
}

fn gradients() -> Vec<Rc<Gradient>> {
    let kinds = [
        GradientKind::Linear {
            start: Point::ZERO,
            end: Point::new(1.0, 1.0),
        },
        GradientKind::Radial {
            center: Point::new(0.5, 0.5),
            inner_radius: 0.0,
            outer_center: Point::new(0.5, 0.5),
            outer_radius: 0.5,
            scale: 1.0,
            rotation: 0.0,
        },
    ];
    let stops = [(0.0, [1.0, 0.0, 0.0, 1.0]), (1.0, [0.0, 1.0, 1.0, 0.5])];
    let stops = stops.map(|(offset, color)| ColorStop { offset, color });
    let new = |kind| Gradient::new(kind, stops.to_vec(), GradientOptions::default());
    kinds.map(|kind| Rc::new(new(kind))).into()
}

fn draw_shape(
    context: &GraphicsContext,
    shape: &Shape,
    textures: &[Texture],
    gradients: &[Rc<Gradient>],
) {
    let [x, y, width, height] = shape.area;
    let (right, bottom, radius) = (x + width, y + height, width / 2.0);
    match shape.outline {
        Outline::Rect => context.rect(x, y, width, height),
        Outline::Circle => context.circle(x, y, radius),
        Outline::Star => context.star(x, y, 5, width, radius, 0.0),
        Outline::Line => {
            context.move_to(x, y).line_to(right, y);
            context.line_to(x, bottom).line_to(right, bottom)
        }
    };
    let fill = FillStyle {
        color: shape.color,
        alpha: shape.alpha,
        paint: match shape.ink {
            Ink::Solid => Paint::Solid,
            Ink::Texture(index, space) => Paint::Texture {
                texture: textures[index].clone(),
                matrix: None,
                space,
            },
            Ink::Gradient(index) => Paint::Gradient(gradients[index].clone()),
            Ink::Pattern(index, space, transform) => Paint::Pattern(Rc::new(Pattern {
                transform,
                space,
                ..Pattern::new(textures[index].clone())
            })),
        },
    };
    if let Some(line) = shape.stroke {
        context.stroke(StrokeStyle {
            fill,
            width: line.width,
            alignment: line.alignment,
            cap: line.cap,
            join: line.join,
            miter_limit: line.miter_limit,
            pixel_line: line.pixel_line,
        });
    } else {
        context.fill(fill);
    }
    if shape.has_hole {
        context.circle(x, y, radius / 2.0).cut();
    }
}

fn new_context(
    content: &Content,
    textures: &[Texture],
    gradients: &[Rc<Gradient>],
) -> GraphicsContext {
    let context = GraphicsContext::new();
    for shape in &content.shapes {
        draw_shape(&context, shape, textures, gradients);
    }
    context.set_batch_mode(content.mode);
    context.set_dash_line(new_dash(content.dash).as_ref());
    context
}

fn new_dash(dash: Option<[f32; 2]>) -> Option<DashLineShader> {
    dash.map(|[dash, gap]| DashLineShader::new(dash, gap))
}

fn set_look(scene: &mut Scene, node: NodeId, look: &Look) {
    scene.set_transform(node, look.transform).unwrap();
    scene.set_tint(node, look.tint).unwrap();
    scene.set_alpha(node, look.alpha).unwrap();
    scene.set_blend(node, look.blend).unwrap();
    scene.set_visible(node, look.is_visible).unwrap();
}

impl Parts {
    fn new(play: &mut Play) -> Self {
        // Something for the blend modes to work on.
        let back = Graphics::new();
        back.rect(4.0, 4.0, 48.0, 48.0).fill(0x3060c0);
        play.add(back);
        Self {
            textures: Vec::new(),
            contexts: Vec::new(),
            groups: Vec::new(),
            items: Vec::new(),
        }
    }

    fn add_image(&mut self, play: &mut Play, image: &Image) {
        let descriptor = TextureDescriptor {
            // As in PixiJS, graphics make the images that they show repeat, for good.
            style: SamplerStyle::new(WrapMode::Repeat, ScaleMode::Nearest),
            ..TextureDescriptor::new(image.side, image.side)
        };
        let textures = &mut play.scene.textures;
        let source = textures.create(descriptor, image.pixels.clone()).unwrap();
        if !image.exists {
            textures.destroy(source);
        }
        self.textures.push(source.into());
    }

    fn add_group(&mut self, play: &mut Play, group: &Group) {
        let node = play.scene.create(NodeKind::Container);
        play.scene.add_child(play.root, node).unwrap();
        let is_render_group = group.is_render_group;
        play.scene.set_render_group(node, is_render_group).unwrap();
        set_look(&mut play.scene, node, &group.look);
        self.groups.push(node);
    }

    fn add_item(&mut self, play: &mut Play, item: &Item) {
        let node = match item.kind {
            Kind::Graphics(index) => {
                let context = self.contexts[index].clone();
                play.scene.create(Graphics::from_context(context))
            }
            Kind::Smooth(index) => {
                let context = self.contexts[index].clone();
                play.scene
                    .create_view(SmoothGraphics::from_context(context))
            }
            Kind::Sprite(index) => play.scene.create(Sprite::new(self.textures[index].clone())),
        };
        play.scene
            .add_child(self.groups[item.parent], node)
            .unwrap();
        set_look(&mut play.scene, node, &item.look);
        self.items.push(node);
    }

    /// Makes everything from scratch.
    fn build(play: &mut Play, model: &Model, gradients: &[Rc<Gradient>]) {
        let mut parts = Self::new(play);
        for image in &model.images {
            parts.add_image(play, image);
        }
        for content in &model.contexts {
            let context = new_context(content, &parts.textures, gradients);
            parts.contexts.push(context);
        }
        for group in &model.groups {
            parts.add_group(play, group);
        }
        for item in &model.items {
            parts.add_item(play, item);
        }
    }
}

struct Run {
    trace: Vec<String>,
    random: Random,
    model: Model,
    gradients: Vec<Rc<Gradient>>,
    play: Play,
    parts: Parts,
}

impl Run {
    fn add_image(&mut self) {
        let side = self.random.pick(&[1, 2, 5]);
        let image = random_image(&mut self.random, side);
        self.parts.add_image(&mut self.play, &image);
        self.model.images.push(image);
    }

    fn random_content(&mut self) -> Content {
        let (images, gradients) = (self.model.images.len(), self.gradients.len());
        random_content(&mut self.random, images, gradients)
    }

    fn add_context(&mut self) {
        let content = self.random_content();
        let context = new_context(&content, &self.parts.textures, &self.gradients);
        self.parts.contexts.push(context);
        self.model.contexts.push(content);
    }

    fn add_group(&mut self) {
        let group = Group {
            is_render_group: self.random.chance(40),
            look: random_look(&mut self.random),
        };
        self.parts.add_group(&mut self.play, &group);
        self.model.groups.push(group);
    }

    fn add_item(&mut self) {
        let random = &mut self.random;
        let context = random.below(self.model.contexts.len());
        let item = Item {
            kind: match random.below(5) {
                0 => Kind::Sprite(random.below(self.model.images.len())),
                1 | 2 => Kind::Smooth(context),
                _ => Kind::Graphics(context),
            },
            parent: random.below(self.model.groups.len()),
            look: random_look(random),
        };
        self.trace.push(format!("add {item:?}"));
        self.parts.add_item(&mut self.play, &item);
        self.model.items.push(item);
    }

    fn change_context(&mut self) {
        let index = self.random.below(self.model.contexts.len());
        let context = &self.parts.contexts[index];
        let random = &mut self.random;
        let content = &mut self.model.contexts[index];
        match random.below(6) {
            0 | 1 => {
                let (images, gradients) = (self.model.images.len(), self.gradients.len());
                let shape = random_shape(random, images, gradients);
                draw_shape(context, &shape, &self.parts.textures, &self.gradients);
                self.trace.push(format!("draw {index} {shape:?}"));
                content.shapes.push(shape);
            }
            2 => {
                self.trace.push(format!("clear {index}"));
                context.clear();
                content.shapes.clear();
            }
            3 => {
                content.mode = random_mode(random);
                self.trace.push(format!("mode {index} {:?}", content.mode));
                context.set_batch_mode(content.mode);
            }
            4 => {
                content.dash = random_dash(random);
                self.trace.push(format!("dash {index} {:?}", content.dash));
                match (context.dash_line(), content.dash) {
                    // The same object with other lengths.
                    (Some(line), Some([dash, gap])) if random.chance(50) => {
                        line.set_dash(dash);
                        line.set_gap(gap);
                    }
                    (_, dash) => _ = context.set_dash_line(new_dash(dash).as_ref()),
                }
            }
            _ => self.replace_context(index),
        }
    }

    /// Nobody uses the old one afterwards.
    fn replace_context(&mut self, index: usize) {
        let content = self.random_content();
        let context = new_context(&content, &self.parts.textures, &self.gradients);
        for (item, node) in self.model.items.iter().zip(&self.parts.items) {
            let (scene, context) = (&mut self.play.scene, context.clone());
            match item.kind {
                Kind::Graphics(shown) if shown == index => {
                    let view = scene.view_mut::<Graphics>(*node);
                    view.unwrap().set_context(context);
                }
                Kind::Smooth(shown) if shown == index => {
                    let view = scene.view_mut::<SmoothGraphics>(*node);
                    view.unwrap().set_context(context);
                }
                _ => {}
            }
        }
        self.trace.push(format!("replace {index} {content:?}"));
        self.parts.contexts[index] = context;
        self.model.contexts[index] = content;
    }

    fn change_item(&mut self) {
        let index = self.random.below(self.model.items.len());
        let node = self.parts.items[index];
        let (random, scene) = (&mut self.random, &mut self.play.scene);
        match random.below(8) {
            // Also changes the order.
            0 => {
                self.trace.push(format!("put item {index} on top"));
                let mut item = self.model.items.remove(index);
                self.parts.items.remove(index);
                item.parent = random.below(self.model.groups.len());
                let parent = self.parts.groups[item.parent];
                scene.detach(node).unwrap();
                scene.add_child(parent, node).unwrap();
                self.model.items.push(item);
                self.parts.items.push(node);
            }
            1 if self.model.items.len() > 4 => {
                self.trace.push(format!("destroy item {index}"));
                self.model.items.remove(index);
                self.parts.items.remove(index);
                scene.destroy(node).unwrap();
            }
            1 | 2 => self.add_item(),
            _ => {
                let look = random_look(random);
                self.trace.push(format!("item {index} {look:?}"));
                set_look(scene, node, &look);
                self.model.items[index].look = look;
            }
        }
    }

    fn change_group(&mut self) {
        let index = self.random.below(self.model.groups.len());
        let (group, node) = (&mut self.model.groups[index], self.parts.groups[index]);
        let scene = &mut self.play.scene;
        if self.random.chance(30) {
            group.is_render_group ^= true;
            let is_render_group = group.is_render_group;
            self.trace
                .push(format!("render group {index} {is_render_group}"));
            scene.set_render_group(node, is_render_group).unwrap();
        } else {
            group.look = random_look(&mut self.random);
            self.trace.push(format!("group {index} {:?}", group.look));
            set_look(scene, node, &group.look);
        }
    }

    fn change_image(&mut self) {
        let index = self.random.below(self.model.images.len());
        let source = self.parts.textures[index].source();
        let textures = &mut self.play.scene.textures;
        let image = &mut self.model.images[index];
        let action = self.random.below(6);
        self.trace.push(format!("image {index}: {action}"));
        match action {
            0 => {
                image.exists = false;
                textures.destroy(source);
            }
            1 => self.add_image(),
            2 if image.exists => textures.unload(source).unwrap(),
            _ if image.exists => {
                // Another size also changes the coordinates.
                let side = self.random.pick(&[image.side, 1, 3]);
                *image = random_image(&mut self.random, side);
                let pixels = image.pixels.clone();
                textures.replace(source, side, side, pixels).unwrap();
            }
            _ => {}
        }
    }

    fn change(&mut self) {
        for _ in 0..self.random.pick(&[0, 1, 1, 3, 12]) {
            match self.random.below(10) {
                0..4 => self.change_context(),
                4..8 => self.change_item(),
                8 => self.change_group(),
                _ => self.change_image(),
            }
        }
    }
}

/// Position and colors of the pixels.
fn differences(a: &CapturedImage, b: &CapturedImage) -> Vec<String> {
    let [a, b] = [a, b].map(|image| image.pixels.as_chunks::<4>().0);
    let pixels = a.iter().zip(b).enumerate().filter(|(_, (a, b))| a != b);
    let pixels = pixels.map(|(index, (a, b))| {
        let (x, y) = (index % SIZE as usize, index / SIZE as usize);
        format!("{x}, {y}: {a:?} {b:?}")
    });
    pixels.take(20).collect()
}

async fn changed_graphics_look_like_new_ones(backends: Backends) {
    #[cfg(target_arch = "wasm32")]
    let range = option_env!("RPIXI_SEEDS").map(str::to_owned);
    #[cfg(not(target_arch = "wasm32"))]
    let range = std::env::var("RPIXI_SEEDS").ok();
    for seed in seeds(range.as_deref().or(Some("0..3"))) {
        let mut play = Play::new(backends).await;
        let mut run = Run {
            trace: Vec::new(),
            random: Random::new(seed),
            model: Model::default(),
            gradients: gradients(),
            parts: Parts::new(&mut play),
            play,
        };
        (0..4).for_each(|_| run.add_image());
        (0..5).for_each(|_| run.add_context());
        (0..3).for_each(|_| run.add_group());
        (0..12).for_each(|_| run.add_item());
        for step in 0..STEPS {
            if step > 0 {
                run.trace.push(format!("step {step}"));
                run.change();
            }
            let mut new = Play::new(backends).await;
            Parts::build(&mut new, &run.model, &run.gradients);
            for antialias in [false, true] {
                let options = CaptureOptions {
                    antialias,
                    ..harness::image(SIZE, SIZE)
                };
                let actual = run.play.capture_with(&options).await;
                let again = run.play.capture_with(&options).await;
                let case = format!("seed {seed}, step {step}, antialias {antialias}");
                let stats = *run.play.renderer.stats();
                assert!(actual.pixels == again.pixels, "{case}: drawn again");
                assert_eq!((stats.triangulations, stats.uploaded_bytes), (0, 0));
                let expected = new.capture_with(&options).await;
                assert!(
                    actual.pixels == expected.pixels,
                    "{case}: {:?}\n{}\n{:?}",
                    differences(&actual, &expected),
                    run.trace.join("\n"),
                    run.model
                );
                let new_stats = new.renderer.stats();
                assert_eq!(stats.draw_calls, new_stats.draw_calls, "{case}");
            }
            new.renderer.destroy();
        }
        run.play.renderer.destroy();
    }
}

on_all_backends!(changed_graphics_look_like_new_ones);

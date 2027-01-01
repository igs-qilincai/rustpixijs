//! Random scenes with masks of all kinds that change from frame to frame, compared with a simple model that computes
//! every pixel for itself. All edges are between pixels, so antialiasing makes no difference.
//!
//! More seeds: `RPIXI_SEEDS=0..400`, as for `random`.

use std::f32::consts::FRAC_PI_2;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    BlendMode, CacheOptions, CaptureOptions, CapturedImage, Mask, MaskChannel, MaskMethod, NodeId,
    NodeKind, Renderer, TextureDescriptor, TextureId,
};
use rpixi_core::scene::{RenderLayer, Sprite};
use rpixi_render::filter::AlphaFilter;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::random::{Random, replace_device};
use crate::scenes::all_seeds;
use crate::world::World;

const SIZE: u32 = 32;
const STEPS: usize = 12;
const ROOT: usize = 0;
/// Every step of the renderer rounds to 8 bits.
const TOLERANCE: u8 = 4;

type Pixel = [f32; 4];

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Container,
    /// Rectangles in one color.
    Shapes(Vec<[i32; 4]>, u32),
    /// Shows one of the pictures.
    Sprite(usize),
    /// The items it draws.
    Layer(Vec<usize>),
}

#[derive(Clone, Copy, Debug)]
struct MaskedBy {
    item: usize,
    inverse: bool,
    channel: MaskChannel,
    method: Option<MaskMethod>,
}

#[derive(Clone, Debug)]
struct Item {
    node: NodeId,
    kind: Kind,
    parent: usize,
    children: Vec<usize>,
    position: [i32; 2],
    /// How many quarters of a turn.
    turns: usize,
    visible: bool,
    blend: BlendMode,
    mask: Option<MaskedBy>,
    /// The layer that draws it.
    layer: Option<usize>,
    /// Half transparent because of a filter.
    filtered: bool,
    is_group: bool,
    cached: bool,
}

struct Picture {
    id: TextureId,
    side: usize,
    pixels: Vec<[u8; 4]>,
}

struct Play {
    world: World,
    random: Random,
    items: Vec<Item>,
    /// The items that were not destroyed.
    present: Vec<usize>,
    pictures: Vec<Picture>,
    /// Nodes of layers in a cache can be outside of it, which cuts them off.
    has_layers: bool,
    targets: [TextureId; 2],
    trace: Vec<String>,
}

fn over(below: &mut Pixel, above: Pixel) {
    for (below, channel) in below.iter_mut().zip(above) {
        *below = channel + *below * (1.0 - above[3]);
    }
}

/// What a mask does at one pixel.
enum Share {
    All,
    Nothing,
    Part(f32),
}

impl Play {
    async fn new(backend: Backends, seed: u32) -> Self {
        let mut world = World::new(backend).await;
        let root = world.root;
        let mut random = Random::new(seed);
        let mut pictures = Vec::new();
        for side in [4, 8, 12] {
            let pixels: Vec<_> = (0..side * side)
                .map(|_| {
                    let mut channel = || random.pick(&[0, 128, 255]);
                    [channel(), channel(), channel(), random.pick(&[255, 255, 0])]
                })
                .collect();
            let id = texture(&mut world.scene.textures, side as u32, &pixels);
            pictures.push(Picture { id, side, pixels });
        }
        let targets = [false, true].map(|antialias| {
            let descriptor = TextureDescriptor {
                antialias,
                ..TextureDescriptor::new(SIZE, SIZE)
            };
            world.scene.textures.create_target(descriptor).unwrap()
        });
        let has_layers = random.chance(50);
        let mut play = Self {
            world,
            random,
            items: Vec::new(),
            present: Vec::new(),
            pictures,
            has_layers,
            targets,
            trace: Vec::new(),
        };
        play.push(root, Kind::Container, ROOT);
        for _ in 0..12 {
            play.add();
        }
        play
    }

    fn push(&mut self, node: NodeId, kind: Kind, parent: usize) -> usize {
        self.items.push(Item {
            node,
            kind,
            parent,
            children: Vec::new(),
            position: [0; 2],
            turns: 0,
            visible: true,
            blend: BlendMode::Inherit,
            mask: None,
            layer: None,
            filtered: false,
            is_group: false,
            cached: false,
        });
        self.present.push(self.items.len() - 1);
        self.items.len() - 1
    }

    fn add(&mut self) {
        let random = &mut self.random;
        let kind = match random.below(if self.has_layers { 12 } else { 10 }) {
            0..4 => Kind::Container,
            4..7 => {
                let mut area = || {
                    let [x, y] = [(); 2].map(|()| random.below(12) as i32);
                    let [width, height] = [(); 2].map(|()| 1 + random.below(16) as i32);
                    [x, y, width, height]
                };
                let mut areas = vec![area()];
                if random.chance(40) {
                    let mut next = areas[0];
                    next[0] += next[2] + 1;
                    areas.push(next);
                }
                let color = random.pick(&[0xff_0000, 0x00_ff00, 0x80_40c0, 0xff_ffff]);
                Kind::Shapes(areas, color)
            }
            7..10 => Kind::Sprite(random.below(self.pictures.len())),
            _ => Kind::Layer(Vec::new()),
        };
        let new: NodeKind = match &kind {
            Kind::Container => NodeKind::Container,
            Kind::Shapes(areas, color) => {
                let graphics = Graphics::new();
                for area in areas {
                    let [x, y, width, height] = area.map(|length| length as f32);
                    graphics.rect(x, y, width, height).fill(*color);
                }
                graphics.into()
            }
            Kind::Sprite(picture) => Sprite::new(self.pictures[*picture].id).into(),
            Kind::Layer(_) => RenderLayer::new().into(),
        };
        let parents = self.parents();
        let parent = self.random.pick(&parents);
        let node = self.world.add(self.items[parent].node, new);
        let index = self.push(node, kind, parent);
        self.items[parent].children.push(index);
        self.note(format!(
            "add {index} in {parent}: {:?}",
            self.items[index].kind
        ));
        self.place(index);
    }

    fn parents(&self) -> Vec<usize> {
        let mut parents = self.present.clone();
        parents.retain(|index| self.takes_children(*index));
        parents
    }

    /// Layers cannot have children, and the model knows nothing about inherited blend modes.
    fn takes_children(&self, index: usize) -> bool {
        let item = &self.items[index];
        !matches!(item.kind, Kind::Layer(_)) && item.blend == BlendMode::Inherit
    }

    fn note(&mut self, change: String) {
        self.trace.push(change);
    }

    fn place(&mut self, index: usize) {
        let position = [(); 2].map(|()| self.random.below(16) as i32 - 4);
        let turns = self.random.pick(&[0, 0, 0, 1, 2, 3]);
        let item = &mut self.items[index];
        (item.position, item.turns) = (position, turns);
        let scene = &mut self.world.scene;
        let position = position.map(|length| length as f32);
        scene.set_position(item.node, position).unwrap();
        let angle = turns as f32 * FRAC_PI_2;
        scene.set_rotation(item.node, angle).unwrap();
        self.note(format!("place {index}: {position:?} {turns}"));
    }

    fn change(&mut self) {
        let index = self.random.pick(&self.present);
        let other = self.random.pick(&self.present);
        let node = self.items[index].node;
        let random = &mut self.random;
        let scene = &mut self.world.scene;
        let item = &mut self.items[index];
        let change = match random.below(20) {
            0 | 1 if self.present.len() < 18 => return self.add(),
            0..3 => return self.place(index),
            3 if index != ROOT => {
                item.visible = random.chance(60);
                scene.set_visible(node, item.visible).unwrap();
                format!("visible {index}: {}", item.visible)
            }
            4 => {
                let is_leaf = !matches!(item.kind, Kind::Container | Kind::Layer(_));
                let blend = random.pick(&[BlendMode::Inherit, BlendMode::Add]);
                // Nor does it know those of whole textures.
                if !is_leaf || !item.children.is_empty() || item.cached {
                    return;
                }
                item.blend = blend;
                scene.set_blend(node, blend).unwrap();
                format!("blend {index}: {blend:?}")
            }
            // As in PixiJS, layers have no effects.
            5 if !matches!(item.kind, Kind::Layer(_)) => {
                item.filtered = random.chance(60);
                let filter = item.filtered.then(|| AlphaFilter::new(0.5).filter());
                let result = format!("filter {index}: {}", item.filtered);
                self.world.filter(node, filter);
                result
            }
            6 => {
                item.is_group = random.chance(60);
                _ = scene.set_render_group(node, item.is_group);
                item.cached &= item.is_group;
                format!("group {index}: {}", item.is_group)
            }
            7 if index != ROOT && !self.has_layers && item.blend == BlendMode::Inherit => {
                item.cached = random.chance(60);
                item.is_group = item.cached;
                let cache = item.cached.then(CacheOptions::default);
                scene.set_cache(node, cache).unwrap();
                format!("cache {index}: {}", item.cached)
            }
            8 | 9 if index != ROOT => return self.adopt(index, other),
            10 if index != ROOT && item.children.is_empty() && self.present.len() > 4 => {
                return self.destroy(index);
            }
            11 if self.has_layers => return self.attach(index, other),
            _ => return self.mask(index, other),
        };
        self.note(change);
    }

    fn mask(&mut self, user: usize, item: usize) {
        if user == ROOT || matches!(self.items[user].kind, Kind::Layer(_)) {
            return;
        }
        let is_rectangle = self.is_rectangle(item);
        let random = &mut self.random;
        let methods = [
            None,
            None,
            Some(MaskMethod::Stencil),
            Some(MaskMethod::Alpha),
            is_rectangle.then_some(MaskMethod::Scissor),
        ];
        let mask = (!random.chance(20)).then(|| MaskedBy {
            item,
            inverse: random.chance(35),
            channel: random.pick(&[MaskChannel::Red, MaskChannel::Alpha]),
            method: random.pick(&methods),
        });
        let new = mask.map(|mask| Mask {
            node: self.items[mask.item].node,
            inverse: mask.inverse,
            channel: mask.channel,
            method: mask.method,
        });
        let result = self.world.scene.set_mask(self.items[user].node, new);
        if result.is_ok() {
            self.items[user].mask = mask;
        }
        self.note(format!("mask {user}: {mask:?} {result:?}"));
    }

    fn is_rectangle(&self, index: usize) -> bool {
        let item = &self.items[index];
        let is_single = matches!(&item.kind, Kind::Shapes(areas, _) if areas.len() == 1);
        is_single && item.children.is_empty() && item.mask.is_none()
    }

    fn unmask(&mut self, index: usize) {
        let item = &mut self.items[index];
        item.mask = None;
        self.world.scene.set_mask(item.node, None).unwrap();
    }

    fn adopt(&mut self, index: usize, parent: usize) {
        if !self.takes_children(parent) {
            return;
        }
        let [child, node] = [index, parent].map(|index| self.items[index].node);
        let result = self.world.scene.add_child(node, child);
        if result.is_ok() {
            let old = self.items[index].parent;
            if old != parent {
                // As in PixiJS, it is drawn at its own place again.
                self.leave(index);
            }
            self.items[old].children.retain(|child| *child != index);
            self.items[parent].children.push(index);
            self.items[index].parent = parent;
        }
        self.note(format!("adopt {index} in {parent}: {result:?}"));
    }

    fn attach(&mut self, index: usize, layer: usize) {
        let [node, other] = [index, layer].map(|index| self.items[index].node);
        let old = self.items[index].layer;
        let scene = &mut self.world.scene;
        if old.is_some() || !matches!(self.items[layer].kind, Kind::Layer(_)) {
            scene.detach_from_layer(node).unwrap();
            self.leave(index);
            return self.note(format!("detach {index}"));
        }
        let result = scene.attach_to_layer(other, node);
        if result.is_ok() {
            self.items[index].layer = Some(layer);
            if let Kind::Layer(drawn) = &mut self.items[layer].kind {
                drawn.push(index);
            }
        }
        self.note(format!("attach {index} to {layer}: {result:?}"));
    }

    fn leave(&mut self, index: usize) {
        if let Some(layer) = self.items[index].layer.take()
            && let Kind::Layer(drawn) = &mut self.items[layer].kind
        {
            drawn.retain(|item| *item != index);
        }
    }

    fn destroy(&mut self, index: usize) {
        if matches!(&self.items[index].kind, Kind::Layer(drawn) if !drawn.is_empty()) {
            return;
        }
        self.world.scene.destroy(self.items[index].node).unwrap();
        self.leave(index);
        let parent = self.items[index].parent;
        self.items[parent].children.retain(|child| *child != index);
        self.present.retain(|item| *item != index);
        for item in &mut self.items {
            item.mask = item.mask.filter(|mask| mask.item != index);
        }
        self.note(format!("destroy {index}"));
    }

    /// Caches keep what they show. As a mask, they would be as large as their texture. Of a mask that a sprite has which is
    /// an alpha mask itself, only the bounds count, as in PixiJS. Scissors only work with a single rectangle.
    fn settle(&mut self) {
        for index in self.present.clone() {
            let Some(mask) = self.items[index].mask else {
                continue;
            };
            if mask.method == Some(MaskMethod::Scissor) && !self.is_rectangle(mask.item) {
                self.unmask(index);
            } else if self.is_picture(&mask) {
                self.unmask(mask.item);
            }
        }
        let mut parts: Vec<_> = self.masks().collect();
        let mut next = 0;
        while let Some(&index) = parts.get(next) {
            parts.extend(&self.items[index].children);
            next += 1;
        }
        let scene = &mut self.world.scene;
        for &index in &self.present {
            let item = &mut self.items[index];
            if item.cached && parts.contains(&index) {
                (item.cached, item.is_group) = (false, false);
                scene.set_cache(item.node, None).unwrap();
            } else if item.cached {
                scene.update_cache(item.node).unwrap();
            }
        }
    }

    fn masks(&self) -> impl Iterator<Item = usize> {
        let items = self.present.iter().map(|index| &self.items[*index]);
        items.filter_map(|item| Some(item.mask?.item))
    }

    fn is_mask(&self, index: usize) -> bool {
        self.masks().any(|mask| mask == index)
    }

    /// Whether nothing around it is hidden.
    fn is_shown(&self, index: usize) -> bool {
        let item = &self.items[index];
        item.visible && (index == ROOT || self.is_shown(item.parent))
    }

    /// Where a place in the picture is for an item.
    fn local(&self, index: usize, place: [f32; 2]) -> [f32; 2] {
        let item = &self.items[index];
        let [x, y] = if index == ROOT {
            place
        } else {
            self.local(item.parent, place)
        };
        let (x, y) = (x - item.position[0] as f32, y - item.position[1] as f32);
        match item.turns {
            0 => [x, y],
            1 => [y, -x],
            2 => [-x, -y],
            _ => [-y, x],
        }
    }

    /// The color of its own content, or `None` outside of it.
    fn color(&self, index: usize, place: [f32; 2]) -> Option<Pixel> {
        let [x, y] = self.local(index, place);
        match &self.items[index].kind {
            Kind::Shapes(areas, color) => {
                let is_inside = |area: &[i32; 4]| {
                    let [left, top, width, height] = area.map(|length| length as f32);
                    x >= left && y >= top && x < left + width && y < top + height
                };
                let [_, r, g, b] = color.to_be_bytes().map(|value| f32::from(value) / 255.0);
                areas.iter().any(is_inside).then_some([r, g, b, 1.0])
            }
            Kind::Sprite(picture) => {
                let Picture { side, pixels, .. } = &self.pictures[*picture];
                let is_inside = |length: f32| length >= 0.0 && length < *side as f32;
                let at = (x as usize, y as usize);
                (is_inside(x) && is_inside(y)).then(|| {
                    let [r, g, b, a] = pixels[at.1 * side + at.0].map(|v| f32::from(v) / 255.0);
                    [r * a, g * a, b * a, a]
                })
            }
            Kind::Container | Kind::Layer(_) => None,
        }
    }

    /// What is drawn below an item at its own place, and by its layers.
    fn below(&self, index: usize) -> Vec<usize> {
        let item = &self.items[index];
        if let Kind::Layer(drawn) = &item.kind {
            let mut drawn = drawn.clone();
            drawn.retain(|item| !self.is_mask(*item) && self.is_shown(*item));
            return drawn;
        }
        let mut children = item.children.clone();
        children.retain(|child| {
            let item = &self.items[*child];
            let is_layer = matches!(item.kind, Kind::Layer(_));
            item.layer.is_none() && !self.is_mask(*child) && (item.visible || is_layer)
        });
        children
    }

    fn is_picture(&self, mask: &MaskedBy) -> bool {
        matches!(self.items[mask.item].kind, Kind::Sprite(_))
            && matches!(mask.method, None | Some(MaskMethod::Alpha))
    }

    /// Masks that are hidden or in a layer are not drawn. The pictures of sprites do not have to be.
    fn is_drawn_mask(&self, mask: &MaskedBy) -> bool {
        self.is_shown(mask.item) && self.items[mask.item].layer.is_none()
    }

    /// Hidden sprites have no bounds for PixiJS, and it leaves out such masks unless they are inverse.
    fn is_ignored(&self, mask: &MaskedBy) -> bool {
        self.is_picture(mask)
            && !self.is_shown(mask.item)
            && !self.items[mask.item].visible
            && !mask.inverse
    }

    fn share(&self, index: usize, place: [f32; 2]) -> Share {
        let Some(mask) = &self.items[index].mask else {
            return Share::All;
        };
        if self.is_ignored(mask) {
            return Share::All;
        }
        let drawn = if self.is_picture(mask) {
            self.color(mask.item, place).unwrap_or_default()
        } else if mask.method == Some(MaskMethod::Alpha) {
            let mut drawn = [0.0; 4];
            if self.is_drawn_mask(mask) {
                self.paint(mask.item, place, &mut drawn);
            }
            drawn
        } else {
            let covers = self.is_drawn_mask(mask) && self.covers(mask.item, place);
            return if covers == mask.inverse {
                Share::Nothing
            } else {
                Share::All
            };
        };
        let [red, .., alpha] = drawn;
        let share = match mask.channel {
            MaskChannel::Red => red * alpha,
            MaskChannel::Alpha => alpha,
        };
        Share::Part(if mask.inverse { 1.0 - share } else { share })
    }

    /// Whether the shape of an item is at a place, with everything below it.
    fn covers(&self, index: usize, place: [f32; 2]) -> bool {
        if let Some(mask) = &self.items[index].mask
            && !self.is_ignored(mask)
        {
            // Masks within stencil masks are shapes, whatever they are elsewhere.
            let covers = if self.is_picture(mask) {
                self.color(mask.item, place).is_some()
            } else {
                self.is_drawn_mask(mask) && self.covers(mask.item, place)
            };
            if covers == mask.inverse {
                return false;
            }
        }
        let mut below = self.below(index).into_iter();
        self.color(index, place).is_some() || below.any(|index| self.covers(index, place))
    }

    fn paint(&self, index: usize, place: [f32; 2], out: &mut Pixel) {
        let share = match self.share(index, place) {
            Share::Nothing => return,
            Share::All => None,
            Share::Part(share) => Some(share),
        };
        let item = &self.items[index];
        if share.is_none() && !item.filtered && !item.cached {
            return self.paint_content(index, place, false, out);
        }
        let mut layer = [0.0; 4];
        self.paint_content(index, place, true, &mut layer);
        let factor = share.unwrap_or(1.0) * if item.filtered { 0.5 } else { 1.0 };
        over(out, layer.map(|channel| channel * factor));
    }

    fn paint_content(&self, index: usize, place: [f32; 2], is_apart: bool, out: &mut Pixel) {
        if let Some(color) = self.color(index, place) {
            if self.items[index].blend == BlendMode::Add && !is_apart {
                for (below, channel) in out.iter_mut().zip(color) {
                    *below = (*below + channel).min(1.0);
                }
            } else {
                over(out, color);
            }
        }
        for child in self.below(index) {
            self.paint(child, place, out);
        }
    }

    /// The present state of an item and everything below it, one line for each.
    fn describe(&self, index: usize, depth: usize) -> String {
        let item = &self.items[index];
        let flags = [
            (!item.visible, "hidden"),
            (item.is_group, "group"),
            (item.cached, "cached"),
            (item.filtered, "filtered"),
            (item.blend != BlendMode::Inherit, "add"),
        ];
        let flags = flags.iter().filter(|(is_set, _)| *is_set);
        let flags: Vec<_> = flags.map(|(_, name)| *name).collect();
        let mut text = format!(
            "{}{index}: {:?} at {:?}, {} turns, {flags:?}, layer {:?}, {:?}\n",
            "  ".repeat(depth),
            item.kind,
            item.position,
            item.turns,
            item.layer,
            item.mask,
        );
        for child in &item.children {
            text += &self.describe(*child, depth + 1);
        }
        text
    }

    #[track_caller]
    fn check(&self, name: &str, shown: &CapturedImage) {
        for y in 0..SIZE {
            for x in 0..SIZE {
                let mut expected = [0.0; 4];
                self.paint(ROOT, [x as f32 + 0.5, y as f32 + 0.5], &mut expected);
                let [r, g, b, a] = expected;
                // Pictures have straight alpha.
                let straight = |channel: f32| if a > 0.0 { channel / a } else { 0.0 };
                let expected = [straight(r), straight(g), straight(b), a];
                let expected = expected.map(|channel| (channel * 255.0).round() as u8);
                let actual = pixel(shown, x, y);
                let tolerance = if a > 0.99 { TOLERANCE } else { TOLERANCE * 4 };
                let mut channels = actual.iter().zip(expected);
                let is_same = channels.all(|(a, b)| a.abs_diff(b) <= tolerance);
                let is_invisible = actual[3] <= TOLERANCE && expected[3] <= TOLERANCE;
                assert!(
                    is_same || is_invisible,
                    "{name}: {actual:?} instead of {expected:?} at {x}, {y}\n{}\n{}",
                    self.trace.join("\n"),
                    self.describe(ROOT, 0),
                );
            }
        }
    }

    async fn run(&mut self, name: &str, losses: bool) {
        let smooth = CaptureOptions {
            antialias: true,
            ..image(SIZE, SIZE)
        };
        for step in 0..STEPS {
            for _ in 0..1 + self.random.below(5) {
                self.change();
            }
            self.settle();
            self.note(format!("step {step}"));
            if losses && self.random.chance(50) {
                let moment = self.random.below(12);
                replace_device(&mut self.world, moment).await;
            }
            let name = format!("{name}, step {step}");
            let shown = self.world.capture(SIZE, SIZE).await;
            self.check(&name, &shown);
            let shown = self.world.capture_with(&smooth).await;
            self.check(&format!("{name}, antialiased"), &shown);
            for id in self.targets {
                if self.random.chance(50) {
                    self.world.render_to(id).unwrap();
                    let shown = self.world.read(id).await;
                    self.check(&format!("{name}, texture"), &shown);
                }
            }
        }
        assert_eq!(self.world.renderer.gpu().take_errors(), [""; 0]);
    }
}

async fn masks_show_what_they_should(backend: Backends) {
    for seed in all_seeds() {
        let mut play = Play::new(backend, seed).await;
        play.run(&format!("seed {seed}"), false).await;
        play.world.renderer.destroy();
    }
}

async fn masks_survive_losses(backend: Backends) {
    for seed in all_seeds() {
        let mut play = Play::new(backend, seed).await;
        play.run(&format!("seed {seed}"), true).await;
        play.world.renderer.destroy();
    }
}

on_all_backends!(masks_show_what_they_should, masks_survive_losses);

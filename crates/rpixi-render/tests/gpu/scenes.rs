//! Random scenes in which filters, blend modes, caches and masks come, change and go. What is drawn after many changes has to
//! be what a new renderer draws for a new scene of the same kind.
//!
//! More seeds: `RPIXI_SEEDS=0..400`, as for `random`.

use std::f32::consts::FRAC_PI_2;

use rpixi_core::interface::{
    BlendMode, CacheOptions, Effects, Filter, FilterAntialias, FilterResolution, Mask, MaskChannel,
    MaskMethod, NodeId, NodeKind, Renderer, TextureId,
};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_core::shapes::Rectangle;
use rpixi_render::filter::{AlphaFilter, BlurFilter, ColorMatrixFilter, NoiseFilter, blend_filter};
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::random::{Random, replace_device, seeds};
use crate::world::World;

const SIZE: u32 = 48;
const STEPS: usize = 12;
const ROOT: usize = 0;

#[derive(Clone)]
enum Program {
    Alpha(AlphaFilter),
    Hue(ColorMatrixFilter, f32),
    Blur(BlurFilter),
    Noise(NoiseFilter),
    Blend(BlendMode),
}

impl Program {
    fn random(random: &mut Random) -> Self {
        let program = match random.below(5) {
            0 => Self::Alpha(AlphaFilter::new(1.0)),
            1 => Self::Hue(ColorMatrixFilter::new(), 0.0),
            2 => Self::Blur(BlurFilter::new(2.0)),
            3 => Self::Noise(NoiseFilter::with_seed(0.5, 0.5)),
            _ => Self::Blend(random.pick(&[BlendMode::Difference, BlendMode::Overlay])),
        };
        program.change(random)
    }

    /// Other parameters for the same filter, without telling the scene.
    fn change(self, random: &mut Random) -> Self {
        let share = random.pick(&[0.25, 0.5, 0.75, 1.0]);
        match &self {
            Self::Alpha(filter) => filter.set_alpha(share),
            Self::Hue(filter, _) => {
                let degrees = share * 180.0;
                filter.hue(degrees, false);
                return Self::Hue(filter.clone(), degrees);
            }
            Self::Blur(filter) => filter.set_strength(share * 4.0),
            Self::Noise(filter) => filter.set_noise(share),
            Self::Blend(_) => {}
        }
        self
    }

    fn filter(&self) -> Filter {
        match self {
            Self::Alpha(filter) => filter.filter(),
            Self::Hue(filter, _) => filter.filter(),
            Self::Blur(filter) => filter.filter(),
            Self::Noise(filter) => filter.filter(),
            Self::Blend(mode) => blend_filter(*mode).unwrap(),
        }
    }

    /// The same again, without anything that the other one has.
    fn copy(&self) -> Self {
        match self {
            Self::Alpha(filter) => Self::Alpha(AlphaFilter::new(filter.alpha())),
            Self::Hue(_, degrees) => {
                let filter = ColorMatrixFilter::new();
                filter.hue(*degrees, false);
                Self::Hue(filter, *degrees)
            }
            Self::Blur(filter) => Self::Blur(BlurFilter::new(filter.strength_x())),
            Self::Noise(filter) => Self::Noise(NoiseFilter::with_seed(filter.noise(), 0.5)),
            Self::Blend(mode) => Self::Blend(*mode),
        }
    }
}

#[derive(Clone)]
struct Pass {
    program: Program,
    enabled: bool,
    padding: f32,
    resolution: FilterResolution,
    antialias: FilterAntialias,
    blend: BlendMode,
    blend_required: bool,
}

impl Pass {
    fn random(random: &mut Random) -> Self {
        use FilterResolution::{Fixed, Inherit};
        let antialias = [
            FilterAntialias::Off,
            FilterAntialias::On,
            FilterAntialias::Inherit,
        ];
        Self {
            program: Program::random(random),
            enabled: random.chance(85),
            padding: random.pick(&[0.0, 0.0, 3.0]),
            resolution: random.pick(&[Fixed(1.0), Fixed(2.0), Fixed(0.5), Inherit]),
            antialias: random.pick(&antialias),
            blend: random.pick(&[BlendMode::Normal, BlendMode::Normal, BlendMode::Add]),
            blend_required: random.chance(20),
        }
    }

    fn filter(&self, program: &Program) -> Filter {
        let filter = program.filter();
        Filter {
            enabled: self.enabled,
            padding: self.padding,
            resolution: self.resolution,
            antialias: self.antialias,
            blend: self.blend,
            blend_required: self.blend_required || filter.blend_required,
            ..filter
        }
    }
}

/// A node, with everything that is needed to make it again.
#[derive(Clone)]
struct Item {
    node: NodeId,
    parent: usize,
    children: Vec<usize>,
    /// Sprites show one of the textures.
    texture: Option<usize>,
    position: [f32; 2],
    rotation: f32,
    scale: f32,
    alpha: f32,
    tint: [u8; 3],
    visible: bool,
    blend: BlendMode,
    passes: Vec<Pass>,
    area: Option<Rectangle>,
    cache: Option<CacheOptions>,
    is_group: bool,
    mask: Option<MaskedBy>,
}

#[derive(Clone, Copy)]
struct MaskedBy {
    item: usize,
    inverse: bool,
    channel: MaskChannel,
    method: Option<MaskMethod>,
}

impl MaskedBy {
    const fn with(self, node: NodeId) -> Mask {
        Mask {
            node,
            inverse: self.inverse,
            channel: self.channel,
            method: self.method,
        }
    }
}

impl Item {
    const fn new(node: NodeId, parent: usize, texture: Option<usize>) -> Self {
        Self {
            node,
            parent,
            children: Vec::new(),
            texture,
            position: [0.0; 2],
            rotation: 0.0,
            scale: 1.0,
            alpha: 1.0,
            tint: [255; 3],
            visible: true,
            blend: BlendMode::Inherit,
            passes: Vec::new(),
            area: None,
            cache: None,
            is_group: false,
            mask: None,
        }
    }

    fn place(&self, scene: &mut Scene, node: NodeId) {
        scene.set_position(node, self.position).unwrap();
        scene.set_rotation(node, self.rotation).unwrap();
        scene.set_scale(node, [self.scale; 2]).unwrap();
    }

    fn color(&self, scene: &mut Scene, node: NodeId) {
        scene.set_alpha(node, self.alpha).unwrap();
        scene.set_tint(node, self.tint).unwrap();
        scene.set_visible(node, self.visible).unwrap();
    }

    fn effects(&self, is_copy: bool) -> Effects {
        let filters = self.passes.iter().map(|pass| {
            if is_copy {
                pass.filter(&pass.program.copy())
            } else {
                pass.filter(&pass.program)
            }
        });
        Effects {
            filters: (!self.passes.is_empty()).then(|| filters.collect()),
            filter_area: self.area,
            ..Effects::default()
        }
    }
}

fn create(scene: &mut Scene, textures: &[TextureId], texture: Option<usize>) -> NodeId {
    match texture {
        Some(index) => scene.create(Sprite::new(textures[index])),
        None => scene.create(NodeKind::Container),
    }
}

struct Play {
    world: World,
    textures: Vec<TextureId>,
    random: Random,
    /// The root is the first one. What is not in the tree any more stays here.
    items: Vec<Item>,
    /// Then all caches are drawn in every step, because their masks can be anywhere.
    has_masks: bool,
}

/// The same ones for each seed.
fn textures(scene: &mut Scene) -> Vec<TextureId> {
    let mut random = Random::new(0);
    let mut new = |side: u32| {
        let pixels: Vec<_> = (0..side * side)
            .map(|_| {
                let mut channel = || random.pick(&[0, 90, 200, 255]);
                [
                    channel(),
                    channel(),
                    channel(),
                    random.pick(&[255, 255, 120]),
                ]
            })
            .collect();
        texture(&mut scene.textures, side, &pixels)
    };
    vec![new(4), new(8), new(16), new(24)]
}

impl Play {
    async fn new(backend: Backends, seed: u32) -> Self {
        let mut world = World::new(backend).await;
        let textures = textures(&mut world.scene);
        let items = vec![Item::new(world.root, ROOT, None)];
        let random = Random::new(seed);
        Self {
            world,
            textures,
            random,
            items,
            has_masks: seed % 2 == 1,
        }
    }

    /// Starts from nothing with the same renderer.
    fn restart(&mut self, seed: u32) {
        self.remove(ROOT);
        let Self { world, .. } = self;
        world.scene.destroy(world.root).unwrap();
        world.root = world.scene.create(NodeKind::Container);
        world.resolution = 1.0;
        self.items = vec![Item::new(world.root, ROOT, None)];
        self.random = Random::new(seed);
        self.has_masks = seed % 2 == 1;
    }

    /// The items that are in the tree, with parents first.
    fn present(&self) -> Vec<usize> {
        let mut all = vec![ROOT];
        let mut next = 0;
        while let Some(&index) = all.get(next) {
            all.extend(&self.items[index].children);
            next += 1;
        }
        all
    }

    fn containers(&self) -> Vec<usize> {
        let mut all = self.present();
        all.retain(|index| self.items[*index].texture.is_none());
        all
    }

    /// Asks for new textures of all caches that show the item.
    fn renew(&mut self, mut index: usize) {
        loop {
            let item = &self.items[index];
            if item.cache.is_some() {
                self.world.scene.update_cache(item.node).unwrap();
            }
            if index == ROOT {
                return;
            }
            index = item.parent;
        }
    }

    /// The blend mode that a view inherits also counts within its own cache. Groups end that.
    fn renew_below(&mut self, index: usize) {
        self.renew(index);
        for child in self.items[index].children.clone() {
            self.renew_below(child);
        }
    }

    fn add(&mut self) {
        let parents = self.containers();
        let parent = self.random.pick(&parents);
        let texture = self.random.chance(70).then(|| self.random.below(4));
        let scene = &mut self.world.scene;
        let node = create(scene, &self.textures, texture);
        scene.add_child(self.items[parent].node, node).unwrap();
        let index = self.items.len();
        self.items.push(Item::new(node, parent, texture));
        self.items[parent].children.push(index);
        self.place(index);
        self.renew(parent);
    }

    /// Without its children, the root stays.
    fn remove(&mut self, index: usize) {
        for child in std::mem::take(&mut self.items[index].children) {
            self.world.scene.destroy(self.items[child].node).unwrap();
        }
        if index != ROOT {
            let parent = self.items[index].parent;
            self.items[parent].children.retain(|child| *child != index);
            self.world.scene.destroy(self.items[index].node).unwrap();
            self.renew(parent);
        }
    }

    fn adopt(&mut self, index: usize) {
        let parents = self.containers();
        let parent = self.random.pick(&parents);
        let mut above = parent;
        while above != ROOT && above != index {
            above = self.items[above].parent;
        }
        if index == ROOT || above == index {
            return;
        }
        let (parent_node, node) = (self.items[parent].node, self.items[index].node);
        // It can also be refused because of a mask.
        if self.world.scene.add_child(parent_node, node).is_err() {
            return;
        }
        let old = self.items[index].parent;
        self.items[old].children.retain(|child| *child != index);
        self.items[parent].children.push(index);
        self.items[index].parent = parent;
        self.renew(old);
        self.renew_below(index);
    }

    fn place(&mut self, index: usize) {
        let Self {
            world,
            random,
            items,
            ..
        } = self;
        let item = &mut items[index];
        item.position = [(); 2].map(|()| random.below(72) as f32 / 2.0 - 2.0);
        if item.texture.is_none() {
            item.position = item.position.map(|length| (length / 3.0).floor());
        }
        item.rotation = random.pick(&[0.0, 0.0, FRAC_PI_2, 0.3]);
        item.scale = random.pick(&[1.0, 1.0, 1.5, 0.5]);
        item.place(&mut world.scene, item.node);
    }

    fn change(&mut self) {
        let present = self.present();
        let index = self.random.pick(&present);
        let parent = self.items[index].parent;
        match self.random.below(20) {
            0..3 if present.len() < 20 => return self.add(),
            0..4 => return self.remove(index),
            4 => return self.adopt(index),
            5 => {
                self.world.resolution = self.random.pick(&[1.0, 2.0, 1.5]);
                // Filters within a cache know how large the whole frame is.
                return self.renew_below(ROOT);
            }
            6..8 => {
                self.place(index);
                return self.renew(parent);
            }
            _ => {}
        }
        let Self {
            world,
            random,
            items,
            textures,
            has_masks,
        } = self;
        if *has_masks && random.chance(25) {
            return self.mask(index, &present);
        }
        let item = &mut items[index];
        let (node, scene) = (item.node, &mut world.scene);
        let mut is_outside = false;
        match random.below(12) {
            0 | 1 => {
                item.alpha = random.pick(&[1.0, 0.5]);
                item.tint = random.pick(&[[255; 3], [255, 128, 0], [0, 255, 255]]);
                item.visible = index == ROOT || random.chance(90);
                item.color(scene, node);
                is_outside = true;
            }
            2 => {
                if let Some(view) = scene.view_mut::<Sprite>(node) {
                    let texture = random.below(4);
                    view.set_texture(textures[texture]);
                    item.texture = Some(texture);
                }
            }
            3 | 4 => {
                item.blend = random.pick(&[
                    BlendMode::Inherit,
                    BlendMode::Normal,
                    BlendMode::Add,
                    BlendMode::Difference,
                    BlendMode::HardLight,
                ]);
                scene.set_blend(node, item.blend).unwrap();
                return self.renew_below(index);
            }
            5 | 6 => {
                let count = random.pick(&[0, 1, 1, 2, 3]);
                item.passes = (0..count).map(|_| Pass::random(random)).collect();
                scene.set_effects(node, item.effects(false)).unwrap();
            }
            // The scene does not need to know.
            7 | 8 => {
                for pass in &mut item.passes {
                    pass.program = pass.program.clone().change(random);
                }
            }
            9 => {
                let area = Rectangle::new(2.0, 1.0, 20.0, 13.0);
                item.area = random.chance(50).then_some(area);
                scene.set_effects(node, item.effects(false)).unwrap();
            }
            10 if index != ROOT => {
                item.cache = random.chance(70).then(|| CacheOptions {
                    resolution: random.pick(&[None, Some(1.0), Some(2.0)]),
                    antialias: random.pick(&[None, Some(true), Some(false)]),
                    ..CacheOptions::default()
                });
                scene.set_cache(node, item.cache).unwrap();
                // Both begin and end together.
                item.is_group = item.cache.is_some();
                return self.renew_below(index);
            }
            _ => {
                item.is_group = !item.is_group;
                item.cache = item.cache.filter(|_| item.is_group);
                scene.set_render_group(node, item.is_group).unwrap();
                return self.renew_below(index);
            }
        }
        self.renew(if is_outside { parent } else { index });
    }

    fn mask(&mut self, index: usize, present: &[usize]) {
        let Self {
            world,
            random,
            items,
            ..
        } = self;
        let methods = [None, Some(MaskMethod::Stencil), Some(MaskMethod::Alpha)];
        let mask = random.chance(80).then(|| MaskedBy {
            item: random.pick(present),
            inverse: random.chance(30),
            channel: random.pick(&[MaskChannel::Red, MaskChannel::Alpha]),
            method: random.pick(&methods),
        });
        let new = mask.map(|mask| mask.with(items[mask.item].node));
        // Nodes cannot be masked by what contains them.
        if world.scene.set_mask(items[index].node, new).is_ok() {
            items[index].mask = mask;
        }
    }

    /// The same scene, as if it had always been like this.
    async fn rebuild(&self, backend: Backends) -> World {
        let mut world = World::new(backend).await;
        world.resolution = self.world.resolution;
        let textures = textures(&mut world.scene);
        let mut nodes = vec![world.root; self.items.len()];
        for index in self.present() {
            let (item, scene) = (&self.items[index], &mut world.scene);
            if index != ROOT {
                nodes[index] = create(scene, &textures, item.texture);
                scene.add_child(nodes[item.parent], nodes[index]).unwrap();
            }
            let node = nodes[index];
            item.place(scene, node);
            item.color(scene, node);
            scene.set_blend(node, item.blend).unwrap();
            scene.set_effects(node, item.effects(true)).unwrap();
            scene.set_render_group(node, item.is_group).unwrap();
            if item.cache.is_some() {
                scene.set_cache(node, item.cache).unwrap();
            }
        }
        let present = self.present();
        for &index in &present {
            // A mask that was destroyed does nothing.
            let mask = self.items[index].mask;
            if let Some(mask) = mask.filter(|mask| present.contains(&mask.item)) {
                let new = mask.with(nodes[mask.item]);
                world.scene.set_mask(nodes[index], Some(new)).unwrap();
            }
        }
        world
    }

    /// Returns the largest number of textures that were there at once. With `losses`, the device does not last.
    async fn run(&mut self, backend: Option<Backends>, losses: bool, name: &str) -> u32 {
        let mut most = 0;
        for _ in 0..8 {
            self.add();
        }
        for step in 0..STEPS {
            for _ in 0..self.random.below(8) {
                self.change();
            }
            if self.has_masks {
                for index in self.present() {
                    if self.items[index].cache.is_some() {
                        let node = self.items[index].node;
                        self.world.scene.update_cache(node).unwrap();
                    }
                }
            }
            if losses && self.random.chance(60) {
                let moment = self.random.below(12);
                replace_device(&mut self.world, moment).await;
            }
            let side = (SIZE as f32 * self.world.resolution) as u32;
            let shown = self.world.capture(side, side).await;
            most = most.max(self.world.renderer.stats().live_textures);
            let Some(backend) = backend else {
                continue;
            };
            let again = self.world.capture(side, side).await;
            assert!(
                shown.pixels == again.pixels,
                "{name}, step {step}: drawn again"
            );
            let mut new = self.rebuild(backend).await;
            let expected = new.capture(side, side).await;
            new.renderer.destroy();
            let pairs = shown.pixels.iter().zip(&expected.pixels);
            let different = pairs.clone().filter(|(a, b)| a != b).count();
            let most = pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert_eq!(different, 0, "{name}, step {step}: differs by up to {most}");
        }
        most
    }
}

pub fn all_seeds() -> std::ops::Range<u32> {
    #[cfg(target_arch = "wasm32")]
    return seeds(option_env!("RPIXI_SEEDS"));
    #[cfg(not(target_arch = "wasm32"))]
    seeds(std::env::var("RPIXI_SEEDS").ok().as_deref())
}

async fn changed_nodes_look_like_new_ones(backend: Backends) {
    for seed in all_seeds() {
        let mut play = Play::new(backend, seed).await;
        play.run(Some(backend), false, &format!("seed {seed}"))
            .await;
        play.world.renderer.destroy();
    }
}

/// The textures of filters and caches, and everything made for them, belong to one device.
async fn changed_nodes_survive_losses(backend: Backends) {
    for seed in all_seeds() {
        let mut play = Play::new(backend, seed).await;
        play.run(Some(backend), true, &format!("seed {seed}")).await;
        assert_eq!(play.world.renderer.gpu().take_errors(), [""; 0]);
        play.world.renderer.destroy();
    }
}

/// Everything that the same scenes need the second time is there already.
async fn pools_do_not_grow(backend: Backends) {
    let mut play = Play::new(backend, 0).await;
    let mut most = Vec::new();
    for _ in 0..3 {
        let mut peak = 0;
        for seed in all_seeds() {
            play.restart(seed);
            peak = peak.max(play.run(None, false, "").await);
        }
        most.push(peak);
    }
    assert!(most[0] > 10, "{most:?}");
    assert_eq!(most[1], most[2], "{most:?}");
}

on_all_backends!(
    changed_nodes_look_like_new_ones,
    changed_nodes_survive_losses,
    pools_do_not_grow
);

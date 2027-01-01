//! Changes sprites and their textures at random. They have to be drawn like in a new scene with the same content, and
//! where a simple model of PixiJS has them.
//!
//! More seeds: `RPIXI_SEEDS=0..20000 cargo test --release -p rpixi-core --test scene random`.

use rpixi_core::interface::testing::RecordingRenderer;
use rpixi_core::interface::{
    BlendMode, Mask, MaskMethod, NodeId, Texture, TextureDescriptor, TextureFrame, TextureId, View,
};
use rpixi_core::math::{GroupD8, Point};
use rpixi_core::scene::{RenderLayer, Sprite};
use rpixi_core::shapes::Rectangle;

use crate::random::{assert_same, copy, describe, seeds};
use crate::support::{Random, World, assert_near};

const FRAMES: usize = 20;

struct Source {
    id: TextureId,
    size: [u32; 2],
    resolution: f32,
    exists: bool,
}

/// A part of a source that sprites can show.
struct Image {
    source: usize,
    texture: Texture,
}

struct Shown {
    node: NodeId,
    /// Position in [`Run::images`].
    image: Option<usize>,
    /// The size that it keeps with another texture. Zero if there is none.
    wanted: [f32; 2],
    scale: [f32; 2],
}

struct Run {
    seed: u64,
    random: Random,
    world: World,
    sources: Vec<Source>,
    images: Vec<Image>,
    sprites: Vec<Shown>,
    /// The first one is the root.
    containers: Vec<NodeId>,
    layer: NodeId,
    renderer: RecordingRenderer,
    trace: Vec<String>,
}

impl Source {
    fn descriptor(&self) -> TextureDescriptor {
        let [width, height] = self.size;
        TextureDescriptor {
            resolution: self.resolution,
            ..TextureDescriptor::new(width, height)
        }
    }

    /// Stays the same when it is destroyed.
    fn area(&self) -> Rectangle {
        let [width, height] = self.size.map(|size| size as f32 / self.resolution);
        Rectangle::new(0.0, 0.0, width, height)
    }
}

fn random_frame(random: &mut Random) -> TextureFrame {
    let mut area = |place, size| {
        let [x, y] = [(); 2].map(|()| random.below(place) as f32);
        let [width, height] = [(); 2].map(|()| 1.0 + random.below(size) as f32);
        Rectangle::new(x, y, width, height)
    };
    let (frame, orig, trim) = (area(3, 5), area(1, 10), area(3, 4));
    let (has_frame, has_orig, has_trim) = (random.below(3), random.below(3), random.below(4));
    let rotations = [
        GroupD8::E,
        GroupD8::SE,
        GroupD8::S,
        GroupD8::W,
        GroupD8::N,
        GroupD8::MIRROR_VERTICAL,
        GroupD8::MAIN_DIAGONAL,
        GroupD8::MIRROR_HORIZONTAL,
    ];
    TextureFrame {
        frame: (has_frame > 0).then_some(frame),
        orig: (has_orig == 0).then_some(orig),
        trim: (has_orig == 0 && has_trim > 0).then_some(trim),
        rotate: if random.one_in(3) {
            random.pick(&rotations)
        } else {
            GroupD8::E
        },
    }
}

/// The scale for a size, as in PixiJS.
fn scale_for(wanted: f32, size: f32, scale: f32) -> f32 {
    let sign = if scale < 0.0 { -1.0 } else { 1.0 };
    if size == 0.0 {
        sign
    } else {
        wanted / size * sign
    }
}

impl Run {
    fn new(seed: u64) -> Self {
        let mut world = World::new();
        let [root, layer] = [world.container(), world.create(RenderLayer::new())];
        world.add(root, [layer]);
        let mut run = Self {
            seed,
            random: Random::new(seed),
            world,
            sources: Vec::new(),
            images: Vec::new(),
            sprites: Vec::new(),
            containers: vec![root],
            layer,
            renderer: RecordingRenderer::new(),
            trace: Vec::new(),
        };
        for _ in 0..4 {
            run.create_source();
        }
        for _ in 0..3 {
            let (node, parent) = (run.world.container(), run.random.pick(&run.containers));
            run.world.add(parent, [node]);
            run.containers.push(node);
        }
        for _ in 0..10 {
            run.create_sprite();
        }
        run
    }

    fn random_size(&mut self) -> [u32; 2] {
        [(); 2].map(|()| 1 + self.random.below(9) as u32)
    }

    /// Also creates images that show it.
    fn create_source(&mut self) {
        let mut source = Source {
            id: TextureId::default(),
            size: self.random_size(),
            resolution: self.random.pick(&[1.0, 1.0, 2.0]),
            exists: true,
        };
        let textures = &mut self.world.textures;
        source.id = textures.create_target(source.descriptor()).unwrap();
        for _ in 0..1 + self.random.below(2) {
            self.images.push(Image {
                source: self.sources.len(),
                texture: Texture::new(source.id, random_frame(&mut self.random)),
            });
        }
        self.sources.push(source);
    }

    fn create_sprite(&mut self) {
        let image = self.random_image();
        let texture = image.map(|image| self.images[image].texture.clone());
        let mut sprite = texture.map_or_else(Sprite::default, Sprite::new);
        sprite.set_anchor(self.random_anchor());
        let node = self.world.create(sprite);
        self.world.add(self.random.pick(&self.containers), [node]);
        self.sprites.push(Shown {
            node,
            image,
            wanted: [0.0; 2],
            scale: [1.0; 2],
        });
    }

    fn random_image(&mut self) -> Option<usize> {
        let image = self.random.below(self.images.len());
        (!self.random.one_in(10)).then_some(image)
    }

    fn random_anchor(&mut self) -> Point {
        let [x, y] = [(); 2].map(|()| self.random.pick(&[0.0, 0.25, 1.0]));
        Point::new(x, y)
    }

    fn random_node(&mut self) -> NodeId {
        if self.random.one_in(2) {
            self.random.pick(&self.containers)
        } else {
            self.sprites[self.random.below(self.sprites.len())].node
        }
    }

    /// The size without the scale, also if the source is destroyed.
    fn size(&self, image: Option<usize>) -> [f32; 2] {
        let Some(image) = image.map(|image| &self.images[image]) else {
            return [1.0; 2];
        };
        let TextureFrame { frame, orig, .. } = image.texture.frame();
        let size = orig.or(frame);
        let size = size.unwrap_or_else(|| self.sources[image.source].area());
        [size.width, size.height]
    }

    /// PixiJS fits the scale as soon as a sprite gets another texture, and the scene when somebody needs it. That makes
    /// a difference if the texture changes in between.
    fn fit_scales(&mut self) {
        let root = self.containers[0];
        let transform = self.world.transform(root);
        self.world.set_transform(root, transform).unwrap();
    }

    fn change(&mut self) {
        let index = self.random.below(self.sprites.len());
        let node = self.sprites[index].node;
        let container = self.random.pick(&self.containers);
        let action = self.random.below(25);
        let result = match action {
            0..7 => {
                let image = self.random_image();
                let size = self.size(image);
                let sprite = self.world.view_mut::<Sprite>(node).unwrap();
                match image {
                    Some(image) => sprite.set_texture(self.images[image].texture.clone()),
                    None => sprite.clear_texture(),
                }
                let shown = &mut self.sprites[index];
                if std::mem::replace(&mut shown.image, image) != image {
                    for (axis, scale) in shown.scale.iter_mut().enumerate() {
                        if shown.wanted[axis] != 0.0 {
                            *scale = scale_for(shown.wanted[axis], size[axis], *scale);
                        }
                    }
                }
                format!("{image:?}")
            }
            7 => {
                let anchor = self.random_anchor();
                let sprite = self.world.view_mut::<Sprite>(node).unwrap();
                sprite.set_anchor(anchor);
                format!("{anchor:?}")
            }
            8..11 => {
                let wanted = self.random.pick(&[0.0, 3.0, 5.5, 8.0, 20.0]);
                let axis = self.random.below(2);
                if axis == 0 {
                    self.world.set_width(node, wanted).unwrap();
                } else {
                    self.world.set_height(node, wanted).unwrap();
                }
                let size = self.size(self.sprites[index].image)[axis];
                let shown = &mut self.sprites[index];
                shown.wanted[axis] = wanted;
                shown.scale[axis] = scale_for(wanted, size, shown.scale[axis]);
                format!("{wanted} {axis}")
            }
            11 => {
                let scale = [self.random.pick(&[-1.0, 0.0, 1.0, 2.0]), 1.0];
                self.world.set_scale(node, scale).unwrap();
                self.sprites[index].scale = scale;
                format!("{scale:?}")
            }
            12 | 13 => {
                let moved = self.random.pick(&[node, container]);
                let [x, y] = [(); 2].map(|()| self.random.below(9) as f32);
                self.world.move_to(moved, x, y);
                format!("{moved:?} {x} {y}")
            }
            14 => {
                let rotation = self.random.below(4) as f32;
                self.world.set_rotation(node, rotation).unwrap();
                format!("{rotation}")
            }
            15 => {
                self.fit_scales();
                let (size, resolution) = (self.random_size(), self.random.pick(&[0.5, 1.0, 2.0]));
                let index = self.random.below(self.sources.len());
                let source = &mut self.sources[index];
                if source.exists {
                    (source.size, source.resolution) = (size, resolution);
                    let (id, textures) = (source.id, &mut self.world.textures);
                    textures.resize_target(id, size[0], size[1]).unwrap();
                    textures.set_resolution(id, resolution).unwrap();
                }
                format!("{index} {size:?} {resolution}")
            }
            16 => {
                let index = self.random.below(self.sources.len());
                let source = &mut self.sources[index];
                if std::mem::take(&mut source.exists) {
                    self.world.textures.destroy(source.id);
                }
                // This one can get its place in the library.
                self.create_source();
                format!("{index}")
            }
            17 | 18 => {
                self.fit_scales();
                let index = self.random.below(self.images.len());
                let frame = random_frame(&mut self.random);
                self.images[index].texture.set_frame(frame);
                format!("{index} {frame:?}")
            }
            19 if self.sprites.len() > 8 => {
                self.sprites.swap_remove(index);
                self.world.destroy(node).unwrap();
                String::new()
            }
            19 => {
                self.create_sprite();
                String::new()
            }
            20 => format!("{container:?} {:?}", self.world.add_child(container, node)),
            21 => {
                let (shown, tint) = (
                    !self.random.one_in(3),
                    self.random.pick(&[[255; 3], [9; 3]]),
                );
                let blend = self.random.pick(&[BlendMode::Inherit, BlendMode::Add]);
                match self.random.below(3) {
                    0 => {
                        let hidden = self.random.pick(&self.containers[1..]);
                        let hidden = self.random.pick(&[node, hidden]);
                        self.world.set_visible(hidden, shown).unwrap();
                    }
                    1 => self.world.set_tint(node, tint).unwrap(),
                    _ => self.world.set_blend(node, blend).unwrap(),
                }
                format!("{shown} {tint:?} {blend:?}")
            }
            22 => {
                let is_group = self.world.render_group(container).is_some();
                let result = self.world.set_render_group(container, !is_group);
                format!("{container:?} {is_group} {result:?}")
            }
            23 if self.world.layer_of(node).is_some() => {
                format!("{:?}", self.world.detach_from_layer(node))
            }
            23 => format!("{:?}", self.world.attach_to_layer(self.layer, node)),
            _ => {
                let user = self.random_node();
                let methods = [None, Some(MaskMethod::Alpha), Some(MaskMethod::Stencil)];
                let mask = Mask {
                    method: self.random.pick(&methods),
                    ..Mask::new(node)
                };
                let mask = (!self.random.one_in(3)).then_some(mask);
                format!("{user:?} {mask:?} {:?}", self.world.set_mask(user, mask))
            }
        };
        self.trace.push(format!("{action}: {node:?} {result}"));
    }

    /// Asks for something that the scene may remember.
    fn query(&mut self) {
        let node = self.random_node();
        self.trace.push(format!("query {node:?}"));
        self.world.global_bounds(node).unwrap();
        self.world.local_bounds(node).unwrap();
    }

    fn frame(&mut self) {
        for _ in 0..self.random.pick(&[0, 1, 2, 4, 8, 20]) {
            self.change();
            if self.random.one_in(6) {
                self.query();
            }
        }
        self.trace.push("frame".into());
        let sprites = self.sprites.iter().map(|sprite| sprite.node);
        let containers = self.containers.iter().copied();
        let nodes: Vec<_> = containers.chain([self.layer]).chain(sprites).collect();
        let (mut new, mut textures) = (World::new(), Vec::new());
        for source in &self.sources {
            let id = new.textures.create_target(source.descriptor()).unwrap();
            textures.push(id);
        }
        let copies = copy(&self.world, &nodes, &mut new, |new, node| {
            let old = self.world.view::<Sprite>(node).unwrap();
            let shown = self.sprites.iter().find(|shown| shown.node == node);
            let image = shown.unwrap().image.map(|image| &self.images[image]);
            let texture =
                image.map(|image| Texture::new(textures[image.source], image.texture.frame()));
            let mut sprite = texture.map_or_else(Sprite::default, Sprite::new);
            sprite.set_anchor(old.anchor());
            new.create(sprite)
        });
        for (source, id) in self.sources.iter().zip(&textures) {
            if !source.exists {
                new.textures.destroy(*id);
            }
        }

        let root = self.containers[0];
        self.world.frame(root);
        new.frame(copies[0]);
        let own: Vec<_> = self.sources.iter().map(|source| source.id).collect();
        let actual = describe(&mut self.world, &nodes, &own);
        assert_same(&actual, &describe(&mut new, &copies, &textures));
        // This one finds out itself whether all changes were listed. It misses some frames.
        if !self.random.one_in(4) {
            self.world.draw(&mut self.renderer);
        }
        self.check_quads();
        for (node, copy) in nodes.into_iter().zip(copies) {
            for is_global in [false, true] {
                let bounds = |world: &mut World, node| {
                    let bounds = if is_global {
                        world.global_bounds(node)
                    } else {
                        world.local_bounds(node)
                    };
                    bounds.unwrap().rectangle()
                };
                let [a, b] = [bounds(&mut self.world, node), bounds(&mut new, copy)];
                assert_near([a.x, a.y], [b.x, b.y]);
                assert_near([a.width, a.height], [b.width, b.height]);
            }
        }
        for shown in &self.sprites {
            let scale = self.world.scale(shown.node);
            assert_near(scale, shown.scale);
            let [width, height] = self.size(shown.image);
            let size = ((width * scale.x).abs(), (height * scale.y).abs());
            assert_near(self.world.size(shown.node).unwrap(), size);
            // Bounds do not end where the trimmed picture does.
            let sprite = self.world.view::<Sprite>(shown.node).unwrap();
            let (area, anchor) = (sprite.bounds().rectangle(), sprite.anchor());
            assert_near([area.x, area.y], [-anchor.x * width, -anchor.y * height]);
            assert_near([area.width, area.height], [width, height]);
        }
    }

    /// Compares every quad with its place in PixiJS.
    fn check_quads(&mut self) {
        for element in self.world.record().elements() {
            let shown = self.sprites.iter().find(|shown| shown.node == element.node);
            let image = shown.unwrap().image.map(|image| &self.images[image]);
            let source = image.map(|image| &self.sources[image.source]);
            assert_eq!(element.texture, source.map(|source| source.id));
            let corners = [element.positions[0], element.positions[2]];
            let (Some(image), Some(source)) = (image, source.filter(|source| source.exists)) else {
                // Nothing is drawn.
                assert_eq!(corners[0], corners[1]);
                continue;
            };
            let TextureFrame { frame, trim, .. } = image.texture.frame();
            let [width, height] = self.size(shown.unwrap().image);
            let area = trim.unwrap_or(Rectangle::new(0.0, 0.0, width, height));
            let anchor = self.world.view::<Sprite>(element.node).unwrap().anchor();
            let (x, y) = (area.x - anchor.x * width, area.y - anchor.y * height);
            let place = self.world.global_transform(element.node).unwrap();
            for (actual, size) in corners.into_iter().zip([0.0, 1.0]) {
                let corner = Point::new(x + size * area.width, y + size * area.height);
                assert_near(actual, place.apply(corner));
            }
            // The rotation of a texture does not move its middle.
            let whole = source.area();
            let frame = frame.unwrap_or(whole);
            let middle =
                [0, 1].map(|axis| element.uvs.iter().map(|uv| uv[axis]).sum::<f32>() / 4.0);
            let x = (frame.x + frame.width / 2.0) / whole.width;
            let y = (frame.y + frame.height / 2.0) / whole.height;
            assert_near(middle, [x, y]);
        }
    }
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
fn changed_sprites_look_like_new_ones() {
    for seed in seeds() {
        let mut run = Run::new(seed);
        for _ in 0..FRAMES {
            run.frame();
        }
    }
}

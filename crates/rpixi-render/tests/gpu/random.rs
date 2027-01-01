//! Random scenes that change. What a renderer draws after many changes has to be what a new one draws. In browsers, both
//! backends also have to agree on every byte.
//!
//! More seeds: `RPIXI_SEEDS=0..400 cargo test -p rpixi-render --test gpu random`. In browsers the variable is read when
//! the tests are compiled. Only debug assertions notice every render bundle that is outdated, so keep them for long runs.
//! With `--release`, this needs `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true`.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    AlphaMode, Backend, BatchMaterial, BatchPlacement, BlendMode, CaptureOptions, ContractError,
    ElementColor, ElementDesc, ElementKey, ElementRef, GeometryRef, InstructionWriter, MaterialId,
    NodeSlot, NodeState, Payload, RenderFrame, RenderGroupId, Renderer, SectionKind,
    TextureDescriptor, TextureId, Topology, VertexFormat, VertexLayout,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::WgpuRenderer;
use rpixi_render::shader::batch_prelude;
use rpixi_render::wgpu::Backends;

use crate::harness::*;
use crate::meshes::{self, Mesh, MeshPipe};

const SIZE: u32 = 48;
const STEPS: usize = 7;

/// Shows the texture in the upper half and a color of its own in the lower one.
struct Sliced;

impl BatchMaterial for Sliced {
    fn id(&self) -> MaterialId {
        MaterialId("sliced")
    }

    fn layout(&self) -> VertexLayout {
        VertexLayout {
            attributes: vec![
                VertexFormat::Float32x2,
                VertexFormat::Float32x2,
                VertexFormat::Unorm8x4,
                VertexFormat::Uint32,
            ],
        }
    }

    fn extra_stride(&self) -> usize {
        4
    }

    fn wgsl(&self, max_textures: usize) -> String {
        batch_prelude(max_textures)
            + "
            struct Varying {
                @builtin(position) position: vec4f,
                @location(0) uv: vec2f,
                @location(1) color: vec4f,
                @location(2) @interpolate(flat) slot: u32,
            }

            @vertex
            fn vs_main(
                @location(0) position: vec2f,
                @location(1) uv: vec2f,
                @location(2) color: vec4f,
                @location(3) slot: u32,
            ) -> Varying {
                return Varying(toClipSpace(position, false), uv, color, slot);
            }

            @fragment
            fn fs_main(in: Varying) -> @location(0) vec4f {
                let texel = sampleTexture(in.slot, in.uv, dpdx(in.uv), dpdy(in.uv));
                return select(texel, in.color, in.uv.y > 0.5);
            }"
    }

    fn pack(&self, element: &ElementRef<'_>, placement: &BatchPlacement, out: &mut [u8]) {
        let node = element.node.transform;
        for (index, out) in out.chunks_mut(24).enumerate() {
            let ([x, y], uv) = element.geometry.vertex(index).unwrap();
            let position = [
                node.a * x + node.c * y + node.tx,
                node.b * x + node.d * y + node.ty,
            ];
            let slot = u32::from(placement.texture_slot);
            out[..8].copy_from_slice(bytemuck::bytes_of(&position));
            out[8..16].copy_from_slice(bytemuck::bytes_of(&uv));
            out[16..20].copy_from_slice(&element.extras[index * 4..][..4]);
            out[20..].copy_from_slice(&slot.to_ne_bytes());
        }
    }
}

pub struct Random(u32);

impl Random {
    pub fn new(seed: u32) -> Self {
        let mut random = Self(seed.wrapping_add(1).wrapping_mul(0x9E37_79B9) | 1);
        for _ in 0..8 {
            random.next();
        }
        random
    }

    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() >> 7) as usize % end
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.below(list.len())]
    }
}

struct Element {
    area: [f32; 4],
    texture: Option<usize>,
    color: [f32; 4],
    blend: BlendMode,
    is_sliced: bool,
    is_strip: bool,
    extras: [[u8; 4]; 4],
}

impl Element {
    fn describe<R>(
        &self,
        key: usize,
        textures: &[TextureId],
        use_it: impl FnOnce(&ElementDesc<'_>) -> R,
    ) -> R {
        let [x, y, width, height] = self.area;
        let (right, bottom) = (x + width, y + height);
        let positions = [[x, y], [right, y], [x, bottom], [right, bottom]];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let geometry = if self.is_strip {
            GeometryRef::Mesh {
                positions: &positions,
                uvs: &uvs,
                indices: &[0, 1, 2, 3],
            }
        } else {
            GeometryRef::Quad {
                rect: Rectangle::new(x, y, width, height),
                uvs: WHOLE,
            }
        };
        let mut element = ElementDesc {
            texture: self.texture.map(|index| textures[index]),
            blend: self.blend,
            color: ElementColor::Uniform(self.color),
            ..ElementDesc::new(ElementKey(key as u64), geometry)
        };
        if self.is_strip {
            element.topology = Topology::TriangleStrip;
        }
        if self.is_sliced {
            element.material = Sliced.id();
            element.extras = self.extras.as_flattened();
        }
        use_it(&element)
    }
}

struct Sprite {
    node: NodeState,
    group: usize,
    slot: Option<NodeSlot>,
    elements: Vec<Element>,
    section: Option<SectionKind>,
    /// The blend mode of the mesh after the first element.
    mesh: Option<BlendMode>,
}

impl Sprite {
    fn write(
        &mut self,
        writer: &mut InstructionWriter,
        textures: &[TextureId],
        mesh: &Mesh,
    ) -> Result<(), ContractError> {
        self.slot = Some(writer.begin_node(self.node));
        if let Some(section) = &self.section {
            writer.begin_section(section.clone())?;
        }
        for (key, element) in self.elements.iter().enumerate() {
            element.describe(key, textures, |element| writer.element(element))?;
            if let Some(blend) = self.mesh.filter(|_| key == 0) {
                let payload = Payload::new(mesh.clone());
                writer.custom(ElementKey(99), meshes::ID, blend, payload)?;
            }
        }
        if self.section.is_some() {
            writer.end_section()?;
        }
        Ok(())
    }
}

fn new_texture(stage: &mut Stage, random: &mut Random) -> TextureId {
    let side = random.pick(&[1, 2, 4]);
    let alpha_mode = random.pick(&[
        AlphaMode::PremultiplyOnUpload,
        AlphaMode::PremultiplyOnUpload,
        AlphaMode::Premultiplied,
        AlphaMode::Straight,
    ]);
    let pixels = (0..side * side).flat_map(|_| {
        let alpha = random.pick(&[0, 85, 170, 255, 255, 255]);
        let mut channel = || random.below(alpha as usize + 1) as u8;
        [channel(), channel(), channel(), alpha]
    });
    let descriptor = TextureDescriptor {
        style: NEAREST,
        alpha_mode,
        ..TextureDescriptor::new(side, side)
    };
    let textures = &mut stage.builder.textures;
    textures.create(descriptor, pixels.collect()).unwrap()
}

/// Whole pixels, so that all backends agree.
fn change_node(random: &mut Random, node: &mut NodeState) {
    let [x, y] = [(); 2].map(|()| random.below(40) as f32);
    node.transform = match random.below(5) {
        0 => Matrix::new(0.0, 1.0, -1.0, 0.0, x + 8.0, y),
        1 => Matrix::new(-1.0, 0.0, 0.0, 1.0, x + 8.0, y),
        2 => Matrix::new(2.0, 0.0, 0.0, 2.0, x, y),
        _ => Matrix::new(1.0, 0.0, 0.0, 1.0, x, y),
    };
    if random.chance(30) {
        node.tint = [(); 3].map(|()| random.pick(&[255, 255, 128, 0]));
    }
    if random.chance(30) {
        node.alpha = random.pick(&[1.0, 1.0, 0.5, 0.25]);
    }
}

const BLEND_MODES: [BlendMode; 7] = [
    BlendMode::Normal,
    BlendMode::Add,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Erase,
    BlendMode::Min,
    BlendMode::Max,
];

/// Some of those that read the backdrop. Each element with one of them is drawn on its own.
const BACKDROP_MODES: [BlendMode; 4] = [
    BlendMode::Difference,
    BlendMode::Overlay,
    BlendMode::Negation,
    BlendMode::HardLight,
];

fn new_scene(stage: &mut Stage, random: &mut Random, textures: usize) -> Vec<Sprite> {
    // Many batches without anything between them can be drawn in another way.
    let has_many_batches = random.chance(40);
    let backdrop_share = random.pick(&[0, 0, 10, 40]);
    let (mut blend, mut is_sliced) = (BlendMode::Normal, false);
    // Neighbors share some textures, so that there are batches with all numbers of them.
    let (mut first, mut near) = (0, 1);
    (0..3 + random.below(50))
        .map(|index| {
            if index == 0 || random.chance(15) {
                (first, near) = (random.below(textures), 1 + random.below(18));
            }
            let mut node = stage.builder.node();
            change_node(random, &mut node);
            let elements = (0..1 + random.below(2)).map(|_| {
                if random.chance(if has_many_batches { 70 } else { 12 }) {
                    let reads_backdrop = random.chance(backdrop_share);
                    let modes = [&BLEND_MODES[..], &BACKDROP_MODES];
                    blend = random.pick(modes[usize::from(reads_backdrop)]);
                }
                is_sliced ^= random.chance(10);
                let [x, y] = [(); 2].map(|()| random.below(8) as f32);
                let [width, height] = [(); 2].map(|()| random.pick(&[4.0, 8.0]));
                let texture = (first + random.below(near)) % textures;
                Element {
                    area: [x, y, width, height],
                    texture: random.chance(93).then_some(texture),
                    color: [(); 4].map(|()| random.pick(&[1.0, 1.0, 1.0, 0.5])),
                    blend,
                    is_sliced,
                    is_strip: random.chance(4),
                    extras: [[random.below(256) as u8, 0, random.below(256) as u8, 255]; 4],
                }
            });
            let elements = elements.collect();
            let sections = [
                SectionKind::Isolated {
                    blend: BlendMode::Normal,
                },
                SectionKind::ColorMask {
                    channels: [true, false, true, true],
                },
                SectionKind::Isolated {
                    blend: BlendMode::Difference,
                },
            ];
            let section = &sections[random.below(3)];
            let is_alone = has_many_batches && random.chance(90);
            Sprite {
                node,
                group: random.below(3),
                slot: None,
                elements,
                section: (!is_alone && random.chance(8)).then(|| section.clone()),
                mesh: (!is_alone && random.chance(8)).then(|| {
                    random.pick(&[BlendMode::Normal, BlendMode::Normal, BlendMode::Exclusion])
                }),
            }
        })
        .collect()
}

struct Play {
    random: Random,
    stage: Stage,
    textures: Vec<TextureId>,
    /// The first one contains the others, one of them twice.
    groups: [RenderGroupId; 3],
    sprites: Vec<Sprite>,
    mesh: Mesh,
}

impl Play {
    fn write_scene(&mut self) {
        self.sprites = new_scene(&mut self.stage, &mut self.random, self.textures.len());
        let [_, second, third] = self.groups;
        for (index, group) in self.groups.into_iter().enumerate() {
            let (sprites, textures) = (&mut self.sprites, &self.textures);
            self.stage.write_group(group, |writer| {
                for sprite in sprites.iter_mut().filter(|sprite| sprite.group == index) {
                    sprite.write(writer, textures, &self.mesh)?;
                }
                if index == 0 {
                    for group in [second, third, second] {
                        writer.group(group);
                    }
                }
                Ok(())
            });
            let set = &mut self.stage.group(group).instructions;
            let sections: Vec<_> = set.sections_with_index().map(|(index, _)| index).collect();
            let everywhere = Bounds::new(-100.0, -100.0, 100.0, 100.0);
            for section in sections {
                set.set_section_bounds(section, everywhere.clone(), Bounds::default());
            }
        }
    }

    fn change_scene(&mut self) {
        let random = &mut self.random;
        for _ in 0..random.pick(&[0, 1, 3, 20, 60]) {
            let index = random.below(self.sprites.len());
            let sprite = &mut self.sprites[index];
            let set = &mut self.stage.group(self.groups[sprite.group]).instructions;
            let slot = sprite.slot.unwrap();
            if random.chance(30) {
                change_node(random, &mut sprite.node);
                let node = sprite.node;
                set.set_node(slot, node.transform, node.tint, node.alpha, false);
            } else {
                let key = random.below(sprite.elements.len());
                let element = &mut sprite.elements[key];
                let texture = random.below(self.textures.len());
                element.texture = random.chance(95).then_some(texture);
                if random.chance(30) {
                    element.area[0] = random.below(8) as f32;
                }
                let update = |element: &ElementDesc<'_>| set.update_element(slot, element);
                element.describe(key, &self.textures, update).unwrap();
            }
        }
        if random.chance(25) {
            let id = random.pick(&self.textures);
            let textures = &mut self.stage.builder.textures;
            match random.below(3) {
                0 => _ = textures.unload(id),
                1 => _ = textures.destroy(id),
                _ => {
                    let texture = new_texture(&mut self.stage, random);
                    self.textures.push(texture);
                }
            }
        }
        if random.chance(30) {
            let group = random.pick(&self.groups);
            let x = random.below(6) as f32;
            let alpha = random.pick(&[1.0, 1.0, 0.6]);
            let group = self.stage.group(group);
            group.transform = Matrix::new(1.0, 0.0, 0.0, 1.0, x, 0.0);
            group.alpha = alpha;
        }
    }
}

async fn new_renderer(backends: Backends) -> WgpuRenderer {
    let mut renderer = open(backends).await;
    let extensions = renderer.extensions();
    extensions.add_pipe(meshes::ID, MeshPipe::default());
    extensions.add_material(Sliced);
    renderer
}

/// A renderer and what it draws.
pub trait Drawing {
    fn parts(&mut self) -> (&mut WgpuRenderer, RenderFrame<'_>);
}

impl Drawing for Stage {
    fn parts(&mut self) -> (&mut WgpuRenderer, RenderFrame<'_>) {
        (&mut self.renderer, self.builder.frame())
    }
}

/// Goes on with another device. The textures, the groups and what was written into them stay as they are.
pub async fn replace_device(drawing: &mut impl Drawing, moment: usize) {
    let capture = |drawing: &mut _, side| {
        let (renderer, mut frame) = Drawing::parts(drawing);
        renderer.capture(&mut frame, &image(side, side))
    };
    let upload = |drawing: &mut _| {
        let (renderer, mut frame) = Drawing::parts(drawing);
        _ = renderer.upload(&mut frame);
    };
    let waiting = (moment % 2 == 1).then(|| capture(drawing, SIZE));
    if moment >= 2 {
        let (renderer, _) = drawing.parts();
        if renderer.info().backend == Backend::WebGl2 {
            // Without a canvas, nobody can take the context away.
            renderer.gpu().destroy();
        } else {
            renderer.gpu().device().destroy();
        }
        // Parts of it are made with the lost device.
        if moment >= 4 {
            upload(drawing);
            drop(capture(drawing, SIZE));
        }
    }
    if moment % 3 == 0 {
        drawing.parts().0.reopen(None).await.unwrap();
    } else {
        let reopening = drawing.parts().0.start_reopening();
        let device = reopening.open(None).await.unwrap();
        if moment % 3 == 2 {
            upload(drawing);
            capture(drawing, 1).await.unwrap_err();
        }
        drawing.parts().0.finish_reopening(device).unwrap();
    }
    if let Some(waiting) = waiting {
        _ = waiting.await;
    }
    assert_eq!(drawing.parts().0.lost(), None);
}

/// Returns the picture and the number of draw calls of each step. With `losses`, the device does not last.
async fn play(backends: Backends, seed: u32, losses: bool) -> Vec<(Vec<u8>, u32)> {
    let mut random = Random::new(seed);
    let mut stage = Stage {
        builder: FrameBuilder::new(),
        renderer: new_renderer(backends).await,
    };
    let textures = (0..2 + random.below(28)).map(|_| new_texture(&mut stage, &mut random));
    let textures = textures.collect();
    let groups = &mut stage.builder.groups;
    let others = [(); 2].map(|()| groups.insert(Default::default()));
    let mut play = Play {
        groups: [stage.builder.root(), others[0], others[1]],
        random,
        stage,
        textures,
        sprites: Vec::new(),
        mesh: meshes::first_corner(),
    };
    let smooth_image = CaptureOptions {
        antialias: true,
        ..image(SIZE, SIZE)
    };
    let mut pictures = Vec::new();
    for step in 0..STEPS {
        for group in play.groups {
            play.stage.group(group).instructions.begin_frame();
        }
        if step == 0 || play.random.chance(20) {
            play.write_scene();
        } else {
            play.change_scene();
        }
        if losses && play.random.chance(60) {
            let moment = play.random.below(12);
            replace_device(&mut play.stage, moment).await;
        }
        let stage = &mut play.stage;
        let first = stage.capture(SIZE, SIZE).await.pixels;
        let draw_calls = stage.renderer.stats().draw_calls;
        let second = stage.capture(SIZE, SIZE).await.pixels;
        assert!(first == second, "seed {seed}, step {step}: drawn again");
        assert_eq!(stage.renderer.stats().draw_calls, draw_calls);
        let smooth = stage.capture_with(&smooth_image).await.pixels;

        let new = new_renderer(backends).await;
        let old = std::mem::replace(&mut stage.renderer, new);
        let expected = stage.capture(SIZE, SIZE).await.pixels;
        let expected_smooth = stage.capture_with(&smooth_image).await.pixels;
        let mut new = std::mem::replace(&mut stage.renderer, old);
        assert!(
            first == expected,
            "seed {seed}, step {step}: a new renderer"
        );
        assert!(
            smooth == expected_smooth,
            "seed {seed}, step {step}: a new renderer with antialiasing"
        );
        assert_eq!(new.stats().draw_calls, draw_calls);
        new.destroy();
        pictures.push((first, draw_calls));
    }
    play.stage.renderer.destroy();
    pictures
}

pub fn seeds(range: Option<&str>) -> std::ops::Range<u32> {
    let range = range.unwrap_or("0..8");
    let (start, end) = range.split_once("..").expect("a range like 0..400");
    start.parse().unwrap()..end.parse().unwrap()
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn changed_scenes_look_like_new_ones() {
    let mut most = 0;
    for seed in seeds(std::env::var("RPIXI_SEEDS").ok().as_deref()) {
        let pictures = block_on(play(Backends::all(), seed, false));
        most = pictures
            .iter()
            .map(|picture| picture.1)
            .fold(most, u32::max);
    }
    assert!(most > 20, "at most {most} draw calls");
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn changed_scenes_look_like_new_ones() {
    for seed in seeds(option_env!("RPIXI_SEEDS")) {
        let webgl = play(Backends::GL, seed, false).await;
        let webgpu = play(Backends::BROWSER_WEBGPU, seed, false).await;
        for (step, (a, b)) in webgl.iter().zip(&webgpu).enumerate() {
            assert_eq!(a.1, b.1, "seed {seed}, step {step}");
            let different = a.0.iter().zip(&b.0).filter(|(a, b)| a != b).count();
            assert_eq!(different, 0, "seed {seed}, step {step}");
        }
    }
}

/// Everything that the renderer keeps belongs to one device.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn changed_scenes_survive_losses() {
    for seed in seeds(std::env::var("RPIXI_SEEDS").ok().as_deref()) {
        block_on(play(Backends::all(), seed, true));
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
async fn changed_scenes_survive_losses() {
    for seed in seeds(option_env!("RPIXI_SEEDS")) {
        for backend in [Backends::GL, Backends::BROWSER_WEBGPU] {
            play(backend, seed, true).await;
        }
    }
}

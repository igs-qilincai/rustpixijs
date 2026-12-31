//! How long the renderer takes for many sprites.
//!
//! Every sprite is a node of its own, as it is in a scene graph. The CPU time is that of the renderer alone, without
//! what it takes to change the instructions. The time per frame includes both, and the GPU: these frames follow each
//! other as fast as possible.

use rpixi_core::interface::testing::FrameBuilder;
use rpixi_core::interface::{
    BlendMode, ContractError, ElementDesc, ElementKey, GeometryRef, NodeSlot, NodeState,
    RenderGroup, RenderGroupId, RenderOptions, RenderTarget, Renderer, TextureDescriptor,
    TextureId,
};
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use rpixi_render::WgpuRenderer;
use rpixi_render::stats::RenderStats;

use crate::run::Error;

const WIDTH: u32 = 1024;
const HEIGHT: u32 = 768;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Nothing,
    /// Only the transform of the render group.
    Group,
    Transforms {
        every: usize,
    },
    /// Rewrites everything, as after adding or removing a node.
    Structure,
    Textures {
        every: usize,
    },
}

pub struct Case {
    pub name: &'static str,
    textures: usize,
    change: Change,
    /// It shows only one out of so many sprites, because it takes long.
    share: usize,
    /// After how many sprites the blend mode changes.
    blend_run: usize,
    /// Render groups that share the sprites. Nothing can change if there are several.
    groups: usize,
}

pub const CASES: [Case; 12] = [
    Case::new("static", 1, Change::Nothing),
    Case::new("static, 16 textures", 16, Change::Nothing),
    Case::new("static, 64 textures", 64, Change::Nothing),
    Case {
        share: 10,
        blend_run: 1,
        ..Case::new("static, blend modes in turn", 1, Change::Nothing)
    },
    Case {
        share: 10,
        blend_run: 2,
        ..Case::new("static, 2 textures per batch", 2, Change::Nothing)
    },
    Case {
        groups: 1000,
        ..Case::new("static, 1000 render groups", 1, Change::Nothing)
    },
    Case::new("group moves", 1, Change::Group),
    Case::new("1 % move", 1, Change::Transforms { every: 100 }),
    Case::new("all move", 1, Change::Transforms { every: 1 }),
    Case::new("all move, 64 textures", 64, Change::Transforms { every: 1 }),
    Case::new("1 % change texture", 64, Change::Textures { every: 100 }),
    Case::new("structure changes", 1, Change::Structure),
];

impl Case {
    const fn new(name: &'static str, textures: usize, change: Change) -> Self {
        Self {
            name,
            textures,
            change,
            share: 1,
            blend_run: usize::MAX,
            groups: 1,
        }
    }
}

/// A scene that changes with every frame.
pub struct Bench {
    frame: FrameBuilder,
    groups: Vec<RenderGroupId>,
    nodes: Vec<NodeState>,
    blend_run: usize,
    slots: Vec<NodeSlot>,
    textures: Vec<TextureId>,
    shown: Vec<usize>,
    target: TextureId,
    change: Change,
    step: usize,
}

const WHOLE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

fn sprite(texture: TextureId, blend: BlendMode) -> ElementDesc<'static> {
    let geometry = GeometryRef::Quad {
        rect: Rectangle::new(0.0, 0.0, 8.0, 8.0),
        uvs: WHOLE,
    };
    ElementDesc {
        texture: Some(texture),
        blend,
        ..ElementDesc::new(ElementKey(0), geometry)
    }
}

fn blend(index: usize, run: usize) -> BlendMode {
    if (index / run).is_multiple_of(2) {
        BlendMode::Normal
    } else {
        BlendMode::Add
    }
}

/// Moves with `step` and is always inside of the picture.
fn placed(index: usize, step: usize) -> Matrix {
    let x = (index * 7 + step) % WIDTH as usize;
    let y = (index * 13 + index / 97) % HEIGHT as usize;
    Matrix::new(1.0, 0.0, 0.0, 1.0, x as f32, y as f32)
}

fn check(problems: &[ContractError]) -> Result<(), Error> {
    if problems.is_empty() {
        return Ok(());
    }
    Err(format!("{problems:?}").into())
}

impl Bench {
    pub fn new(case: &Case, sprites: usize) -> Result<Self, Error> {
        let sprites = sprites / case.share;
        let mut frame = FrameBuilder::new();
        let mut textures = Vec::new();
        for index in 0..case.textures {
            let pixel = [(index * 4) as u8, 255 - (index * 3) as u8, 128, 255];
            let descriptor = TextureDescriptor::new(8, 8);
            textures.push(frame.textures.create(descriptor, pixel.repeat(64))?);
        }
        let descriptor = TextureDescriptor::new(WIDTH, HEIGHT);
        let target = frame.textures.create_target(descriptor)?;
        let nodes = (0..sprites).map(|index| NodeState {
            transform: placed(index, 0),
            ..frame.node()
        });
        let nodes = nodes.collect();
        let mut groups = vec![frame.root()];
        if case.groups > 1 {
            let new = || frame.groups.insert(RenderGroup::default());
            groups = std::iter::repeat_with(new).take(case.groups).collect();
            let node = frame.node();
            let problems = frame.write(frame.root(), |writer| {
                writer.begin_node(node);
                for group in &groups {
                    writer.group(*group);
                }
                Ok(())
            });
            check(&problems)?;
        }
        let mut bench = Self {
            groups,
            nodes,
            blend_run: case.blend_run,
            slots: Vec::new(),
            shown: (0..sprites).map(|index| index % case.textures).collect(),
            textures,
            target,
            change: case.change,
            step: 0,
            frame,
        };
        bench.write()?;
        Ok(bench)
    }

    fn write(&mut self) -> Result<(), Error> {
        self.slots.clear();
        let mut sprites = self.nodes.iter().zip(&self.shown).enumerate();
        let share = self.nodes.len() / self.groups.len();
        for group in &self.groups {
            let problems = self.frame.write(*group, |writer| {
                for (index, (node, texture)) in sprites.by_ref().take(share) {
                    self.slots.push(writer.begin_node(*node));
                    let blend = blend(index, self.blend_run);
                    writer.element(&sprite(self.textures[*texture], blend))?;
                }
                Ok(())
            });
            check(&problems)?;
        }
        Ok(())
    }

    /// How many sprites it shows.
    pub const fn sprites(&self) -> usize {
        self.nodes.len()
    }

    /// Changes the scene for the next frame.
    pub fn change(&mut self) -> Result<(), Error> {
        self.step += 1;
        let step = self.step;
        if self.change == Change::Structure {
            return self.write();
        }
        for group in &self.groups {
            let group = self.frame.groups.get_mut(*group).ok_or("no group")?;
            group.instructions.begin_frame();
        }
        let root = self.frame.root();
        let root = self.frame.groups.get_mut(root).ok_or("no root")?;
        match self.change {
            Change::Nothing | Change::Structure => {}
            Change::Group => root.transform.tx = (step % 100) as f32,
            Change::Transforms { every } => {
                for index in (step % every..self.nodes.len()).step_by(every) {
                    let node = &mut self.nodes[index];
                    node.transform = placed(index, step);
                    let slot = self.slots[index];
                    root.instructions
                        .set_node(slot, node.transform, node.tint, node.alpha, false);
                }
            }
            Change::Textures { every } => {
                for index in (step % every..self.nodes.len()).step_by(every) {
                    self.shown[index] = (self.shown[index] + 1) % self.textures.len();
                    let texture = self.textures[self.shown[index]];
                    let desc = sprite(texture, blend(index, self.blend_run));
                    root.instructions.update_element(self.slots[index], &desc)?;
                }
            }
        }
        Ok(())
    }

    /// The part that is timed. Draws into a texture, so that no display limits the rate.
    pub fn render(&mut self, renderer: &mut WgpuRenderer) -> Result<RenderStats, Error> {
        let options = RenderOptions {
            target: RenderTarget::texture(self.target),
            clear: Some([0.0, 0.0, 0.0, 1.0]),
            transform: None,
        };
        renderer.render(&mut self.frame.frame(), &options)?;
        Ok(*renderer.stats())
    }
}

/// Times in milliseconds: the median and the slowest 5 %. Browsers leave it to the page.
#[cfg(not(target_arch = "wasm32"))]
pub fn summary(times: &mut [f64]) -> (f64, f64) {
    times.sort_by(f64::total_cmp);
    let at = |part: usize| times.get(times.len() * part / 100).copied().unwrap_or(0.0);
    (at(50), at(95))
}

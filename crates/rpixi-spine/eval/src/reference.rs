//! Reader for the output of `reference/generate.mjs`.

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub step: u32,
    /// Only bones, draw order, sequence frames and slot colors were recorded.
    pub poses_only: bool,
    /// World `a, b, c, d, x, y`. `None` for bones the active skin leaves out.
    pub bones: Vec<Option<[f32; 6]>>,
    pub draw_order: Vec<u32>,
    pub slots: Vec<SlotState>,
    pub parts: Vec<Part>,
    /// `x, y, width, height` over clipped regions and meshes. `None` when nothing is visible or, from a candidate,
    /// when it has no such query.
    pub bounds: Option<[f32; 4]>,
    /// `None` when the crate has no bounding box query.
    pub boxes: Option<Vec<Vec<[f32; 2]>>>,
}

#[derive(Clone, Debug, Default)]
pub struct SlotState {
    pub attachment: Option<String>,
    /// Frame of a sequence attachment, -1 for its setup frame.
    pub sequence: i32,
    pub color: [f32; 4],
    pub dark: Option<[f32; 3]>,
}

#[derive(Clone, Debug, Default)]
pub struct Part {
    /// `None` when the crate does not say which slot produced the geometry.
    pub slot: Option<u32>,
    pub page: u32,
    pub blend: u32,
    pub color: [f32; 4],
    pub dark: Option<[f32; 3]>,
    pub positions: Vec<[f32; 2]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Rig {
    pub id: String,
    pub atlas: String,
    pub format: String,
    pub synthetic: bool,
    /// Whether any skin holds a clipping attachment.
    pub clipping: bool,
    pub size: f32,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Op {
    pub step: u32,
    pub op: String,
    pub track: usize,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "loop")]
    pub looping: bool,
    #[serde(default)]
    pub delay: f32,
    #[serde(default)]
    pub mix: f32,
    pub alpha: Option<f32>,
    #[serde(default)]
    pub additive: bool,
    #[serde(rename = "eventThreshold")]
    pub event_threshold: Option<f32>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct LoggedEvent {
    pub step: u32,
    pub kind: String,
    pub track: usize,
    pub animation: String,
    pub name: Option<String>,
    pub time: f32,
    pub int: i32,
    pub float: f32,
    pub string: String,
    pub volume: f32,
    pub balance: f32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scenario {
    pub rig: String,
    pub group: String,
    pub label: String,
    pub skins: Vec<String>,
    pub y_down: bool,
    pub default_mix: f32,
    #[serde(rename = "move")]
    pub movement: [f32; 2],
    pub gravity: Option<[f32; 2]>,
    pub wind: Option<[f32; 2]>,
    pub ops: Vec<Op>,
    pub samples: Vec<u32>,
    pub events: Vec<LoggedEvent>,
    offset: usize,
    frames: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    spine_core: String,
    dt: f32,
    strings: Vec<String>,
    rigs: Vec<Rig>,
    scenarios: Vec<Scenario>,
}

pub struct Reference {
    pub spine_core: String,
    pub dt: f32,
    pub rigs: Vec<Rig>,
    pub scenarios: Vec<Scenario>,
    strings: Vec<String>,
    frames: Vec<u8>,
    poses_only: bool,
    root: PathBuf,
    examples: PathBuf,
}

struct Words<'a>(&'a [u8]);

impl Words<'_> {
    fn u(&mut self) -> u32 {
        let (word, rest) = self.0.split_first_chunk().expect("truncated frames.bin");
        self.0 = rest;
        u32::from_le_bytes(*word)
    }

    fn f(&mut self) -> f32 {
        f32::from_bits(self.u())
    }

    fn floats<const N: usize>(&mut self) -> [f32; N] {
        std::array::from_fn(|_| self.f())
    }

    fn list<T>(&mut self, count: u32, mut read: impl FnMut(&mut Self) -> T) -> Vec<T> {
        (0..count).map(|_| read(self)).collect()
    }

    fn dark(&mut self) -> Option<[f32; 3]> {
        let present = self.u() != 0;
        let dark = self.floats();
        present.then_some(dark)
    }
}

impl Reference {
    pub fn open(root: &Path, examples: &Path) -> std::io::Result<Self> {
        let index: Index = serde_json::from_slice(&std::fs::read(root.join("scenarios.json"))?)?;
        Ok(Self {
            spine_core: index.spine_core,
            dt: index.dt,
            rigs: index.rigs,
            scenarios: index.scenarios,
            strings: index.strings,
            frames: std::fs::read(root.join("frames.bin"))?,
            poses_only: false,
            root: root.to_owned(),
            examples: examples.to_owned(),
        })
    }

    /// The same scenarios as replayed by `reference/cross_check.cpp`, `None` when it was not run.
    pub fn open_cpp(root: &Path, examples: &Path) -> std::io::Result<Option<Self>> {
        let Ok(offsets) = std::fs::read_to_string(root.join("cpp-offsets.txt")) else {
            return Ok(None);
        };
        let mut reference = Self::open(root, examples)?;
        reference.frames = std::fs::read(root.join("cpp-frames.bin"))?;
        reference.poses_only = true;
        assert_eq!(
            offsets.lines().count(),
            reference.scenarios.len(),
            "stale cpp-offsets.txt"
        );
        for (scenario, offset) in reference.scenarios.iter_mut().zip(offsets.lines()) {
            scenario.offset = offset.parse().map_err(std::io::Error::other)?;
        }
        Ok(Some(reference))
    }

    pub fn read(&self, relative: &str) -> std::io::Result<Vec<u8>> {
        let root = if relative.starts_with("synthetic/") {
            &self.root
        } else {
            &self.examples
        };
        std::fs::read(root.join(relative))
    }

    pub fn poses_only(&self) -> bool {
        self.poses_only
    }

    pub fn frames(&self, scenario: &Scenario) -> Vec<Frame> {
        let mut words = Words(&self.frames[scenario.offset..]);
        (0..scenario.frames)
            .map(|_| self.frame(&mut words))
            .collect()
    }

    fn frame(&self, words: &mut Words) -> Frame {
        let step = words.u();
        let bone_count = words.u();
        let bones = words.list(bone_count, |w| {
            let active = w.u() != 0;
            let world = w.floats();
            active.then_some(world)
        });
        let slot_count = words.u();
        let draw_order = words.list(slot_count, Words::u);
        let slots = words.list(slot_count, |w| SlotState {
            attachment: self.strings.get(w.u() as usize).cloned(),
            sequence: w.u() as i32,
            color: w.floats(),
            dark: w.dark(),
        });
        let part_count = words.u();
        let parts = words.list(part_count, |w| {
            let (slot, page, blend) = (Some(w.u()), w.u(), w.u());
            let (color, dark) = (w.floats(), w.dark());
            let vertices = w.u();
            let positions = w.list(vertices, Words::floats);
            let uvs = w.list(vertices, Words::floats);
            let index_count = w.u();
            let indices = w.list(index_count, Words::u);
            Part {
                slot,
                page,
                blend,
                color,
                dark,
                positions,
                uvs,
                indices,
            }
        });
        let bounds: [f32; 4] = words.floats();
        let box_count = words.u();
        let boxes = words.list(box_count, |w| {
            let floats = w.u();
            w.list(floats / 2, Words::floats)
        });
        Frame {
            step,
            poses_only: self.poses_only,
            bones,
            draw_order,
            slots,
            parts,
            bounds: (!bounds[0].is_nan()).then_some(bounds),
            boxes: Some(boxes),
        }
    }
}

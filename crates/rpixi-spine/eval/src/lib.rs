//! Shared pieces of the Spine crate evaluation: the reference data recorded from the official runtime
//! and one adapter per candidate.

pub mod chine;
pub mod reference;
pub mod spine2d;
pub mod spine_runtime;

use reference::{Frame, LoggedEvent, Scenario};

/// How a candidate is asked to produce y-down output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YDown {
    /// The crate's own y-down support, or a negative skeleton y scale when it has none.
    Native,
    /// Simulate y-up and mirror the results.
    Mirror,
}

/// One candidate playing one scenario.
pub trait Candidate: Sized {
    const NAME: &'static str;
    type Data: Clone;

    fn load(atlas: &str, bytes: &[u8], binary: bool) -> Result<Self::Data, String>;
    /// Fails when the scenario needs something the crate cannot express.
    fn start(data: &Self::Data, scenario: &Scenario, y_down: YDown) -> Result<Self, String>;
    fn command(&mut self, op: &reference::Op) -> Result<(), String>;
    /// Advances by `dt`, moving the skeleton by `movement` before world transforms are computed.
    fn step(&mut self, dt: f32, movement: [f32; 2]);
    fn events(&mut self, step: u32, out: &mut Vec<LoggedEvent>);
    fn frame(&mut self) -> Frame;
    /// Runs only the crate's own extraction of draw data and returns the vertex count.
    fn draw(&mut self) -> usize;
}

/// Mirrors a y-up frame into y-down space.
pub fn mirror(frame: &mut Frame) {
    for bone in frame.bones.iter_mut().flatten() {
        for i in [2, 3, 5] {
            bone[i] = -bone[i];
        }
    }
    if let Some([_, y, _, height]) = &mut frame.bounds {
        *y = -*y - *height;
    }
    for part in &mut frame.parts {
        for p in &mut part.positions {
            p[1] = -p[1];
        }
    }
    for polygon in frame.boxes.iter_mut().flatten() {
        for p in polygon {
            p[1] = -p[1];
        }
    }
}

pub fn unpack(argb: u32) -> [f32; 4] {
    [16, 8, 0, 24].map(|shift| ((argb >> shift) & 0xff) as f32 / 255.0)
}

pub fn pairs(flat: &[f32]) -> Vec<[f32; 2]> {
    flat.as_chunks::<2>().0.to_vec()
}

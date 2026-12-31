//! The boundary between scenes and the renderer that draws them.
//!
//! The harness only knows [`Engine`]. Connecting the real renderer means implementing it and pointing
//! [`ActiveEngine`] at the implementation; nothing else in the harness changes.

use std::fmt;
use std::future::Future;

use serde::{Deserialize, Serialize};

use crate::frame::{Frame, FrameError};

/// The engine that milestone scenes are written against.
///
/// This is still the test double, which [`crate::judge`] refuses to accept for a milestone.
pub type ActiveEngine = crate::double::DoubleEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    /// Offscreen rendering in a native process.
    Metal,
    /// WebGPU in Chrome.
    WebGpu,
    /// WebGL2 in Chrome.
    WebGl2,
}

impl Backend {
    pub const ALL: [Self; 3] = [Self::Metal, Self::WebGpu, Self::WebGl2];

    pub fn name(self) -> &'static str {
        match self {
            Self::Metal => "metal",
            Self::WebGpu => "webgpu",
            Self::WebGl2 => "webgl2",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|backend| backend.name() == name)
    }

    /// The suffix of the upstream picture this backend is compared with.
    pub fn upstream_suffix(self) -> &'static str {
        match self {
            Self::Metal | Self::WebGpu => "webgpu",
            Self::WebGl2 => "webgl2",
        }
    }
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How the output of a scene is set up. The defaults are those of the upstream tests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setup {
    pub width: u32,
    pub height: u32,
    /// sRGB, opaque. Covers the whole output before the scene is drawn.
    pub background: [u8; 3],
    pub antialias: bool,
    /// Whether the main output has a depth buffer.
    pub depth: bool,
}

impl Setup {
    pub const DEFAULT: Self = Self {
        width: 128,
        height: 128,
        background: [0x10, 0x99, 0xbb],
        antialias: false,
        depth: false,
    };

    pub const fn sized(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            ..Self::DEFAULT
        }
    }
}

/// What really drew the picture. The harness fails a capture that reports another backend than the
/// one it asked for, so that a silent fallback cannot pass as the requested backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineInfo {
    pub backend: Backend,
    pub adapter: String,
}

/// A renderer that scenes can draw with. A new one is opened for every scene.
pub trait Engine: Sized {
    /// Shown in reports.
    const NAME: &'static str;
    /// Test doubles prove that the harness works; they can never pass a milestone.
    const IS_DOUBLE: bool = false;

    /// What scenes draw into.
    type Stage;

    fn open(backend: Backend) -> impl Future<Output = Result<Self, SceneError>>;

    fn info(&self) -> EngineInfo;

    fn stage(&mut self, setup: &Setup) -> impl Future<Output = Result<Self::Stage, SceneError>>;

    /// Renders the stage and reads it back: tightly packed RGBA8 with straight alpha, sRGB-encoded,
    /// first row at the top.
    fn capture(&mut self, stage: Self::Stage) -> impl Future<Output = Result<Frame, SceneError>>;
}

#[derive(Debug, thiserror::Error)]
pub enum SceneError {
    #[error("{backend} is not available: {message}")]
    Backend { backend: Backend, message: String },
    #[error("asset `{path}`: {message}")]
    Asset { path: String, message: String },
    #[error("capture: {0}")]
    Frame(#[from] FrameError),
    #[error("{0}")]
    Engine(String),
}

//! Draws one scene and describes the result. Shared by the native runner and the browser page.

use serde::{Deserialize, Serialize};

use crate::double::DoubleEngine;
use crate::engine::{Backend, Engine, SceneError};
use crate::frame::Frame;
use crate::manifest::Milestone;
use crate::scene::{Assets, Build, Scene, SceneContext};

/// Written next to the pixels of a capture and read back by the judge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureInfo {
    pub width: u32,
    pub height: u32,
    pub engine: String,
    pub is_double: bool,
    /// The backend that was really used.
    pub backend: Backend,
    pub adapter: String,
}

/// The outcome of drawing one scene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Record {
    Captured(CaptureInfo),
    Failed { message: String },
}

/// What a run covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suite {
    Milestone(Milestone),
    /// The scenes of the test double.
    Selftest,
}

impl Suite {
    pub fn from_name(name: &str) -> Option<Self> {
        if name == "selftest" {
            Some(Self::Selftest)
        } else {
            Milestone::from_name(name).map(Self::Milestone)
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Milestone(milestone) => milestone.name(),
            Self::Selftest => "selftest",
        }
    }

    /// The ids of the scenes that are written, whether or not the manifest lists them.
    pub fn registered(self) -> Vec<&'static str> {
        match self {
            Self::Milestone(m) => crate::scenes::of(m).iter().map(|scene| scene.id).collect(),
            Self::Selftest => crate::double::SCENES.iter().map(|scene| scene.id).collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Scene,
    Control,
}

/// `None` when the scene, or the asked variant of it, has not been written.
pub async fn capture(
    suite: Suite,
    id: &str,
    variant: Variant,
    backend: Backend,
    assets: Assets,
) -> Option<Result<(CaptureInfo, Frame), SceneError>> {
    match suite {
        Suite::Milestone(milestone) => {
            draw(crate::scenes::of(milestone), id, variant, backend, assets).await
        }
        Suite::Selftest => {
            draw::<DoubleEngine>(crate::double::SCENES, id, variant, backend, assets).await
        }
    }
}

async fn draw<E: Engine>(
    scenes: &[Scene<E>],
    id: &str,
    variant: Variant,
    backend: Backend,
    assets: Assets,
) -> Option<Result<(CaptureInfo, Frame), SceneError>> {
    let scene = scenes.iter().find(|scene| scene.id == id)?;
    let build = match variant {
        Variant::Scene => scene.build,
        Variant::Control => scene.control?,
    };
    Some(draw_with(scene, build, backend, assets).await)
}

async fn draw_with<E: Engine>(
    scene: &Scene<E>,
    build: Build<E>,
    backend: Backend,
    assets: Assets,
) -> Result<(CaptureInfo, Frame), SceneError> {
    let mut engine = E::open(backend, &assets).await?;
    let stage = engine.stage(&scene.setup).await?;
    let mut context = SceneContext { stage, assets };
    build(&mut context).await?;
    let frame = engine.capture(context.stage).await?;
    let info = engine.info();
    let info = CaptureInfo {
        width: frame.width(),
        height: frame.height(),
        engine: E::NAME.to_owned(),
        is_double: E::IS_DOUBLE,
        backend: info.backend,
        adapter: info.adapter,
    };
    Ok((info, frame))
}

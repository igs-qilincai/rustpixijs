//! How a scene is written and what it can use.

use std::future::Future;
use std::path::{Component, Path};
use std::pin::Pin;

use crate::engine::{ActiveEngine, Engine, SceneError, Setup};

/// Where upstream keeps the expected pictures. Scenes cannot read them.
pub const SNAPSHOTS: &str = "tests/visual/snapshots";

pub type SceneFuture<'a> = Pin<Box<dyn Future<Output = Result<(), SceneError>> + 'a>>;

pub type Build<E> = for<'a> fn(&'a mut SceneContext<E>) -> SceneFuture<'a>;

/// One picture to draw. Its id links it to an entry of the manifest, which holds the milestone, the
/// backends, the reference image and the limit.
pub struct Scene<E: Engine = ActiveEngine> {
    pub id: &'static str,
    pub setup: Setup,
    pub build: Build<E>,
    /// The same scene with the property under test reversed, so that it draws something. Needed when
    /// the expected picture is empty, see [`crate::manifest::Entry::control_min_diff`].
    pub control: Option<Build<E>>,
}

impl<E: Engine> Scene<E> {
    pub const fn new(id: &'static str, build: Build<E>) -> Self {
        Self {
            id,
            setup: Setup::DEFAULT,
            build,
            control: None,
        }
    }

    pub const fn setup(self, setup: Setup) -> Self {
        Self { setup, ..self }
    }

    pub const fn control(self, control: Build<E>) -> Self {
        Self {
            control: Some(control),
            ..self
        }
    }
}

pub struct SceneContext<E: Engine = ActiveEngine> {
    pub stage: E::Stage,
    pub assets: Assets,
}

/// Reads files of the upstream checkout: directly on the desktop, over HTTP from the test server in
/// the browser. Files of our own, such as fonts, are embedded with `include_bytes!` instead.
#[derive(Debug, Clone)]
pub struct Assets {
    #[cfg(not(target_arch = "wasm32"))]
    root: std::path::PathBuf,
}

impl Assets {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self { root: root.into() }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn from_server() -> Self {
        Self {}
    }

    /// The bytes of a file below `tests/visual/assets`, where most scenes get theirs.
    pub async fn load(&self, path: &str) -> Result<Vec<u8>, SceneError> {
        self.load_upstream(&format!("tests/visual/assets/{path}"))
            .await
    }

    /// The bytes of any file, for example `tests/utils/assets/textures/bunny.png`.
    pub async fn load_upstream(&self, path: &str) -> Result<Vec<u8>, SceneError> {
        let result = if is_allowed(path) {
            self.read(path).await
        } else {
            Err("is a reference picture or outside the upstream checkout".to_owned())
        };
        result.map_err(|message| SceneError::Asset {
            path: path.to_owned(),
            message,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(self.root.join(path)).map_err(|error| error.to_string())
    }

    #[cfg(target_arch = "wasm32")]
    async fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        crate::web::fetch(&format!("/reference/{path}")).await
    }
}

fn is_allowed(path: &str) -> bool {
    let parts: Option<Vec<_>> = Path::new(path)
        .components()
        .filter(|part| *part != Component::CurDir)
        .map(|part| match part {
            Component::Normal(name) => name.to_str().map(str::to_lowercase),
            _ => None,
        })
        .collect();
    // Lowercase, because the file system may not care about case.
    parts.is_some_and(|parts| !Path::new(&parts.join("/")).starts_with(SNAPSHOTS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_cannot_read_reference_pictures() {
        for path in [
            "tests/visual/assets/bunny.png",
            "tests/utils/assets/textures/bunny.png",
            "examples/assets/snake.png",
        ] {
            assert!(is_allowed(path), "{path}");
        }
        for path in [
            "tests/visual/snapshots/sprite-scene-ts-webgpu.png",
            "tests/visual//./Snapshots/sprite-scene-ts-webgpu.png",
            "tests/visual/assets/../snapshots/sprite-scene-ts-webgpu.png",
            "../secret",
            "/etc/hosts",
        ] {
            assert!(!is_allowed(path), "{path}");
        }
    }
}

//! How a scene is written and what it can use.

use std::future::Future;
use std::pin::Pin;

use crate::engine::{ActiveEngine, Engine, SceneError, Setup};

pub type SceneFuture<'a> = Pin<Box<dyn Future<Output = Result<(), SceneError>> + 'a>>;

pub type Build<E> = for<'a> fn(&'a mut SceneContext<E>) -> SceneFuture<'a>;

/// One picture to draw. Its id links it to an entry of the manifest, which holds the milestone, the
/// backends, the reference image and the limit.
pub struct Scene<E: Engine = ActiveEngine> {
    pub id: &'static str,
    pub setup: Setup,
    pub build: Build<E>,
    /// The same scene with the property under test reversed, so that it draws something. Needed when
    /// the expected picture is empty, see [`crate::manifest::Guard::Control`].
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
        self.read(path).await.map_err(|message| SceneError::Asset {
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

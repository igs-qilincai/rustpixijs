//! Where the harness finds its files.

use std::path::{Path, PathBuf};

use crate::engine::Backend;
use crate::manifest::{Baseline, Entry, Reference};
use crate::runner::Suite;
use crate::scene::SNAPSHOTS;

#[derive(Debug, Clone)]
pub struct Paths {
    root: PathBuf,
    reference: PathBuf,
}

impl Paths {
    /// The repository this crate was built from. `RPIXI_REFERENCE_DIR` overrides the directory that
    /// `scripts/fetch-reference.sh` fills.
    pub fn from_env() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let reference = std::env::var_os("RPIXI_REFERENCE_DIR")
            .map_or_else(|| root.join("reference"), PathBuf::from);
        Self::new(root, reference)
    }

    pub fn new(root: PathBuf, reference: PathBuf) -> Self {
        Self { root, reference }
    }

    pub fn harness(&self) -> PathBuf {
        self.root.join("tests/visual")
    }

    pub fn scene_manifest(&self) -> PathBuf {
        self.harness().join("scenes.toml")
    }

    pub fn test_manifest(&self) -> PathBuf {
        self.root.join("tests/upstream-tests.toml")
    }

    /// The checkout of upstream.
    pub fn upstream(&self) -> PathBuf {
        self.reference.join("pixijs")
    }

    pub fn snapshot(&self, id: &str, reference: Reference) -> PathBuf {
        self.upstream()
            .join(SNAPSHOTS)
            .join(format!("{id}-scene-ts-{}.png", reference.name()))
    }

    /// The directory that holds a suite's own files.
    pub fn suite(&self, suite: Suite) -> PathBuf {
        match suite {
            Suite::Milestone(milestone) => {
                self.harness().join("scenes").join(milestone.directory())
            }
            Suite::Selftest => self.harness().join("selftest"),
        }
    }

    pub fn baseline(&self, suite: Suite, entry: &Entry, backend: Backend) -> PathBuf {
        match entry.baseline {
            Baseline::Upstream => self.snapshot(&entry.id, entry.reference_for(backend)),
            Baseline::Own | Baseline::Excluded => self
                .suite(suite)
                .join("baselines")
                .join(format!("{}.png", entry.id)),
        }
    }
}

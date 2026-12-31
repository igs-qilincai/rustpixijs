//! Checks that the acceptance lists match the pinned upstream checkout one to one.

mod cases;
mod unit_tests;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

pub use cases::{case_names, number_property};
pub use unit_tests::{Handling, Platform, TestFile, TestManifest};

use crate::compare::accepts_blank;
use crate::engine::Backend;
use crate::frame::Frame;
use crate::manifest::{Baseline, DEFAULT_MAX_DIFF, Entry, Manifest};
use crate::paths::Paths;

/// Scenes that depend on how browsers rasterize fonts are replaced by pictures of our own (PLAN 4.1).
const TEXT_DIRECTORIES: [&str; 3] = ["text/", "text-html/", "text-split/"];

const VERSION: &str = "8.24.0";

#[derive(Debug, thiserror::Error)]
#[error("{}: {message}; run scripts/fetch-reference.sh", path.display())]
pub struct ReferenceError {
    path: PathBuf,
    message: String,
}

pub struct Upstream {
    paths: Paths,
    /// Paths of all test files, relative to the checkout.
    tests: Vec<String>,
    /// Paths of the scenes in scope, relative to the scene directory.
    scenes: Vec<String>,
}

impl Upstream {
    pub fn open(paths: &Paths) -> Result<Self, ReferenceError> {
        let root = paths.upstream();
        let fail = |message: String| ReferenceError {
            path: root.clone(),
            message,
        };
        let package = fs::read(root.join("package.json"))
            .map_err(|error| fail(format!("no upstream checkout ({error})")))?;
        let package: serde_json::Value =
            serde_json::from_slice(&package).map_err(|error| fail(error.to_string()))?;
        if package["version"] != VERSION {
            return Err(fail(format!("is not version {VERSION}")));
        }

        let io = |error: std::io::Error| fail(error.to_string());
        let mut tests = Vec::new();
        for directory in ["src", "tests"] {
            find_files(&root.join(directory), &root, ".test.ts", &mut tests).map_err(io)?;
        }
        let mut scenes = Vec::new();
        let scene_root = root.join("tests/visual/scenes");
        find_files(&scene_root, &scene_root, ".scene.ts", &mut scenes).map_err(io)?;
        scenes.retain(|scene| !TEXT_DIRECTORIES.iter().any(|d| scene.starts_with(d)));
        tests.sort();
        scenes.sort();
        Ok(Self {
            paths: paths.clone(),
            tests,
            scenes,
        })
    }

    pub fn tests(&self) -> &[String] {
        &self.tests
    }

    pub fn scenes(&self) -> &[String] {
        &self.scenes
    }

    /// Everything that is wrong with the scene list.
    pub fn check_scenes(&self, manifest: &Manifest) -> Vec<String> {
        let mut problems = manifest.problems();
        let listed: Vec<_> = manifest
            .scenes
            .iter()
            .filter_map(|entry| entry.source.as_deref())
            .collect();
        compare_lists("scene", &self.scenes, &listed, &mut problems);
        problems.extend(for_each_parallel(&manifest.scenes, |entry| {
            let mut problems = Vec::new();
            match &entry.source {
                Some(source) => {
                    self.check_scene(entry, source, &mut |message| {
                        problems.push(format!("{}: {message}", entry.id));
                    });
                }
                None => problems.push(format!("{}: has no upstream source", entry.id)),
            }
            problems
        }));
        problems
    }

    fn check_scene(&self, entry: &Entry, source: &str, problem: &mut impl FnMut(String)) {
        let path = self
            .paths
            .upstream()
            .join("tests/visual/scenes")
            .join(source);
        let Ok(text) = fs::read_to_string(path) else {
            return; // Already reported as unknown.
        };
        let limit = number_property(&text, "pixelMatch").unwrap_or(DEFAULT_MAX_DIFF);
        if entry.baseline == Baseline::Upstream && entry.max_diff != limit {
            problem(format!(
                "the upstream limit is {limit}, not {}",
                entry.max_diff
            ));
        }
        if entry.baseline == Baseline::Own && entry.max_diff > limit.min(DEFAULT_MAX_DIFF) {
            problem("pictures of our own must keep the common limit".to_owned());
        }
        if entry.baseline != Baseline::Upstream {
            return;
        }
        for backend in Backend::ALL {
            let snapshot = self.paths.snapshot(&entry.id, backend.upstream_suffix());
            let listed = entry.backends.contains(&backend);
            let reference = match fs::read(&snapshot) {
                Ok(bytes) => Frame::from_png(&bytes),
                Err(_) => {
                    if listed {
                        problem(format!("upstream has no picture for {backend}"));
                    }
                    continue;
                }
            };
            if !listed {
                if entry.reason.is_none() {
                    problem(format!("leaves out {backend} without a `reason`"));
                }
                continue;
            }
            match reference {
                Err(error) => problem(format!("the picture for {backend} is unreadable: {error}")),
                Ok(frame) => {
                    let background = [0x10, 0x99, 0xbb, 255];
                    if entry.guard.is_none() && accepts_blank(&frame, entry.max_diff, background) {
                        problem(format!(
                            "an empty picture would pass on {backend}: add a `guard`"
                        ));
                    }
                }
            }
        }
    }

    /// Everything that is wrong with the list of unit tests.
    pub fn check_tests(&self, manifest: &TestManifest) -> Vec<String> {
        let mut problems = Vec::new();
        let listed: Vec<_> = manifest
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        compare_lists("test file", &self.tests, &listed, &mut problems);
        for file in &manifest.files {
            let Ok(source) = fs::read_to_string(self.paths.upstream().join(&file.path)) else {
                continue; // Already reported as unknown.
            };
            file.check(&case_names(&source), &mut |message| {
                problems.push(format!("{}: {message}", file.path));
            });
        }
        problems
    }
}

/// Collects the results in the order of the items. Decoding all pictures on one thread takes long.
pub fn for_each_parallel<T: Sync, R: Send>(
    items: &[T],
    work: impl Fn(&T) -> Vec<R> + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let take = || {
        let index = next.fetch_add(1, Ordering::Relaxed);
        Some((index, work(items.get(index)?)))
    };
    let mut results: Vec<_> = thread::scope(|scope| {
        let threads = thread::available_parallelism().map_or(1, usize::from);
        let threads: Vec<_> = (0..threads)
            .map(|_| scope.spawn(|| std::iter::from_fn(take).collect::<Vec<_>>()))
            .collect();
        let join = |thread: thread::ScopedJoinHandle<'_, _>| {
            thread
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        };
        threads.into_iter().flat_map(join).collect()
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().flat_map(|(_, found)| found).collect()
}

fn compare_lists(what: &str, upstream: &[String], listed: &[&str], problems: &mut Vec<String>) {
    let expected: BTreeSet<_> = upstream.iter().map(String::as_str).collect();
    let mut seen = BTreeSet::new();
    for path in listed {
        if !seen.insert(*path) {
            problems.push(format!("{path}: listed more than once"));
        }
    }
    problems.extend(
        expected
            .difference(&seen)
            .map(|p| format!("{p}: missing {what}")),
    );
    problems.extend(
        seen.difference(&expected)
            .map(|p| format!("{p}: unknown {what}")),
    );
}

fn find_files(
    directory: &Path,
    root: &Path,
    suffix: &str,
    found: &mut Vec<String>,
) -> std::io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            find_files(&path, root, suffix, found)?;
        } else if path.to_string_lossy().ends_with(suffix)
            && let Ok(relative) = path.strip_prefix(root)
        {
            let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
            found.push(parts.join("/"));
        }
    }
    Ok(())
}

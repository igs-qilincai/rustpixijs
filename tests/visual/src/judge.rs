//! Compares the captures of a run with their references and writes the report.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::Serialize;

use crate::compare::{Outcome, compare, side_by_side};
use crate::engine::Backend;
use crate::frame::{Frame, FrameError};
use crate::manifest::{Baseline, Entry, Guard, Manifest, Milestone};
use crate::paths::Paths;
use crate::runner::{CaptureInfo, Record, Suite, Variant};

#[derive(Debug, thiserror::Error)]
pub enum JudgeError {
    #[error("{}: {error}", path.display())]
    Io { path: PathBuf, error: io::Error },
    #[error("{}: {error}", path.display())]
    Manifest {
        path: PathBuf,
        error: Box<toml::de::Error>,
    },
    #[error("{}: {error}", path.display())]
    Picture { path: PathBuf, error: FrameError },
    #[error("the manifest is inconsistent:\n{}", .0.join("\n"))]
    Inconsistent(Vec<String>),
    #[error("there is nothing to judge: no scene matches")]
    Nothing,
    #[error("{0}")]
    Refused(String),
}

/// The captures of one run: `<backend>/<id>.json` and the raw pixels next to it.
#[derive(Debug, Clone)]
pub struct CaptureStore {
    root: PathBuf,
}

impl CaptureStore {
    pub fn new(out: &Path) -> Self {
        Self {
            root: out.join("captures"),
        }
    }

    /// Removes what an earlier run left behind.
    pub fn clear(&self, backend: Backend) -> Result<(), JudgeError> {
        let path = self.root.join(backend.name());
        match fs::remove_dir_all(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(JudgeError::Io { path, error })
            }
            _ => Ok(()),
        }
    }

    fn path(&self, backend: Backend, id: &str, variant: Variant, extension: &str) -> PathBuf {
        let suffix = match variant {
            Variant::Scene => "",
            Variant::Control => "@control",
        };
        self.root
            .join(backend.name())
            .join(format!("{id}{suffix}.{extension}"))
    }

    pub fn save(
        &self,
        backend: Backend,
        id: &str,
        variant: Variant,
        record: &Record,
        pixels: Option<&Frame>,
    ) -> Result<(), JudgeError> {
        if let Some(frame) = pixels {
            write(&self.path(backend, id, variant, "rgba"), frame.rgba())?;
        }
        let json = serde_json::to_vec(record).unwrap_or_default();
        write(&self.path(backend, id, variant, "json"), &json)
    }

    /// Whether the outcome of a scene has been stored.
    pub fn contains(&self, backend: Backend, id: &str, variant: Variant) -> bool {
        self.path(backend, id, variant, "json").exists()
    }

    /// The picture, or why there is none.
    pub fn load(
        &self,
        backend: Backend,
        id: &str,
        variant: Variant,
    ) -> Result<(CaptureInfo, Frame), String> {
        let path = self.path(backend, id, variant, "json");
        let json = fs::read(path).map_err(|_| "was not captured".to_owned())?;
        let record = serde_json::from_slice(&json)
            .map_err(|error| format!("has an unreadable record: {error}"))?;
        let info: CaptureInfo = match record {
            Record::Captured(info) => info,
            Record::Failed { message } => return Err(message),
        };
        let rgba = fs::read(self.path(backend, id, variant, "rgba"))
            .map_err(|error| format!("has no pixels: {error}"))?;
        let frame = Frame::new(info.width, info.height, rgba)
            .map_err(|error| format!("has unusable pixels: {error}"))?;
        Ok((info, frame))
    }
}

/// One scene on one backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub id: String,
    pub backend: Backend,
    pub baseline: &'static str,
    pub limit: u32,
    pub different: Option<usize>,
    pub antialiased: usize,
    /// See [`Outcome::off`].
    pub off: usize,
    pub adapter: Option<String>,
    pub failures: Vec<String>,
    /// Expected, actual and difference side by side.
    pub picture: Option<String>,
}

impl Row {
    fn new(entry: &Entry, backend: Backend) -> Self {
        Self {
            id: entry.id.clone(),
            backend,
            baseline: match entry.baseline {
                Baseline::Upstream => "upstream",
                Baseline::Own => "self",
                Baseline::Excluded => "excluded",
            },
            limit: entry.max_diff,
            different: None,
            antialiased: 0,
            off: 0,
            adapter: None,
            failures: Vec::new(),
            picture: None,
        }
    }

    fn failed(self, failure: impl Into<String>) -> Self {
        Self {
            failures: vec![failure.into()],
            ..self
        }
    }

    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub suite: &'static str,
    /// Whether every backend and every scene of the suite was part of the run.
    pub complete: bool,
    pub passed: usize,
    pub failed: usize,
    pub excluded: usize,
    pub rows: Vec<Row>,
}

/// What to judge. Empty lists select everything.
#[derive(Debug, Clone)]
pub struct Selection {
    pub suite: Suite,
    pub backends: Vec<Backend>,
    pub scenes: Vec<String>,
}

impl Selection {
    pub fn has_backend(&self, backend: Backend) -> bool {
        self.backends.is_empty() || self.backends.contains(&backend)
    }

    fn has_scene(&self, id: &str) -> bool {
        self.scenes.is_empty() || self.scenes.iter().any(|scene| scene == id)
    }

    fn is_complete(&self) -> bool {
        self.scenes.is_empty() && Backend::ALL.into_iter().all(|b| self.has_backend(b))
    }
}

pub fn read_manifest(path: &Path) -> Result<Manifest, JudgeError> {
    let text = fs::read_to_string(path).map_err(|error| JudgeError::Io {
        path: path.to_owned(),
        error,
    })?;
    Manifest::parse(&text).map_err(|error| JudgeError::Manifest {
        path: path.to_owned(),
        error: Box::new(error),
    })
}

/// The entries of a suite: those of the shared manifest and those a milestone adds for itself in
/// `scenes/<milestone>/extra.toml`.
pub fn entries(paths: &Paths, suite: Suite) -> Result<Manifest, JudgeError> {
    let manifest = match suite {
        Suite::Selftest => read_manifest(&paths.suite(suite).join("scenes.toml"))?,
        Suite::Milestone(milestone) => {
            let shared = read_manifest(&paths.scene_manifest())?;
            let mut problems = shared.problems();
            let extra = extra_entries(paths, milestone)?;
            for entry in &extra.scenes {
                if shared.get(&entry.id).is_some() {
                    problems.push(format!("{}: is already in scenes.toml", entry.id));
                }
            }
            if !problems.is_empty() {
                return Err(JudgeError::Inconsistent(problems));
            }
            Manifest {
                scenes: shared
                    .scenes
                    .into_iter()
                    .filter(|entry| entry.milestone == milestone)
                    .chain(extra.scenes)
                    .collect(),
            }
        }
    };
    match manifest.problems() {
        problems if problems.is_empty() => Ok(manifest),
        problems => Err(JudgeError::Inconsistent(problems)),
    }
}

fn extra_entries(paths: &Paths, milestone: Milestone) -> Result<Manifest, JudgeError> {
    let path = paths.suite(Suite::Milestone(milestone)).join("extra.toml");
    if !path.exists() {
        return Ok(Manifest::default());
    }
    let extra = read_manifest(&path)?;
    let problems: Vec<_> = extra
        .scenes
        .iter()
        .filter(|entry| {
            entry.source.is_some()
                || entry.milestone != milestone
                || entry.baseline != Baseline::Own
        })
        .map(|entry| {
            format!(
                "{}: extra scenes have no source, belong to {} and use a picture of their own",
                entry.id,
                milestone.name()
            )
        })
        .collect();
    if problems.is_empty() {
        Ok(extra)
    } else {
        Err(JudgeError::Inconsistent(problems))
    }
}

/// The pictures a run has to produce on one backend.
pub fn jobs(
    paths: &Paths,
    selection: &Selection,
    backend: Backend,
) -> Result<Vec<(String, Variant)>, JudgeError> {
    if !selection.has_backend(backend) {
        return Ok(Vec::new());
    }
    Ok(entries(paths, selection.suite)?
        .scenes
        .iter()
        .filter(|entry| selection.has_scene(&entry.id) && entry.backends.contains(&backend))
        .flat_map(|entry| {
            let control = matches!(entry.guard, Some(Guard::Control { .. }));
            std::iter::once((entry.id.clone(), Variant::Scene))
                .chain(control.then(|| (entry.id.clone(), Variant::Control)))
        })
        .collect())
}

pub fn judge(paths: &Paths, selection: &Selection, out: &Path) -> Result<Summary, JudgeError> {
    let manifest = entries(paths, selection.suite)?;
    let unknown: Vec<_> = selection
        .scenes
        .iter()
        .filter(|id| manifest.get(id).is_none())
        .map(|id| format!("{id}: is not a scene of {}", selection.suite.name()))
        .collect();
    if !unknown.is_empty() {
        return Err(JudgeError::Inconsistent(unknown));
    }

    let report = out.join("report");
    if report.exists() {
        fs::remove_dir_all(&report).map_err(|error| JudgeError::Io {
            path: report.clone(),
            error,
        })?;
    }
    let store = CaptureStore::new(out);
    let registered: HashSet<_> = selection.suite.registered().into_iter().collect();
    let mut rows = Vec::new();
    for entry in &manifest.scenes {
        if !selection.has_scene(&entry.id) {
            continue;
        }
        for &backend in &entry.backends {
            if !selection.has_backend(backend) {
                continue;
            }
            rows.push(if registered.contains(entry.id.as_str()) {
                judge_scene(paths, selection.suite, entry, backend, &store, &report)?
            } else {
                Row::new(entry, backend).failed("the scene is not written yet")
            });
        }
    }
    let excluded = manifest
        .scenes
        .iter()
        .filter(|entry| entry.baseline == Baseline::Excluded)
        .count();
    if rows.is_empty() && excluded == 0 {
        return Err(JudgeError::Nothing);
    }
    let unlisted: Vec<_> = registered
        .iter()
        .filter(|id| manifest.get(id).is_none())
        .map(|id| format!("{id}: is written, but no manifest lists it"))
        .collect();
    if !unlisted.is_empty() {
        return Err(JudgeError::Inconsistent(unlisted));
    }

    let failed = rows.iter().filter(|row| !row.passed()).count();
    let summary = Summary {
        suite: selection.suite.name(),
        complete: selection.is_complete(),
        passed: rows.len() - failed,
        failed,
        excluded,
        rows,
    };
    let json = serde_json::to_vec_pretty(&summary).unwrap_or_default();
    write(&report.join("summary.json"), &json)?;
    write(&report.join("summary.md"), summary.to_markdown().as_bytes())?;
    Ok(summary)
}

fn judge_scene(
    paths: &Paths,
    suite: Suite,
    entry: &Entry,
    backend: Backend,
    store: &CaptureStore,
    report: &Path,
) -> Result<Row, JudgeError> {
    let row = Row::new(entry, backend);
    let (info, actual) = match store.load(backend, &entry.id, Variant::Scene) {
        Ok(capture) => capture,
        Err(message) => return Ok(row.failed(message)),
    };
    let row = Row {
        adapter: Some(info.adapter.clone()),
        ..row
    };
    if let Err(message) = check_origin(&info, suite, backend) {
        return Ok(row.failed(message));
    }
    let baseline = paths.baseline(suite, entry, backend);
    let expected = match fs::read(&baseline) {
        Ok(bytes) => Frame::from_png(&bytes),
        Err(_) => return Ok(row.failed("there is no reference picture")),
    };
    let expected = match expected {
        Ok(frame) => frame,
        Err(error) => return Ok(row.failed(format!("the reference is unreadable: {error}"))),
    };
    let control = match entry.guard {
        Some(Guard::Control { .. }) => match store.load(backend, &entry.id, Variant::Control) {
            Ok((info, frame)) => match check_origin(&info, suite, backend) {
                Ok(()) => Some(frame),
                Err(message) => return Ok(row.failed(format!("control: {message}"))),
            },
            Err(message) => return Ok(row.failed(format!("control: {message}"))),
        },
        _ => None,
    };

    let outcome = compare(
        &expected,
        &actual,
        entry.max_diff,
        entry.guard.as_ref(),
        control.as_ref(),
    );
    let picture = if outcome.failures.is_empty() {
        None
    } else {
        save_picture(report, backend, entry, &expected, &actual, &outcome)?
    };
    Ok(Row {
        different: outcome.different,
        antialiased: outcome.antialiased,
        off: outcome.off,
        failures: outcome.failures.iter().map(ToString::to_string).collect(),
        picture,
        ..row
    })
}

/// A capture only counts if the asked backend of a real engine made it.
fn check_origin(info: &CaptureInfo, suite: Suite, backend: Backend) -> Result<(), String> {
    if info.backend != backend {
        return Err(format!("was drawn with {} instead", info.backend));
    }
    if info.is_double && suite != Suite::Selftest {
        return Err(format!("was drawn by `{}`, not by rpixi", info.engine));
    }
    Ok(())
}

fn save_picture(
    report: &Path,
    backend: Backend,
    entry: &Entry,
    expected: &Frame,
    actual: &Frame,
    outcome: &Outcome,
) -> Result<Option<String>, JudgeError> {
    let name = format!("{}/{}.png", backend.name(), entry.id);
    let path = report.join(&name);
    let Some(picture) = side_by_side(expected, actual, outcome.diff.as_ref()) else {
        return Ok(None);
    };
    let png = picture.to_png().map_err(|error| JudgeError::Picture {
        path: path.clone(),
        error,
    })?;
    write(&path, &png)?;
    Ok(Some(name))
}

/// Stores the Metal capture of a scene as its reference picture.
pub fn bless(
    paths: &Paths,
    suite: Suite,
    id: &str,
    out: &Path,
    replace: bool,
) -> Result<PathBuf, JudgeError> {
    let refuse = |message: &str| Err(JudgeError::Refused(format!("{id}: {message}")));
    let manifest = entries(paths, suite)?;
    let Some(entry) = manifest.get(id) else {
        return refuse("is not in the manifest");
    };
    if entry.baseline != Baseline::Own {
        return refuse("does not use a picture of its own");
    }
    let path = paths.baseline(suite, entry, Backend::Metal);
    if path.exists() && !replace {
        return refuse("already has a picture, pass --replace to overwrite it");
    }
    let capture = CaptureStore::new(out).load(Backend::Metal, id, Variant::Scene);
    let frame = match capture {
        Ok((info, frame)) => match check_origin(&info, suite, Backend::Metal) {
            Ok(()) => frame,
            Err(message) => return refuse(&message),
        },
        Err(message) => return refuse(&message),
    };
    if frame.is_uniform() && !matches!(entry.guard, Some(Guard::Control { .. })) {
        return refuse("the picture is a single color");
    }
    let png = frame.to_png().map_err(|error| JudgeError::Picture {
        path: path.clone(),
        error,
    })?;
    write(&path, &png)?;
    Ok(path)
}

impl Summary {
    pub fn succeeded(&self) -> bool {
        self.failed == 0 && self.passed > 0
    }

    pub fn headline(&self) -> String {
        format!(
            "{}: {} passed, {} failed, {} scenes excluded{}",
            self.suite,
            self.passed,
            self.failed,
            self.excluded,
            if self.complete {
                ""
            } else {
                " (partial run, not an acceptance)"
            }
        )
    }

    pub fn to_markdown(&self) -> String {
        let mut text = format!("# {}\n", self.headline());
        for backend in Backend::ALL {
            let rows: Vec<_> = self.rows.iter().filter(|r| r.backend == backend).collect();
            if rows.is_empty() {
                continue;
            }
            let failed = rows.iter().filter(|row| !row.passed()).count();
            let adapters: HashSet<_> = rows.iter().filter_map(|r| r.adapter.as_deref()).collect();
            let mut adapters: Vec<_> = adapters.into_iter().collect();
            adapters.sort_unstable();
            _ = writeln!(
                text,
                "\n## {backend}: {} of {} passed\n\nAdapter: {}",
                rows.len() - failed,
                rows.len(),
                adapters.join(", ")
            );
            if failed > 0 {
                text.push_str("\n| Failed scene | Differs | Limit | Why |\n|---|---|---|---|\n");
            }
            for row in rows.iter().filter(|row| !row.passed()) {
                let different = row.different.map_or("-".to_owned(), |n| n.to_string());
                _ = writeln!(
                    text,
                    "| {} | {different} | {} | {} |",
                    row.id,
                    row.limit,
                    row.failures
                        .join("; ")
                        .replace('\n', " ")
                        .replace('|', "\\|")
                );
            }
        }
        let doubtful: Vec<_> = self
            .rows
            .iter()
            .filter(|row| row.passed() && row.off > row.limit as usize)
            .collect();
        if !doubtful.is_empty() {
            text.push_str(
                "\n## Passed, but look at them\n\nThe upstream measure accepts these pictures \
                 although many pixels are off by more than 16 levels.\n\n",
            );
            for row in doubtful {
                _ = writeln!(text, "- {} on {}: {} pixels", row.id, row.backend, row.off);
            }
        }
        text
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), JudgeError> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, bytes))
        .map_err(|error| JudgeError::Io {
            path: path.to_owned(),
            error,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const M1: Suite = Suite::Milestone(Milestone::M1);

    /// A run of one scene in a directory of its own.
    struct Fixture {
        root: PathBuf,
        paths: Paths,
        store: CaptureStore,
        entry: Entry,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("rpixi-judge-{}-{name}", std::process::id()));
            let manifest = Manifest::parse(
                r#"
                [[scene]]
                id = "sprite"
                source = "sprite/sprite.scene.ts"
                milestone = "M1"
                needs = "Sprite"
                backends = ["metal"]
                baseline = "upstream"
                max_diff = 100
                "#,
            );
            Self {
                paths: Paths::new(root.join("repository"), root.join("reference")),
                store: CaptureStore::new(&root),
                entry: manifest.unwrap().scenes.remove(0),
                root,
            }
        }

        fn add_reference(&self, picture: &Frame) {
            let path = self.paths.baseline(M1, &self.entry, Backend::Metal);
            write(&path, &picture.to_png().unwrap()).unwrap();
        }

        fn add_capture(&self, picture: &Frame, change: impl Fn(&mut CaptureInfo)) {
            let mut info = CaptureInfo {
                width: picture.width(),
                height: picture.height(),
                engine: "rpixi".to_owned(),
                is_double: false,
                backend: Backend::Metal,
                adapter: "test".to_owned(),
            };
            change(&mut info);
            let record = Record::Captured(info);
            self.store
                .save(
                    Backend::Metal,
                    "sprite",
                    Variant::Scene,
                    &record,
                    Some(picture),
                )
                .unwrap();
        }

        fn failures(&self) -> Vec<String> {
            let report = self.root.join("report");
            let entry = &self.entry;
            judge_scene(&self.paths, M1, entry, Backend::Metal, &self.store, &report)
                .unwrap()
                .failures
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.root);
        }
    }

    fn picture() -> Frame {
        Frame::filled(32, 32, [16, 153, 187, 255])
            .unwrap()
            .map(|x, _, color| if x < 16 { [255, 0, 0, 255] } else { color })
    }

    #[test]
    fn passes_the_expected_picture() {
        let fixture = Fixture::new("passes");
        fixture.add_reference(&picture());
        fixture.add_capture(&picture(), |_| {});
        assert_eq!(fixture.failures(), Vec::<String>::new());
    }

    #[test]
    fn fails_without_a_reference() {
        let fixture = Fixture::new("reference");
        fixture.add_capture(&picture(), |_| {});
        assert_eq!(fixture.failures(), ["there is no reference picture"]);

        let path = fixture.paths.baseline(M1, &fixture.entry, Backend::Metal);
        write(&path, b"not a picture").unwrap();
        assert!(fixture.failures()[0].starts_with("the reference is unreadable"));
    }

    #[test]
    fn fails_without_a_usable_capture() {
        let fixture = Fixture::new("capture");
        fixture.add_reference(&picture());
        assert_eq!(fixture.failures(), ["was not captured"]);

        fixture.add_capture(&picture(), |info| info.height = 31);
        assert!(fixture.failures()[0].starts_with("has unusable pixels"));
    }

    #[test]
    fn a_milestone_only_accepts_the_real_renderer_on_the_asked_backend() {
        let fixture = Fixture::new("origin");
        fixture.add_reference(&picture());
        fixture.add_capture(&picture(), |info| info.is_double = true);
        assert!(fixture.failures()[0].contains("not by rpixi"));

        fixture.add_capture(&picture(), |info| info.backend = Backend::WebGl2);
        assert_eq!(fixture.failures(), ["was drawn with webgl2 instead"]);
    }

    #[test]
    fn saves_a_picture_of_the_failure() {
        let fixture = Fixture::new("picture");
        fixture.add_reference(&picture());
        fixture.add_capture(&picture().map(|_, _, [r, g, b, a]| [b, g, r, a]), |_| {});
        assert_eq!(fixture.failures().len(), 1);
        let png = fs::read(fixture.root.join("report/metal/sprite.png")).unwrap();
        assert_eq!(Frame::from_png(&png).unwrap().size(), (104, 32));
    }

    #[test]
    fn scenes_that_are_not_written_fail() {
        let selection = Selection {
            suite: M1,
            backends: Vec::new(),
            scenes: vec!["no-such-scene".to_owned()],
        };
        let out = std::env::temp_dir();
        let error = judge(&Paths::from_env(), &selection, &out).unwrap_err();
        assert!(matches!(error, JudgeError::Inconsistent(_)), "{error}");
    }
}

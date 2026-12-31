//! The acceptance list: which scenes exist, when they are due and what they are compared with.

use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;

use crate::compare::{Limits, Strict};
use crate::engine::Backend;
use crate::parts::Unnoticed;

/// Limit of the upstream tests for scenes that do not set their own.
pub const DEFAULT_MAX_DIFF: u32 = 100;

macro_rules! milestones {
    ($($name:ident),+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
        #[allow(non_camel_case_types)]
        pub enum Milestone { $($name),+ }

        impl Milestone {
            pub const ALL: &'static [Self] = &[$(Self::$name),+];

            pub fn name(self) -> &'static str {
                match self { $(Self::$name => stringify!($name)),+ }
            }
        }
    };
}

milestones!(M0, M1, M2, M3, M4, M5, M6a, M6b, M8, M9);

impl Milestone {
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|milestone| milestone.name().eq_ignore_ascii_case(name))
    }

    /// Name of its directory below `scenes/`.
    pub fn directory(self) -> String {
        self.name().to_lowercase()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Baseline {
    /// The picture that upstream keeps for the backend.
    Upstream,
    /// `scenes/<milestone>/baselines/<id>.png`, shared by the three backends.
    #[serde(rename = "self")]
    Own,
    /// Not run.
    Excluded,
}

/// One of the two pictures upstream keeps for a scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reference {
    WebGpu,
    WebGl2,
}

impl Reference {
    /// The last part of its file name.
    pub fn name(self) -> &'static str {
        match self {
            Self::WebGpu => "webgpu",
            Self::WebGl2 => "webgl2",
        }
    }
}

impl From<Backend> for Reference {
    fn from(backend: Backend) -> Self {
        match backend {
            Backend::Metal | Backend::WebGpu => Self::WebGpu,
            Backend::WebGl2 => Self::WebGl2,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Lowercase file name of the upstream scene without `.scene.ts`; also names the pictures.
    pub id: String,
    /// Path below `tests/visual/scenes` upstream. Scenes of our own have none.
    pub source: Option<String>,
    pub milestone: Milestone,
    /// The features that decide the milestone; the latest one comes last.
    pub needs: String,
    pub backends: Vec<Backend>,
    pub baseline: Baseline,
    /// Backends that are compared with the upstream picture of another one.
    #[serde(default)]
    pub reference: BTreeMap<Backend, Reference>,
    pub max_diff: u32,
    /// Replaces [`Strict::default_for`].
    pub strict: Option<Strict>,
    /// See [`Limits::control`].
    pub control_min_diff: Option<u32>,
    /// What the limits cannot protect in the reference pictures.
    #[serde(default)]
    pub unnoticed: Unnoticed,
    pub reason: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default, rename = "scene")]
    pub scenes: Vec<Entry>,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.scenes.iter().find(|entry| entry.id == id)
    }

    /// Rules that hold without looking at the upstream sources.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut ids = HashSet::new();
        for entry in &self.scenes {
            if !ids.insert(&entry.id) {
                problems.push(format!("{}: listed more than once", entry.id));
            }
            entry.check(&mut |message: &str| problems.push(format!("{}: {message}", entry.id)));
        }
        problems
    }
}

impl Entry {
    /// The upstream picture that a backend is compared with.
    pub fn reference_for(&self, backend: Backend) -> Reference {
        let own = self.reference.get(&backend).copied();
        own.unwrap_or_else(|| backend.into())
    }

    pub fn limits(&self) -> Limits {
        Limits {
            max_diff: self.max_diff,
            strict: self.strict.unwrap_or(Strict::default_for(self.max_diff)),
            control: self.control_min_diff,
        }
    }

    fn check(&self, problem: &mut impl FnMut(&str)) {
        let has_reason = self.reason.as_deref().is_some_and(|r| !r.trim().is_empty());
        if self.needs.trim().is_empty() {
            problem("`needs` is empty");
        }
        if self.backends.iter().collect::<HashSet<_>>().len() != self.backends.len() {
            problem("a backend is listed twice");
        }
        if self.max_diff == 0 {
            problem("a limit of 0 pixels fails on any difference in rounding");
        }
        match self.baseline {
            Baseline::Upstream if self.backends.is_empty() => problem("runs on no backend"),
            Baseline::Upstream if self.source.is_none() => {
                problem("has no upstream source, so it needs a picture of its own");
            }
            Baseline::Own if self.backends.len() != Backend::ALL.len() => {
                problem("scenes with their own picture run on all three backends");
            }
            Baseline::Excluded if !self.backends.is_empty() => {
                problem("is excluded, but lists backends");
            }
            _ => {}
        }
        if self.baseline != Baseline::Upstream && !has_reason {
            problem("needs a `reason` for not using the upstream picture");
        }
        if self.source.is_none() && self.max_diff > DEFAULT_MAX_DIFF {
            problem("scenes of our own must keep the common limit");
        }
        if let Some(source) = &self.source
            && self.id != id_of_source(source)
        {
            problem("the id does not match the source");
        }
        let default = Strict::default_for(self.max_diff);
        if let Some(strict) = self.strict
            && (strict.tolerance > default.tolerance || strict.max_diff > default.max_diff)
            && !has_reason
        {
            problem("needs a `reason` for `strict` limits above the default");
        }
        if !self.reference.is_empty() && !has_reason {
            problem("needs a `reason` for comparing with the picture of another backend");
        }
        if !self.reference.is_empty() && self.baseline != Baseline::Upstream {
            problem("`reference` selects an upstream picture, but the scene does not use any");
        }
        for (backend, reference) in &self.reference {
            if !self.backends.contains(backend) {
                problem("`reference` names a backend the scene does not run on");
            }
            if *reference == Reference::from(*backend) {
                problem("`reference` repeats the default");
            }
        }
    }
}

/// `graphics/graphics-roundRect.scene.ts` becomes `graphics-roundrect`, as in the picture names.
pub fn id_of_source(source: &str) -> String {
    let name = source.rsplit('/').next().unwrap_or(source);
    name.strip_suffix(".scene.ts")
        .unwrap_or(name)
        .to_lowercase()
        .replace('.', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
        [[scene]]
        id = "graphics-roundrect"
        source = "graphics/graphics-roundRect.scene.ts"
        milestone = "M2"
        needs = "Graphics"
        backends = ["metal", "webgpu", "webgl2"]
        baseline = "upstream"
        max_diff = 100
        strict = { tolerance = 8, max_diff = 100 }
    "#;

    fn problems(change: impl Fn(&str) -> String) -> Vec<String> {
        Manifest::parse(&change(VALID)).unwrap().problems()
    }

    #[test]
    fn accepts_a_complete_entry() {
        assert_eq!(problems(str::to_owned), Vec::<String>::new());
    }

    #[test]
    fn rejects_inconsistent_entries() {
        let cases: [(&str, &str, &str); 11] = [
            ("id = \"graphics", "id = \"other", "does not match"),
            ("\"metal\", ", "\"webgpu\", ", "twice"),
            ("max_diff = 100\n", "max_diff = 0\n", "limit of 0"),
            ("\"upstream\"", "\"self\"", "`reason`"),
            ("\"upstream\"", "\"excluded\"", "lists backends"),
            ("needs = \"Graphics\"", "needs = \"\"", "`needs`"),
            ("max_diff = 100 }", "max_diff = 101 }", "above the default"),
            ("tolerance = 8", "tolerance = 17", "above the default"),
            (
                "strict",
                "reference = { webgl2 = \"webgpu\" }\nstrict",
                "`reason`",
            ),
            (
                "strict",
                "reference = { webgpu = \"webgpu\" }\nstrict",
                "repeats the default",
            ),
            (
                "\"webgl2\"]",
                "]\nreference = { webgl2 = \"webgpu\" }",
                "does not run on",
            ),
        ];
        for (from, to, expected) in cases {
            let found = problems(|text| text.replacen(from, to, 1));
            assert!(
                found.iter().any(|problem| problem.contains(expected)),
                "{to}: {found:?}"
            );
        }
        let twice = problems(|text| text.repeat(2));
        assert!(
            twice.iter().any(|p| p.contains("more than once")),
            "{twice:?}"
        );
    }

    #[test]
    fn rejects_unknown_values() {
        for (from, to) in [
            ("M2", "M7"),
            ("webgl2", "webgl1"),
            ("needs", "need"),
            ("strict", "loose"),
            ("strict", "reference = { webgl2 = \"metal\" }\nstrict"),
        ] {
            assert!(
                Manifest::parse(&VALID.replacen(from, to, 1)).is_err(),
                "{to}"
            );
        }
    }

    #[test]
    fn selects_the_picture_per_backend() {
        let text = VALID.replacen(
            "strict",
            "reference = { webgl2 = \"webgpu\" }\nreason = \"mirrored\"\nstrict",
            1,
        );
        let manifest = Manifest::parse(&text).unwrap();
        assert_eq!(manifest.problems(), Vec::<String>::new());
        let references = |text: &str| {
            let manifest = Manifest::parse(text).unwrap();
            Backend::ALL.map(|backend| manifest.scenes[0].reference_for(backend).name())
        };
        assert_eq!(references(VALID), ["webgpu", "webgpu", "webgl2"]);
        assert_eq!(references(&text), ["webgpu"; 3]);
    }

    #[test]
    fn strict_limits_follow_the_scene_unless_replaced() {
        let plain = VALID.replacen("strict = { tolerance = 8, max_diff = 100 }", "", 1);
        let strict = |text: &str| Manifest::parse(text).unwrap().scenes[0].limits().strict;
        let scene = plain.replacen("max_diff = 100", "max_diff = 650", 1);
        assert_eq!(
            strict(&scene),
            Strict {
                tolerance: 16,
                max_diff: 650
            }
        );
        assert_eq!(
            strict(VALID),
            Strict {
                tolerance: 8,
                max_diff: 100
            }
        );
    }

    #[test]
    fn own_scenes_cannot_raise_the_limit() {
        let text = VALID
            .replace("source = \"graphics/graphics-roundRect.scene.ts\"", "")
            .replace("\"upstream\"", "\"self\"\nreason = \"round pixels\"");
        assert!(Manifest::parse(&text).unwrap().problems().is_empty());
        let raised = text.replacen("max_diff = 100\n", "max_diff = 101\n", 1);
        assert_eq!(Manifest::parse(&raised).unwrap().problems().len(), 1);
    }
}

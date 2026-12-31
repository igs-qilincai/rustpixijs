//! The list of upstream unit tests and who ports them.

use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;

/// Work lines of PLAN 6.1, and W1b for this harness.
const OWNERS: [&str; 21] = [
    "W0", "W1b", "W1.5", "W2a", "W2b", "W2c", "W2d", "W2.5", "W3a", "W3b", "W3c", "W3d", "W3.5a",
    "W3.5b", "W4a", "W4b", "W4c", "W4d", "W4.5", "W5", "W6",
];

const MILESTONES: [&str; 11] = [
    "W0", "M0", "M1", "M2", "M3", "M4", "M5", "M6a", "M6b", "M8", "M9",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum Handling {
    /// Every case is ported.
    #[serde(rename = "port")]
    Port,
    /// The cases in `drop` are not ported.
    #[serde(rename = "partial")]
    Partial,
    #[serde(rename = "n/a")]
    NotApplicable,
}

impl Handling {
    pub fn name(self) -> &'static str {
        match self {
            Self::Port => "port",
            Self::Partial => "partial",
            Self::NotApplicable => "n/a",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Native,
    Web,
    Both,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestFile {
    pub path: String,
    /// The work line that ports the file, or answers for leaving it out.
    pub owner: String,
    pub milestone: String,
    pub handling: Handling,
    /// Where the ported cases run. Missing for `n/a`.
    pub platform: Option<Platform>,
    /// Number of cases upstream.
    pub cases: usize,
    /// Why nothing is ported.
    pub reason: Option<String>,
    /// Hints for porting.
    pub note: Option<String>,
    #[serde(default)]
    pub drop: Vec<Dropped>,
    /// Cases that another work line ports.
    #[serde(default)]
    pub deferred: Vec<Deferred>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dropped {
    pub cases: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deferred {
    pub cases: Vec<String>,
    pub owner: String,
    pub milestone: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestManifest {
    #[serde(default, rename = "test")]
    pub files: Vec<TestFile>,
}

impl TestManifest {
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    /// Kept cases per milestone and work line, with deferred cases counted where they are ported.
    pub fn kept_cases(&self) -> BTreeMap<(&str, &str), usize> {
        let mut kept = BTreeMap::new();
        for file in &self.files {
            let deferred: usize = file.deferred.iter().map(|d| d.cases.len()).sum();
            let own = file.kept().saturating_sub(deferred);
            *kept.entry((&*file.milestone, &*file.owner)).or_default() += own;
            for group in &file.deferred {
                *kept.entry((&*group.milestone, &*group.owner)).or_default() += group.cases.len();
            }
        }
        kept.retain(|_, count| *count > 0);
        kept
    }
}

impl TestFile {
    /// Number of cases that are ported, by whichever work line.
    pub fn kept(&self) -> usize {
        match self.handling {
            Handling::NotApplicable => 0,
            Handling::Port | Handling::Partial => {
                let dropped: usize = self.drop.iter().map(|d| d.cases.len()).sum();
                self.cases.saturating_sub(dropped)
            }
        }
    }

    pub(super) fn check(&self, upstream: &[String], problem: &mut impl FnMut(String)) {
        if self.cases != upstream.len() {
            problem(format!("has {} cases, not {}", upstream.len(), self.cases));
        }
        let has_reason = self.reason.as_deref().is_some_and(|r| !r.trim().is_empty());
        let not_applicable = self.handling == Handling::NotApplicable;
        if not_applicable != has_reason {
            problem("`n/a` needs a `reason`, others explain each dropped case".to_owned());
        }
        if not_applicable == self.platform.is_some() {
            problem("ported files have a `platform`, others do not".to_owned());
        }
        if (self.handling == Handling::Partial) == self.drop.is_empty() {
            problem("`drop` belongs to `partial`, and only there".to_owned());
        }
        if not_applicable && !self.deferred.is_empty() {
            problem("`n/a` leaves no case to defer".to_owned());
        }
        if self.handling != Handling::NotApplicable && self.kept() == 0 {
            problem("no case is left, so this is `n/a`".to_owned());
        }
        if self.drop.iter().any(|group| group.reason.trim().is_empty()) {
            problem("dropped cases need a `reason`".to_owned());
        }

        let mut mentioned = HashSet::new();
        let dropped = self.drop.iter().flat_map(|group| &group.cases);
        let deferred = self.deferred.iter().flat_map(|group| &group.cases);
        for case in dropped.chain(deferred) {
            if !upstream.contains(case) {
                problem(format!("has no case `{case}`"));
            }
            if !mentioned.insert(case) {
                problem(format!("mentions `{case}` twice"));
            }
        }

        let owners = self.deferred.iter().map(|group| &group.owner);
        for owner in owners.chain([&self.owner]) {
            if !OWNERS.contains(&owner.as_str()) {
                problem(format!("unknown work line `{owner}`"));
            }
        }
        let milestones = self.deferred.iter().map(|group| &group.milestone);
        for milestone in milestones.chain([&self.milestone]) {
            if !MILESTONES.contains(&milestone.as_str()) {
                problem(format!("unknown milestone `{milestone}`"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
        [[test]]
        path = "a.test.ts"
        owner = "W2a"
        milestone = "M1"
        handling = "partial"
        platform = "native"
        cases = 3

        [[test.drop]]
        cases = ["A > one"]
        reason = "checks a private field"

        [[test.deferred]]
        cases = ["A > two"]
        owner = "W4a"
        milestone = "M6a"
    "#;

    fn problems(from: &str, to: &str) -> Vec<String> {
        assert!(VALID.contains(from), "{from}");
        let manifest = TestManifest::parse(&VALID.replacen(from, to, 1)).unwrap();
        let upstream = ["A > one", "A > two", "A > three"].map(str::to_owned);
        let mut problems = Vec::new();
        manifest.files[0].check(&upstream, &mut |problem| problems.push(problem));
        problems
    }

    #[test]
    fn accepts_a_complete_entry() {
        assert_eq!(problems("", ""), Vec::<String>::new());
        let manifest = TestManifest::parse(VALID).unwrap();
        let kept: Vec<_> = manifest.kept_cases().into_iter().collect();
        assert_eq!(kept, [(("M1", "W2a"), 1), (("M6a", "W4a"), 1)]);
    }

    #[test]
    fn rejects_inconsistent_entries() {
        for (from, to, expected) in [
            ("cases = 3", "cases = 4", "has 3 cases"),
            ("A > one", "A > other", "has no case"),
            ("A > two", "A > one", "twice"),
            ("\"W2a\"", "\"W9\"", "unknown work line"),
            ("\"M6a\"", "\"M7\"", "unknown milestone"),
            ("\"partial\"", "\"port\"", "`drop` belongs"),
            ("\"partial\"", "\"n/a\"", "needs a `reason`"),
            ("platform = \"native\"", "", "`platform`"),
            ("checks a private field", " ", "dropped cases need"),
            (
                "\"A > one\"",
                "\"A > one\", \"A > two\", \"A > three\"",
                "no case is left",
            ),
        ] {
            let found = problems(from, to);
            assert!(
                found.iter().any(|p| p.contains(expected)),
                "{to}: {found:?}"
            );
        }
    }
}

//! The registry has to agree with `tests/demos.toml`.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::HashSet;
use std::path::Path;

use demos::list::List;

fn list() -> List {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/demos.toml");
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The order matters: it shows when a module carries the id of another one.
#[test]
fn every_group_has_the_demos_of_the_list() {
    let list = list().demo;
    let mut count = 0;
    for (group, demos) in demos::GROUPS {
        let expected: Vec<_> = list
            .iter()
            .filter(|entry| entry.group == *group)
            .map(|entry| entry.id.as_str())
            .collect();
        let found: Vec<_> = demos.iter().map(|demo| demo.id).collect();
        assert_eq!(found, expected, "{group}");
        count += found.len();
    }
    assert_eq!(count, list.len());
}

#[test]
fn every_id_is_unique() {
    let ids: HashSet<_> = demos::all().map(|demo| demo.id).collect();
    assert_eq!(ids.len(), demos::all().count());
}

#[test]
fn every_demo_gets_its_fonts() {
    let list = list();
    for entry in &list.demo {
        let fonts = list.fonts_of(entry);
        for family in &entry.fonts {
            let mut names = fonts.iter().filter_map(|(_, font)| font.family.as_ref());
            // One that only has some characters is registered under another name.
            let is_there = names.any(|name| name.ends_with(family.as_str()));
            assert!(is_there, "{}: {family}", entry.id);
        }
    }
    let entry = list.entry("events_order").unwrap();
    let fonts = list.fonts_of(entry);
    let find = |name: &str| fonts.iter().find(|(file, _)| file.contains(name)).unwrap();
    let (_, upright) = find("Arimo[wght]");
    assert_eq!(
        (upright.family.as_deref(), upright.weight),
        (Some("Arial"), None)
    );
    // It only has some characters, so it must not be found under the name of the font.
    let (_, partial) = find("NotoSansTC");
    assert_ne!(partial.family.as_deref(), Some("Arial"));
}

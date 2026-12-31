//! The registry has to agree with `tests/demos.toml`.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;

#[derive(Deserialize)]
struct List {
    demo: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    group: String,
}

fn list() -> Vec<Entry> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/demos.toml");
    let text = std::fs::read_to_string(path).unwrap();
    toml::from_str::<List>(&text).unwrap().demo
}

/// The order matters: it shows when a module carries the id of another one.
#[test]
fn every_group_has_the_demos_of_the_list() {
    let list = list();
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

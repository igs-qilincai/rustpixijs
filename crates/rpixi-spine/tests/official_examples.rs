//! Runs the adapter on Esoteric Software's example exports. They are not part of this repository, see EVALUATION.md for
//! how to get them. Without them these tests are reported as ignored.

use std::path::{Path, PathBuf};

use rpixi_core::interface::BlendMode;
use rpixi_spine::{Spine, SpineAtlas, SpineData, SpineError, SpineEventKind};

fn root() -> &'static Path {
    Path::new(option_env!("SPINE_EXAMPLES_DIR").unwrap_or(""))
}

fn read(path: impl AsRef<Path>) -> Vec<u8> {
    let path = root().join(path);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn text(path: impl AsRef<Path>) -> String {
    String::from_utf8(read(path)).expect("utf-8")
}

/// The straight alpha atlas of an example.
fn atlas(example: &str) -> Option<SpineAtlas> {
    let files = std::fs::read_dir(root().join(example).join("export")).ok()?;
    let mut paths: Vec<PathBuf> = files.map(|f| f.expect("entry").path()).collect();
    paths.sort();
    let path = paths.iter().find(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        name.ends_with(".atlas") && !name.contains("-pma") && !name.contains("-run")
    })?;
    Some(SpineAtlas::parse(&text(path)).expect("valid atlas"))
}

fn spineboy() -> SpineData {
    SpineData::from_skel(
        &read("spineboy/export/spineboy-pro.skel"),
        &atlas("spineboy").expect("atlas"),
    )
    .expect("loads")
}

type Drawn = Vec<(usize, usize, BlendMode, [f32; 4], Vec<[f32; 2]>)>;

fn drawn(spine: &mut Spine) -> Drawn {
    let mut parts = Vec::new();
    spine.for_each_slot(|m| parts.push((m.slot, m.page, m.blend, m.color, m.positions.to_vec())));
    parts
}

#[test]
#[cfg_attr(
    not(spine_examples),
    ignore = "needs the official Spine examples, set SPINE_EXAMPLES_DIR"
)]
fn both_formats_of_every_example_play_alike() {
    let mut examples: Vec<_> = std::fs::read_dir(root())
        .expect("examples")
        .map(|e| e.expect("entry").file_name())
        .collect();
    examples.sort();
    let (mut skeletons, mut animations) = (0, 0);
    for example in examples.iter().filter_map(|e| e.to_str()) {
        let Some(atlas) = atlas(example) else {
            continue;
        };
        for file in std::fs::read_dir(root().join(example).join("export")).expect("export") {
            let skel = file.expect("entry").path();
            if skel.extension().is_none_or(|e| e != "skel") {
                continue;
            }
            let binary = SpineData::from_skel(&read(&skel), &atlas)
                .unwrap_or_else(|e| panic!("{}: {e}", skel.display()));
            let json = SpineData::from_json(&text(skel.with_extension("json")), &atlas)
                .unwrap_or_else(|e| panic!("{}: {e}", skel.display()));
            skeletons += 1;
            for (animation, _) in binary.animations() {
                animations += 1;
                let [mut a, mut b] = [&binary, &json].map(|data| {
                    let mut spine = Spine::new(data);
                    spine.play(0, animation, true).expect("known animation");
                    for _ in 0..20 {
                        spine.update(65.0 / 4096.0);
                    }
                    spine
                });
                let (a, b) = (drawn(&mut a), drawn(&mut b));
                assert_eq!(a.len(), b.len(), "{} {animation}", skel.display());
                for (a, b) in a.iter().zip(&b) {
                    assert_eq!(
                        (a.0, a.1, a.2, a.4.len()),
                        (b.0, b.1, b.2, b.4.len()),
                        "{} {animation}",
                        skel.display()
                    );
                    let off =
                        a.4.iter()
                            .flatten()
                            .zip(b.4.iter().flatten())
                            .map(|(a, b)| (a - b).abs())
                            .fold(0.0, f32::max);
                    assert!(
                        off < 0.1,
                        "{} {animation} slot {}: {off}",
                        skel.display(),
                        a.0
                    );
                }
            }
        }
    }
    println!("{skeletons} skeletons, {animations} animations");
    assert!(
        skeletons > 30 && animations > 150,
        "only {skeletons} skeletons and {animations} animations"
    );
}

#[test]
#[cfg_attr(
    not(spine_examples),
    ignore = "needs the official Spine examples, set SPINE_EXAMPLES_DIR"
)]
fn an_export_from_another_version_says_so() {
    let dir = Path::new("spine-unity/whirlyblendmodes/import");
    let atlas =
        SpineAtlas::parse(&text(dir.join("whirlyblendmodes.atlas.txt"))).expect("valid atlas");
    let error = SpineData::from_json(&text(dir.join("whirlyblendmodes.json")), &atlas)
        .expect_err("3.7 export");
    assert_eq!(
        error,
        SpineError::UnsupportedVersion {
            found: "3.7.42-beta".into(),
            expected: "4.3"
        }
    );
}

#[test]
#[cfg_attr(
    not(spine_examples),
    ignore = "needs the official Spine examples, set SPINE_EXAMPLES_DIR"
)]
fn truncated_binaries_are_errors() {
    let (bytes, atlas) = (
        read("coin/export/coin-pro.skel"),
        atlas("coin").expect("atlas"),
    );
    for end in 0..bytes.len() {
        assert!(
            SpineData::from_skel(&bytes[..end], &atlas).is_err(),
            "cut at {end} of {}",
            bytes.len()
        );
    }
}

#[test]
#[cfg_attr(
    not(spine_examples),
    ignore = "needs the official Spine examples, set SPINE_EXAMPLES_DIR"
)]
fn corrupted_binaries_do_not_panic() {
    let mut seed = 1u32;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    let mut playable = 0;
    for (example, name) in [
        ("coin", "coin-pro"),
        ("diamond", "diamond-pro"),
        ("tank", "tank-pro"),
    ] {
        let (bytes, atlas) = (
            read(format!("{example}/export/{name}.skel")),
            atlas(example).expect("atlas"),
        );
        for _ in 0..200 {
            let mut bytes = bytes.clone();
            for _ in 0..=random(3) {
                let i = random(bytes.len());
                bytes[i] ^= 1 << random(8);
            }
            let Ok(data) = SpineData::from_skel(&bytes, &atlas) else {
                continue;
            };
            playable += 1;
            let mut spine = Spine::new(&data);
            for (animation, _) in data.animations() {
                spine.play(0, animation, true).expect("listed animation");
                spine.update(0.4);
                drawn(&mut spine);
                spine.visible_bounds();
            }
        }
    }
    assert!(
        playable > 100,
        "only {playable} of 600 corrupted files got past loading"
    );
}

#[test]
#[cfg_attr(
    not(spine_examples),
    ignore = "needs the official Spine examples, set SPINE_EXAMPLES_DIR"
)]
fn colors_do_not_depend_on_premultiplied_pages() {
    let skel = read("tank/export/tank-pro.skel");
    let premultiplied =
        SpineAtlas::parse(&text("tank/export/tank-pma.atlas")).expect("valid atlas");
    assert!(
        premultiplied
            .pages()
            .iter()
            .all(|page| page.premultiplied_alpha)
    );
    let [straight, premultiplied] = [atlas("tank").expect("atlas"), premultiplied].map(|atlas| {
        let data = SpineData::from_skel(&skel, &atlas).expect("loads");
        assert!(data.has_dark_tint());
        let mut spine = Spine::new(&data);
        spine.play(0, "shoot", false).expect("known animation");
        spine.update(0.3);
        let mut colors = Vec::new();
        spine.for_each_slot(|m| colors.push((m.slot, m.color, m.dark_color)));
        colors
    });
    assert!(straight.iter().any(|(_, _, dark)| dark.is_some()));
    assert_eq!(straight, premultiplied);
}

#[test]
#[cfg_attr(
    not(spine_examples),
    ignore = "needs the official Spine examples, set SPINE_EXAMPLES_DIR"
)]
fn spineboy_walks_on_the_ground() {
    let mut spine = Spine::new(&spineboy());
    let (_, cycle) = spine
        .data()
        .animations()
        .find(|(name, _)| *name == "walk")
        .expect("listed animation");
    spine.play(0, "walk", true).expect("known animation");
    let mut steps_in = |cycles: f32| {
        let mut steps = 0;
        for _ in 0..64 {
            spine.update(cycle * cycles / 64.0);
            steps += spine
                .drain_events()
                .filter(|e| matches!(&e.kind, SpineEventKind::Keyed(k) if k.name == "footstep"))
                .count();
        }
        steps
    };
    // Starts counting within a cycle, away from where it repeats.
    steps_in(0.3);
    let steps = [steps_in(1.0), steps_in(1.0)];
    assert!(steps[0] > 0 && steps[0] == steps[1], "{steps:?}");

    // The ground is y = 0, so he is above it except for what little his soles sink in.
    let bounds = spine.visible_bounds().expect("visible");
    let (above, below) = (-bounds.y, bounds.y + bounds.height);
    assert!(above > below.abs(), "{bounds:?}");
    let bone = |name: &str| {
        let index = spine.data().bones().position(|bone| bone == name);
        let transform = spine.bone_transform(index.expect(name)).expect(name);
        (transform.tx, transform.ty)
    };
    let (head, hip, foot) = (bone("head"), bone("hip"), bone("front-foot"));
    assert!(
        head.1 < hip.1 && hip.1 < foot.1,
        "{head:?}, {hip:?}, {foot:?}"
    );
    assert!(bounds.contains(head.0, head.1), "{head:?} in {bounds:?}");
}

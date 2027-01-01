//! Checks the adapter on small hand-written skeletons whose poses can be worked out on paper.

mod common;

use common::{ATLAS, SKELETON, atlas};
use rpixi_core::interface::{AlphaMode, BlendMode, ScaleMode, WrapMode};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;
use rpixi_spine::{
    KeyedEvent, Spine, SpineAtlas, SpineData, SpineError, SpineEvent, SpineEventKind,
};

fn spine() -> Spine {
    Spine::new(&SpineData::from_json(SKELETON, &atlas()).expect("valid skeleton"))
}

#[derive(Debug)]
struct Mesh {
    slot: usize,
    page: usize,
    blend: BlendMode,
    color: [f32; 4],
    dark_color: Option<[f32; 3]>,
    indices: usize,
    /// min x, min y, max x, max y
    extent: [f32; 4],
}

fn meshes(spine: &mut Spine) -> Vec<Mesh> {
    let mut meshes = Vec::new();
    spine.for_each_slot(|m| {
        assert_eq!(m.positions.len(), m.uvs.len());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
        let edge = |axis: usize, pick: fn(f32, f32) -> f32| {
            m.positions
                .iter()
                .map(|p| p[axis])
                .reduce(pick)
                .expect("vertices")
        };
        meshes.push(Mesh {
            slot: m.slot,
            page: m.page,
            blend: m.blend,
            color: m.color,
            dark_color: m.dark_color,
            indices: m.indices.len(),
            extent: [
                edge(0, f32::min),
                edge(1, f32::min),
                edge(0, f32::max),
                edge(1, f32::max),
            ],
        });
    });
    meshes
}

fn assert_near(actual: &[f32], expected: &[f32]) {
    let near = actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (a - e).abs() < 1e-3);
    assert!(near, "{actual:?} is not {expected:?}");
}

#[test]
fn geometry_comes_slot_by_slot_with_its_material() {
    let meshes = meshes(&mut spine());
    assert_eq!(meshes.iter().map(|m| m.slot).collect::<Vec<_>>(), [0, 2]);

    let [arm, clipped] = meshes.as_slice() else {
        panic!("two slots")
    };
    assert_eq!(
        (arm.page, arm.blend, arm.dark_color, arm.indices),
        (0, BlendMode::Normal, None, 6)
    );
    assert_near(
        &arm.color,
        &[128.0 / 255.0, 128.0 / 255.0, 0.0, 128.0 / 255.0],
    );
    // The bone sits 20 above the origin and its x axis points up, both of which are negative y here.
    assert_near(&arm.extent, &[6.0, -32.0, 14.0, -16.0]);

    assert_eq!((clipped.page, clipped.blend), (1, BlendMode::Add));
    assert_near(
        &clipped.dark_color.expect("two-color tint"),
        &[32.0 / 255.0, 64.0 / 255.0, 96.0 / 255.0],
    );
    // Not premultiplied, although the page is.
    assert_near(&clipped.color, &[1.0; 4]);
    assert_near(&clipped.extent, &[-4.0, -4.0, 4.0, 4.0]);
}

#[test]
fn atlas_pages_describe_their_textures() {
    let atlas = atlas();
    let [first, second] = atlas.pages() else {
        panic!("two pages")
    };
    assert_eq!(
        (first.path.as_str(), first.width, first.height),
        ("page.png", 64, 64)
    );
    let (clamp, repeat) = (WrapMode::ClampToEdge, WrapMode::Repeat);
    assert_eq!(first.style.wrap, [clamp; 3]);
    assert_eq!(second.style.wrap, [repeat, clamp, clamp]);
    assert_eq!(
        [first.alpha_mode(), second.alpha_mode()],
        [AlphaMode::PremultiplyOnUpload, AlphaMode::Premultiplied]
    );
}

#[test]
fn atlas_filters_are_split_into_texels_and_mipmaps() {
    use ScaleMode::{Linear, Nearest};
    for (names, expected) in [
        ("Linear, Nearest", (Linear, Nearest, None)),
        ("Nearest, Linear", (Nearest, Linear, None)),
        ("MipMap, Linear", (Linear, Linear, Some(Linear))),
        (
            "MipMapNearestNearest, Nearest",
            (Nearest, Nearest, Some(Nearest)),
        ),
        (
            "MipMapLinearNearest, Linear",
            (Linear, Linear, Some(Nearest)),
        ),
        (
            "MipMapNearestLinear, Linear",
            (Nearest, Linear, Some(Linear)),
        ),
        ("MipMapLinearLinear, Linear", (Linear, Linear, Some(Linear))),
    ] {
        let atlas = SpineAtlas::parse(&ATLAS.replace("Linear, Linear", names)).expect(names);
        let page = &atlas.pages()[0];
        let style = page.style;
        let mipmaps = page.mipmaps.then_some(style.mipmap_filter);
        let filters = (style.min_filter, style.mag_filter, mipmaps);
        assert_eq!(filters, expected, "{names}");
    }
}

#[test]
fn every_blend_mode_is_passed_on() {
    for (name, blend) in [
        ("normal", BlendMode::Normal),
        ("additive", BlendMode::Add),
        ("multiply", BlendMode::Multiply),
        ("screen", BlendMode::Screen),
    ] {
        let text = SKELETON.replace(r#""blend": "additive""#, &format!(r#""blend": "{name}""#));
        let data = SpineData::from_json(&text, &atlas()).expect(name);
        let clipped = meshes(&mut Spine::new(&data)).pop().expect("a mesh");
        assert_eq!((clipped.slot, clipped.blend), (2, blend));
    }
}

#[test]
fn bones_are_given_in_y_down_coordinates() {
    let spine = spine();
    let arm = spine.bone_transform(1).expect("active bone");
    assert_near(&[arm.tx, arm.ty], &[10.0, -20.0]);
    // Content hanging 5 below the bone's origin turns a quarter counterclockwise with it.
    let point = arm.apply(Point::new(0.0, 5.0));
    assert_near(&[point.x, point.y], &[15.0, -20.0]);
    let root = spine.bone_transform(0).expect("active bone");
    assert_near(&root.to_array(false), &Matrix::IDENTITY.to_array(false));
    assert_eq!(spine.bone_transform(99), None);
}

#[test]
fn gravity_pulls_down() {
    let mut spine = spine();
    for _ in 0..10 {
        spine.update(1.0 / 60.0);
    }
    let y = spine.bone_transform(2).expect("active bone").ty;
    assert!(y > 1.0, "hanging bone moved to {y}");
}

/// Otherwise, physics would take the way from the setup pose to the first pose for a movement.
#[test]
fn physics_start_in_the_pose_of_the_first_update() {
    let wave = r#"{ "rotate": [ {}, { "time": 1, "value": 90 } ] }"#;
    let far = r#"{ "translate": [ { "x": 50, "y": 20 } ] }"#;
    let skeleton = SKELETON.replace(wave, far);
    assert_ne!(skeleton, SKELETON);
    let data = SpineData::from_json(&skeleton, &atlas()).expect("valid skeleton");
    let mut spine = Spine::new(&data);
    spine.play(0, "wave", true).expect("an animation");
    // Without any time, they would not show what they started with.
    spine.update(1.0 / 60.0);
    let bone = spine.bone_transform(2).expect("active bone");
    assert_near(&[bone.tx], &[150.0]);
}

/// The bone lags behind the display object, so relative to it the bone moves the other way.
#[test]
fn physics_follows_the_display_object() {
    let hanging = |x: f32, y: f32| {
        let mut spine = spine();
        spine.update(1.0 / 60.0);
        spine.physics_translate(x, y);
        spine.update(1.0 / 60.0);
        let bone = spine.bone_transform(2).expect("active bone");
        [bone.tx, bone.ty]
    };
    let still = hanging(0.0, 0.0);
    let right = hanging(30.0, 0.0);
    let down = hanging(0.0, 30.0);
    let up = hanging(0.0, -30.0);
    assert!(right[0] < still[0] - 1.0, "{right:?} against {still:?}");
    assert!(down[1] < still[1] - 1.0, "{down:?} against {still:?}");
    assert!(up[1] > still[1] + 1.0, "{up:?} against {still:?}");
    assert_near(&[right[1], down[0]], &[still[1], still[0]]);
}

#[test]
fn bounds_and_hit_test() {
    let spine = spine();
    let Rectangle {
        x,
        y,
        width,
        height,
    } = spine.visible_bounds().expect("visible");
    assert_near(&[x, y, width, height], &[-4.0, -32.0, 18.0, 36.0]);
    assert_eq!(spine.hit_test(5.0, -5.0), Some(4));
    assert_eq!(spine.hit_test(5.0, 5.0), None);
}

#[test]
fn transparent_skeletons_have_no_visible_bounds() {
    let mut spine = spine();
    let original = spine.visible_bounds().expect("visible geometry");
    for alpha in [0.0, -0.5] {
        spine.set_color([1.0, 1.0, 1.0, alpha]);
        assert!(meshes(&mut spine).is_empty());
        assert_eq!(spine.visible_bounds(), None);
        assert_eq!(spine.hit_test(5.0, -5.0), Some(4));
    }
    spine.set_color([0.0, 0.0, 0.0, 0.5]);
    assert_eq!(spine.visible_bounds(), Some(original));
    assert!(!meshes(&mut spine).is_empty());
}

#[test]
fn skins_are_worn_together() {
    let mut spine = spine();
    spine.set_skins(&["small hat"]).expect("known skin");
    let hat = |spine: &mut Spine| meshes(spine).pop().map(|m| (m.slot, m.blend, m.extent));
    let (slot, blend, extent) = hat(&mut spine).expect("a hat");
    assert_eq!((slot, blend), (3, BlendMode::Screen));
    assert_near(&extent, &[-4.0, -44.0, 4.0, -36.0]);

    spine
        .set_skins(&["small hat", "big hat"])
        .expect("known skins");
    assert_near(
        &hat(&mut spine).expect("a hat").2,
        &[-40.0, -44.0, 40.0, -36.0],
    );

    spine.set_skins(&[]).expect("no skins");
    assert_eq!(hat(&mut spine).map(|h| h.0), Some(2));
    assert_eq!(
        spine.set_skins(&["scarf"]),
        Err(SpineError::UnknownSkin("scarf".into()))
    );
}

#[test]
fn animations_move_reorder_and_report_events() {
    let mut spine = spine();
    spine.play(0, "swap", false).expect("known animation");
    for _ in 0..5 {
        spine.update(0.25);
    }
    assert_near(&[spine.bone_transform(1).expect("active bone").tx], &[20.0]);
    assert_eq!(spine.draw_order(), [1, 2, 0, 3, 4]);
    assert_eq!(
        meshes(&mut spine)
            .iter()
            .map(|m| m.slot)
            .collect::<Vec<_>>(),
        [2, 0]
    );

    let events: Vec<_> = spine
        .drain_events()
        .inspect(|e| assert_eq!((e.track, e.animation.as_str()), (0, "swap")))
        .map(|e| e.kind)
        .collect();
    let step = KeyedEvent {
        name: "step".into(),
        time: 0.5,
        int: 7,
        float: 1.5,
        string: "left".into(),
        audio_path: "step.wav".into(),
        volume: 0.5,
        balance: -0.5,
    };
    assert_eq!(
        events,
        [
            SpineEventKind::Start,
            SpineEventKind::Keyed(step),
            SpineEventKind::Complete
        ]
    );
    assert_eq!(spine.drain_events().count(), 0);
}

#[test]
fn track_commands_keep_the_latest_events_even_without_an_update() {
    let mut spine = spine();
    let limit = Spine::MAX_PENDING_EVENTS;
    assert_eq!(limit, 1024);
    for track in 0..limit {
        spine.play(track, "swap", true).expect("known animation");
    }
    assert_eq!(spine.dropped_events(), 0);
    spine.queue(limit, "wave", false, 0.0).expect("empty track");
    assert_eq!(spine.dropped_events(), 1);
    spine.stop(limit + 1, 0.0).expect("empty track");
    assert_eq!(spine.dropped_events(), 2);
    spine
        .play(limit + 2, "swap", true)
        .expect("known animation");
    assert_eq!(spine.dropped_events(), 3);
    let events: Vec<_> = spine.drain_events().collect();
    assert_eq!(events.len(), limit);
    assert!(events.iter().map(|event| event.track).eq(3..limit + 3));
    assert_eq!(spine.drain_events().count(), 0);
    assert_eq!(spine.dropped_events(), 3);
}

/// Plays the one second long "swap" with "wave" queued behind it and returns when that starts.
fn queued_start(mix: f32, delay: f32) -> f32 {
    const STEP: f32 = 1.0 / 64.0;
    let mut spine = spine();
    spine.set_default_mix(mix).expect("valid time");
    spine.play(0, "swap", false).expect("known animation");
    spine
        .queue(0, "wave", false, delay)
        .expect("known animation");
    for step in 1..200u8 {
        spine.update(STEP);
        let started = |e: SpineEvent| e.animation == "wave" && e.kind == SpineEventKind::Start;
        if spine.drain_events().any(started) {
            return f32::from(step) * STEP;
        }
    }
    panic!("never started");
}

#[test]
fn queued_animations_wait_for_their_delay() {
    for (mix, delay, expected) in [
        (0.0, 0.25, 0.25),
        (0.0, 1.5, 1.5),
        (0.5, 0.25, 0.25),
        (0.0, 0.0, 1.0),
        (0.25, 0.0, 0.75),
        (0.25, -0.25, 0.5),
    ] {
        let start = queued_start(mix, delay);
        assert!(
            (start - expected).abs() < 0.04,
            "mix {mix}, delay {delay}: {start}"
        );
    }
}

/// Where the arm is, between 10 in the setup pose and 20 at the end of "swap", half a second after something that takes a
/// second.
fn arm_after(act: impl FnOnce(&mut Spine)) -> f32 {
    let mut spine = spine();
    spine.play(0, "swap", false).expect("known animation");
    for _ in 0..8 {
        spine.update(0.25);
    }
    act(&mut spine);
    for _ in 0..8 {
        spine.update(1.0 / 16.0);
    }
    spine.bone_transform(1).expect("active bone").tx
}

#[test]
fn stopping_and_changing_animations_take_their_time() {
    let stop = |seconds| arm_after(|spine| spine.stop(0, seconds).expect("valid time"));
    let change = |mix| {
        arm_after(|spine| {
            spine.set_default_mix(mix).expect("valid time");
            spine.play(0, "wave", false).expect("known animation");
        })
    };
    assert_near(&[stop(0.0), change(0.0)], &[10.0, 10.0]);
    for half in [stop(1.0), change(1.0)] {
        assert!((half - 15.0).abs() < 1.0, "{half}");
    }
}

#[test]
fn replacing_an_animation_reports_its_end() {
    let mut spine = spine();
    spine.play(0, "swap", true).expect("known animation");
    spine.queue(0, "swap", true, 0.5).expect("known animation");
    spine.update(0.1);
    spine.stop(0, 0.0).expect("valid time");
    for _ in 0..3 {
        spine.update(0.1);
    }
    let kinds: Vec<_> = spine
        .drain_events()
        .map(|e| (e.animation, e.kind))
        .collect();
    for kind in [
        SpineEventKind::Start,
        SpineEventKind::Interrupt,
        SpineEventKind::End,
        SpineEventKind::Dispose,
    ] {
        assert!(
            kinds.contains(&("swap".into(), kind.clone())),
            "no {kind:?} in {kinds:?}"
        );
    }
}

#[test]
fn other_versions_are_rejected_by_name() {
    for version in [
        "3.8.99",
        "4.2.43",
        "4.30.1",
        "4.4.00-beta",
        "5.0.0",
        "nonsense",
        "",
    ] {
        let text = SKELETON.replace("4.3.00", version);
        let error = SpineData::from_json(&text, &atlas()).expect_err(version);
        assert_eq!(
            error,
            SpineError::UnsupportedVersion {
                found: version.into(),
                expected: "4.3"
            }
        );
        let found = if version.is_empty() {
            "of unknown version"
        } else {
            version
        };
        assert_eq!(
            error.to_string(),
            format!(
                "skeleton was exported with Spine {found}, but Spine 4.3 is needed: \
                 export it again with the Spine 4.3 editor"
            )
        );
    }
    let missing = SKELETON.replace(r#""spine": "4.3.00""#, "");
    assert!(matches!(
        SpineData::from_json(&missing, &atlas()),
        Err(SpineError::UnsupportedVersion { .. })
    ));
    for version in ["4.3", "4.3.17", "4.3-from-4.2"] {
        assert!(
            SpineData::from_json(&SKELETON.replace("4.3.00", version), &atlas()).is_ok(),
            "{version}"
        );
    }
}

/// The start of a binary export. Up to 3.8 the hash is a string, from 4.0 on it is 8 bytes.
fn binary_header(hash: &[u8], version: &str) -> Vec<u8> {
    let mut bytes = hash.to_vec();
    bytes.push(version.len() as u8 + 1);
    bytes.extend(version.bytes());
    for size in [-100.5f32, -7.25, 200.0, 300.5] {
        bytes.extend(size.to_be_bytes());
    }
    bytes.extend([0, 3, 5, b'r', b'o', b'o', b't', 0, 0, 0, 0]);
    bytes
}

#[test]
fn binary_exports_of_other_versions_are_rejected_by_name() {
    // The length plus one, then the text.
    let text_hash = b"\x1cq7ZKp2mXv+R9dYt/0LwNs4BgHcE";
    let no_hash = b"\0";
    let hash = b"\x8c\x1fE\xd2\x07\xb9a\x33";
    for (hash, version) in [
        (text_hash.as_slice(), "2.1.27"),
        (text_hash, "3.7.94"),
        (text_hash, "3.8.99"),
        (text_hash, "3.8-from-4.0.64"),
        (no_hash, "3.8.75"),
        (hash, "4.0.64"),
        (hash, "4.1.24"),
        (hash, "4.2.43"),
        (hash, "4.4.01-beta"),
    ] {
        let bytes = binary_header(hash, version);
        let error = SpineData::from_skel(&bytes, &atlas()).expect_err(version);
        assert_eq!(
            error,
            SpineError::UnsupportedVersion {
                found: version.into(),
                expected: "4.3"
            }
        );
        // The version is not reported when it is cut off itself, whatever comes before it.
        for end in 0..hash.len() + 1 + version.len() {
            let error = SpineData::from_skel(&bytes[..end], &atlas()).expect_err(version);
            assert!(
                matches!(error, SpineError::InvalidSkeleton(_)),
                "{version} cut at {end}: {error}"
            );
        }
    }
    // Readable as an old header, but no version.
    for version in ["", "3", "3.", "3.x", "9.9.9", "3.8\u{7}"] {
        let error = SpineData::from_skel(&binary_header(text_hash, version), &atlas());
        assert!(
            matches!(error, Err(SpineError::InvalidSkeleton(_))),
            "{version:?}: {error:?}"
        );
    }
}

#[test]
fn broken_input_is_an_error() {
    for end in 0..SKELETON.len() {
        assert!(
            SpineData::from_json(&SKELETON[..end], &atlas()).is_err(),
            "cut at {end}"
        );
    }
    assert!(SpineData::from_skel(&[], &atlas()).is_err());
    assert!(SpineData::from_skel(SKELETON.as_bytes(), &atlas()).is_err());

    let empty = SpineAtlas::parse("page.png\nsize: 64, 64\n").expect("a page without regions");
    let missing = SpineData::from_json(SKELETON, &empty).expect_err("no regions");
    assert!(
        matches!(missing, SpineError::MissingRegion { .. }),
        "{missing}"
    );
}

#[test]
fn corrupted_text_does_not_panic() {
    // Every fifth byte in turn becomes something that keeps most of the file readable.
    for (i, replacement) in (0..SKELETON.len())
        .step_by(5)
        .zip("9-0e.\"x]},1:".bytes().cycle())
    {
        let mut bytes = SKELETON.as_bytes().to_vec();
        bytes[i] = replacement;
        let Ok(data) = SpineData::from_json(&String::from_utf8_lossy(&bytes), &atlas()) else {
            continue;
        };
        let mut spine = Spine::new(&data);
        let names: Vec<_> = data.animations().map(|(name, _)| name.to_owned()).collect();
        for name in names {
            spine.play(0, &name, true).expect("listed animation");
            spine.update(0.6);
            meshes(&mut spine);
            spine.visible_bounds();
        }
    }
}

#[test]
fn odd_arguments_do_not_panic() {
    let mut spine = spine();
    assert_eq!(
        spine.play(0, "fly", true),
        Err(SpineError::UnknownAnimation("fly".into()))
    );
    assert!(spine.play(usize::MAX, "swap", true).is_err());
    assert!(spine.set_default_mix(f32::NAN).is_err());
    assert!(spine.stop(0, -1.0).is_err());
    spine.play(0, "swap", true).expect("known animation");
    for seconds in [f32::NAN, f32::INFINITY, -1.0, f32::MAX, 1e9, 0.1] {
        spine.update(seconds);
        spine.physics_translate(seconds, seconds);
        meshes(&mut spine);
        spine.visible_bounds();
        spine.hit_test(seconds, seconds);
    }
}

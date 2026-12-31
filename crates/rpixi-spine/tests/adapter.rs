//! Checks the adapter on small hand-written skeletons whose poses can be worked out on paper.

use rpixi_core::math::{Matrix, Point};
use rpixi_core::shapes::Rectangle;
use rpixi_spine::{
    BlendMode, KeyedEvent, Spine, SpineAtlas, SpineData, SpineError, SpineEventKind,
};

const ATLAS: &str = concat!(
    "page.png\n",
    "\tsize: 64, 64\n",
    "\tfilter: Linear, Linear\n",
    "quad\n",
    "\tbounds: 0, 0, 16, 16\n",
    "\n",
    "other.png\n",
    "\tsize: 32, 32\n",
    "\tfilter: Nearest, Nearest\n",
    "\tpma: true\n",
    "\trepeat: x\n",
    "second\n",
    "\tbounds: 0, 0, 16, 16\n",
);

const SKELETON: &str = r#"{
"skeleton": { "spine": "4.3.00" },
"bones": [
	{ "name": "root" },
	{ "name": "arm", "parent": "root", "x": 10, "y": 20, "rotation": 90 },
	{ "name": "hanging", "parent": "root", "x": 100, "y": 0 }
],
"slots": [
	{ "name": "arm", "bone": "arm", "attachment": "quad", "color": "ff800080" },
	{ "name": "clip", "bone": "root", "attachment": "clip" },
	{ "name": "clipped", "bone": "root", "attachment": "second", "blend": "additive", "dark": "204060" },
	{ "name": "hat", "bone": "root", "attachment": "hat", "blend": "screen" },
	{ "name": "box", "bone": "root", "attachment": "box" }
],
"constraints": [ { "type": "physics", "name": "hanging", "bone": "hanging", "y": 1, "gravity": 10 } ],
"skins": [
	{ "name": "default", "attachments": {
		"arm": { "quad": { "x": 4, "width": 16, "height": 8, "color": "80ffffff" } },
		"clip": { "clip": { "type": "clipping", "end": "clipped", "vertexCount": 4, "vertices": [ -4, -4, 4, -4, 4, 4, -4, 4 ] } },
		"clipped": { "second": { "width": 16, "height": 16 } },
		"box": { "box": { "type": "boundingbox", "vertexCount": 4, "vertices": [ 0, 0, 10, 0, 10, 10, 0, 10 ] } }
	} },
	{ "name": "small hat", "attachments": { "hat": { "hat": { "path": "quad", "y": 40, "width": 8, "height": 8 } } } },
	{ "name": "big hat", "attachments": { "hat": { "hat": { "path": "quad", "y": 40, "width": 80, "height": 8 } } } }
],
"events": { "step": { "int": 3, "float": 1.5, "string": "left", "audio": "step.wav", "volume": 0.5, "balance": -0.5 } },
"animations": {
	"swap": {
		"bones": { "arm": { "translate": [ {}, { "time": 1, "x": 10 } ] } },
		"drawOrder": [ { "offsets": [ { "slot": "arm", "offset": 2 } ] } ],
		"events": [ { "time": 0.5, "name": "step", "int": 7 } ]
	}
}
}"#;

fn atlas() -> SpineAtlas {
    SpineAtlas::parse(ATLAS).expect("valid atlas")
}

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

    assert_eq!((clipped.page, clipped.blend), (1, BlendMode::Additive));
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
    assert_eq!(
        (first.premultiplied_alpha, first.linear, first.repeat),
        (false, true, [false, false])
    );
    assert_eq!(
        (second.premultiplied_alpha, second.linear, second.repeat),
        (true, false, [true, false])
    );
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

#[test]
fn bounds_and_hit_test() {
    let mut spine = spine();
    let Rectangle {
        x,
        y,
        width,
        height,
    } = spine.bounds().expect("visible");
    assert_near(&[x, y, width, height], &[-4.0, -32.0, 18.0, 36.0]);
    assert_eq!(spine.hit_test(5.0, -5.0), Some(4));
    assert_eq!(spine.hit_test(5.0, 5.0), None);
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
        assert!(
            error.to_string().contains(if version.is_empty() {
                "unknown version"
            } else {
                version
            }),
            "{error}"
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
            spine.bounds();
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
        spine.bounds();
        spine.hit_test(seconds, seconds);
    }
}

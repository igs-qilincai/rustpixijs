//! Nodes with skeletons in a scene, drawn by a renderer that only writes down what it gets.

mod common;

use common::{ATLAS, SKELETON, atlas};
use rpixi_core::bounds::Bounds;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::testing::{DrawnElement, RecordingRenderer, Step};
use rpixi_core::interface::{
    BlendMode, FrameInput, FrameReport, MaterialId, NodeId, NodeKind, RenderOptions, Renderer,
    SceneError, SectionKind, TextureDescriptor, TextureId,
};
use rpixi_core::math::Point;
use rpixi_core::scene::{Scene, Sprite};
use rpixi_core::shapes::Rectangle;
use rpixi_spine::{BoundsOptions, SlotObjectOptions, Spine, SpineAtlas, SpineData, SpineError};

// Slots of the skeleton. The one between these has the outline for the clipped one.
const ARM: usize = 0;
const CLIPPED: usize = 2;
const HAT: usize = 3;
const BOX: usize = 4;

struct Stage {
    scene: Scene,
    root: NodeId,
    spine: NodeId,
    pages: Vec<TextureId>,
    renderer: RecordingRenderer,
}

impl Stage {
    fn new() -> Self {
        Self::with(SKELETON)
    }

    fn with(skeleton: &str) -> Self {
        let mut scene = Scene::new();
        let mut page = |size: u32| {
            let pixels = vec![255; (size * size * 4) as usize];
            let texture = scene
                .textures
                .create(TextureDescriptor::new(size, size), pixels);
            texture.expect("a texture")
        };
        let pages = vec![page(64), page(32)];
        let atlas = atlas().with_textures(pages.clone()).expect("two pages");
        let data = SpineData::from_json(skeleton, &atlas).expect("valid skeleton");
        let root = scene.create(NodeKind::Container);
        let spine = scene.create_view(Spine::new(&data));
        scene.add_child(root, spine).expect("a container");
        Self {
            scene,
            root,
            spine,
            pages,
            renderer: RecordingRenderer::new(),
        }
    }

    fn update(&mut self) -> FrameReport {
        let report = self.scene.update(&FrameInput {
            root: self.root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        let mut frame = self.scene.render_frame().expect("a frame");
        let options = RenderOptions::default();
        self.renderer.render(&mut frame, &options).expect("drawn");
        report
    }

    /// Returns whether everything was emitted again.
    fn frame(&mut self) -> bool {
        let report = self.update();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        !self.renderer.recording().full_reads.is_empty()
    }

    fn view(&mut self) -> &mut Spine {
        self.scene.view_mut(self.spine).expect("a skeleton")
    }

    fn element(&self, node: NodeId, key: usize) -> &DrawnElement {
        let mut elements = self.renderer.recording().elements();
        let found = elements.find(|element| element.node == node && element.key.0 == key as u64);
        found.unwrap_or_else(|| panic!("{node:?} draws no {key}"))
    }

    /// The slots that are drawn, `object` for anything else, and brackets around what is clipped.
    fn order(&self) -> Vec<String> {
        let steps = self.renderer.recording().steps.iter();
        steps
            .filter_map(|step| match step {
                Step::Element(element) if element.node == self.spine => {
                    Some(element.key.0.to_string())
                }
                Step::Element(_) => Some("object".to_owned()),
                Step::BeginSection {
                    kind: SectionKind::PolygonMask { points, .. },
                    ..
                } => Some(format!("[{}", points.len())),
                Step::EndSection { .. } => Some("]".to_owned()),
                _ => None,
            })
            .collect()
    }

    /// A node that is 2 wide and 1 high.
    fn object(&mut self) -> NodeId {
        let graphics = Graphics::new();
        graphics.rect(0.0, 0.0, 2.0, 1.0).fill([1.0; 4]);
        self.scene.create(graphics)
    }

    fn add(&mut self, slot: usize, child: NodeId, options: SlotObjectOptions) {
        Spine::add_slot_object(&mut self.scene, self.spine, slot, child, options).expect("added");
    }

    fn bounds(&mut self) -> Bounds {
        self.scene.local_bounds(self.spine).expect("a node")
    }
}

fn near(actual: &[[f32; 2]], expected: &[[f32; 2]]) -> bool {
    let mut pairs = actual.as_flattened().iter().zip(expected.as_flattened());
    actual.len() == expected.len() && pairs.all(|(a, b)| (a - b).abs() < 1e-3)
}

/// Cross-check the scene integration against explicit movement in skeleton space.
fn compare_physics(stage: &mut Stage, control: &mut Spine, x: f32, y: f32, degrees: f32) {
    let dt = 1.0 / 60.0;
    Spine::update_in_scene(&mut stage.scene, stage.spine, dt).unwrap();
    control.physics_translate(x, y);
    control.physics_rotate(0.0, 0.0, degrees);
    control.update(dt);
    let position = |spine: &Spine| {
        let bone = spine.bone_transform(2).unwrap();
        [bone.tx, bone.ty]
    };
    let actual = position(stage.view());
    let expected = position(control);
    assert!(near(&[actual], &[expected]), "{actual:?} != {expected:?}");
}

#[test]
fn physics_uses_the_current_skeleton_axes_and_shortest_turn() {
    let mut stage = Stage::new();
    let mut control = Spine::new(stage.view().data());
    let (root, node) = (stage.root, stage.spine);
    let mut check =
        |stage: &mut Stage, x, y, angle| compare_physics(stage, &mut control, x, y, angle);
    stage.scene.set_scale(root, (2.0, 4.0)).unwrap();
    stage
        .scene
        .set_rotation(root, std::f32::consts::FRAC_PI_2)
        .unwrap();
    stage.scene.set_position(root, (8.0, 5.0)).unwrap();
    stage.view().set_physics_inheritance(0.5, 2.0, 0.0).unwrap();
    check(&mut stage, 0.0, 0.0, 0.0);
    stage.scene.set_position(root, (-32.0, 29.0)).unwrap();
    check(&mut stage, 6.0, 20.0, 0.0);
    stage.scene.set_rotation(node, 80f32.to_radians()).unwrap();
    stage.view().set_physics_inheritance(0.5, 2.0, 0.5).unwrap();
    check(&mut stage, 0.0, 0.0, 0.0);
    // World angle changes from 170 to -170 degrees including the skew.
    stage
        .scene
        .set_rotation(node, (-265f32).to_radians())
        .unwrap();
    stage
        .scene
        .set_skew(node, (0.0, 10f32.to_radians()))
        .unwrap();
    check(&mut stage, 0.0, 0.0, 10.0);
}

#[test]
fn physics_ignores_teleports_and_singular_transforms() {
    let mut stage = Stage::new();
    let mut control = Spine::new(stage.view().data());
    let (root, node) = (stage.root, stage.spine);
    let mut at_rest = |stage: &mut Stage, x| {
        stage.scene.set_position(root, (x, 0.0)).unwrap();
        compare_physics(stage, &mut control, 0.0, 0.0, 0.0);
    };
    at_rest(&mut stage, 0.0);
    at_rest(&mut stage, 100.0);
    stage.view().set_physics_inheritance(1.0, 1.0, 1.0).unwrap();
    at_rest(&mut stage, 200.0);
    stage.view().reset_physics_transform();
    stage.scene.set_rotation(node, 1.0).unwrap();
    at_rest(&mut stage, 0.0);
    stage.scene.set_scale(root, (0.0, 0.0)).unwrap();
    at_rest(&mut stage, 800.0);
    stage.scene.set_scale(root, (1.0, 1.0)).unwrap();
    at_rest(&mut stage, 100.0);
    stage.view().set_physics_inheritance(0.0, 0.0, 0.0).unwrap();
    stage.view().set_physics_inheritance(1.0, 1.0, 1.0).unwrap();
    at_rest(&mut stage, 400.0);
    assert!(
        stage
            .view()
            .set_physics_inheritance(f32::NAN, 0.0, 0.0)
            .is_err()
    );
    assert!(Spine::update_in_scene(&mut stage.scene, root, 0.0).is_err());
    stage.scene.destroy(node).unwrap();
    assert!(Spine::update_in_scene(&mut stage.scene, node, 0.0).is_err());
}

#[test]
fn every_slot_becomes_an_element() {
    let mut stage = Stage::new();
    stage
        .scene
        .set_position(stage.spine, (100.0, 50.0))
        .expect("a node");
    stage.scene.set_alpha(stage.spine, 0.5).expect("a node");
    assert!(stage.frame());
    assert_eq!(stage.order(), ["0", "2"]);

    let arm = stage.element(stage.spine, ARM);
    assert_eq!(arm.texture, Some(stage.pages[0]));
    assert_eq!(arm.blend, BlendMode::Normal);
    let corners = [[114.0, 34.0], [114.0, 18.0], [106.0, 18.0], [106.0, 34.0]];
    assert!(
        corners
            .iter()
            .all(|corner| arm.positions.iter().any(|p| near(&[*p], &[*corner]))),
        "{:?}",
        arm.positions
    );
    // Of the slot, the attachment and the node.
    let half = 128.0 / 255.0;
    let expected = [half, half, 0.0, half * 0.5];
    let mut channels = arm.colors[0].iter().zip(expected);
    assert!(
        channels.all(|(a, b)| (a - b).abs() < 1e-3),
        "{:?}",
        arm.colors
    );

    let clipped = stage.element(stage.spine, CLIPPED);
    assert_eq!(clipped.texture, Some(stage.pages[1]));
    assert_eq!(clipped.blend, BlendMode::Add);
    // One slot has a dark color, so all are drawn with the same material. That keeps them in one batch.
    assert_eq!(clipped.material, MaterialId::TWO_COLOR);
    assert_eq!(
        clipped.extras,
        [32, 64, 96, 255].repeat(clipped.positions.len())
    );
    assert_eq!(arm.material, MaterialId::TWO_COLOR);
    assert_eq!(arm.extras, [0, 0, 0, 255].repeat(4));
}

#[test]
fn a_skin_activates_bones_before_the_next_animation_update() {
    let text = SKELETON
        .replace(
            r#""name": "arm", "parent""#,
            r#""name": "arm", "skin": true, "parent""#,
        )
        .replace(
            r#""name": "small hat""#,
            r#""name": "small hat", "bones": ["arm"]"#,
        );
    let mut stage = Stage::with(&text);
    stage.frame();
    assert_eq!(stage.order(), ["2"]);
    assert_eq!(stage.view().bone_transform(1), None);

    stage.view().play(0, "swap", false).expect("an animation");
    stage.view().set_skins(&["small hat"]).expect("known skin");
    let arm = stage.view().bone_transform(1).expect("active arm");
    assert!(near(&[[arm.tx, arm.ty]], &[[10.0, -20.0]]));
    stage.frame();
    assert_eq!(stage.order(), ["0", "2", "3"]);
    let positions = &stage.element(stage.spine, ARM).positions;
    assert!(positions.iter().any(|p| near(&[*p], &[[14.0, -16.0]])));

    stage.view().update(0.25);
    let arm = stage.view().bone_transform(1).expect("active arm");
    assert!((arm.tx - 12.5).abs() < 1e-3);
    let hanging = stage.view().bone_transform(2);
    stage.view().set_skins(&[]).expect("default skin");
    assert_eq!(stage.view().bone_transform(1), None);
    assert_eq!(stage.view().bone_transform(2), hanging);
    stage.frame();
    assert_eq!(stage.order(), ["2"]);
}

#[test]
fn two_colors_are_only_used_where_they_are_needed() {
    let mut stage = Stage::with(&SKELETON.replace(r#", "dark": "204060""#, ""));
    stage.frame();
    for slot in [ARM, CLIPPED] {
        let element = stage.element(stage.spine, slot);
        assert_eq!(element.material, MaterialId::DEFAULT);
        assert_eq!(element.extras, [0; 0]);
    }
    stage.view().set_two_color(true);
    assert!(stage.frame());
    assert_eq!(
        stage.element(stage.spine, ARM).material,
        MaterialId::TWO_COLOR
    );

    let mut stage = Stage::new();
    stage.view().set_two_color(false);
    stage.frame();
    assert_eq!(
        stage.element(stage.spine, CLIPPED).material,
        MaterialId::DEFAULT
    );
}

#[test]
fn moving_slots_are_updated_in_place() {
    let mut stage = Stage::with(&SKELETON.replace(r#""drawOrder""#, r#""unknown""#));
    stage
        .view()
        .play(0, "swap", false)
        .expect("known animation");
    stage.view().update(0.0);
    stage.frame();
    let before = stage.element(stage.spine, ARM).positions.clone();
    for _ in 0..4 {
        stage.view().update(0.25);
        assert!(!stage.frame());
    }
    let moved: Vec<_> = before.iter().map(|[x, y]| [x + 10.0, *y]).collect();
    let after = &stage.element(stage.spine, ARM).positions;
    assert!(near(after, &moved), "{after:?} is not {moved:?}");

    // Nothing at all happens without time.
    stage.frame();
    assert_eq!(stage.renderer.recording().changed_elements, 0);
}

#[test]
fn the_draw_order_changes_the_structure() {
    let mut stage = Stage::new();
    stage.frame();
    stage
        .view()
        .play(0, "swap", false)
        .expect("known animation");
    stage.view().update(0.0);
    assert!(stage.frame());
    assert_eq!(stage.order(), ["2", "0"]);
}

#[test]
fn clipped_meshes_change_their_triangles() {
    // The square turns below the outline, so its corners are cut off in another way.
    let turning = r#""bones": {
        "turning": { "rotate": [ {}, { "time": 1, "value": 90 } ] }, "arm""#;
    let skeleton = SKELETON
        .replace(r#""bones": { "arm""#, turning)
        .replace(
            r#"{ "name": "clipped", "bone": "root","#,
            r#"{ "name": "clipped", "bone": "turning","#,
        )
        .replace(
            r#"{ "name": "root" },"#,
            r#"{ "name": "root" }, { "name": "turning", "parent": "root", "x": 6 },"#,
        );
    let mut stage = Stage::with(&skeleton);
    stage.view().play(0, "swap", true).expect("known animation");
    stage.frame();
    let mut counts = Vec::new();
    for _ in 0..32 {
        stage.view().update(1.0 / 32.0);
        // Fails if an element does not fit what was emitted before.
        stage.frame();
        let element = stage.element(stage.spine, CLIPPED);
        let mut indices = element.indices.iter();
        assert!(indices.all(|index| (*index as usize) < element.positions.len()));
        counts.push(element.positions.len());
    }
    counts.sort_unstable();
    counts.dedup();
    assert!(counts.len() > 1, "always {counts:?} vertices");
}

#[test]
fn nodes_follow_their_slots() {
    let mut stage = Stage::new();
    let object = stage.object();
    stage
        .scene
        .set_position(object, (1.0, 2.0))
        .expect("a node");
    stage.add(ARM, object, SlotObjectOptions::default());
    assert_eq!(stage.scene.parent(object), Some(stage.spine));
    assert_eq!(stage.view().slot_object(ARM), Some(object));
    stage.frame();
    assert_eq!(stage.order(), ["0", "object", "2"]);
    // The bone is at 10, -20 and its x axis points up. The position of the node counts from there.
    let element = stage.element(object, 0);
    let xs = element
        .positions
        .iter()
        .map(|[x, _]| *x)
        .fold(0.0, f32::max);
    let ys = element
        .positions
        .iter()
        .map(|[_, y]| *y)
        .fold(0.0, f32::min);
    assert!(
        near(&[[xs, ys]], &[[13.0, -23.0]]),
        "{:?}",
        element.positions
    );
    // The alpha of the slot, but not that of its attachment or its color.
    let [red, _, _, alpha] = element.colors[0];
    assert!(
        red > 0.99 && (alpha - 128.0 / 255.0).abs() < 1e-3,
        "{:?}",
        element.colors
    );

    // They move with the bone.
    stage
        .view()
        .play(0, "swap", false)
        .expect("known animation");
    stage.view().update(1.0);
    stage.frame();
    assert_eq!(stage.order(), ["2", "0", "object"]);
    let element = stage.element(object, 0);
    let right = element
        .positions
        .iter()
        .map(|[x, _]| *x)
        .fold(0.0, f32::max);
    assert!((right - 23.0).abs() < 1e-3, "{:?}", element.positions);
}

#[test]
fn a_slot_can_tint_a_node_without_overwriting_its_color() {
    let mut stage = Stage::new();
    let object = stage.object();
    stage.scene.set_tint(object, [128, 255, 200]).unwrap();
    stage.scene.set_alpha(object, 0.5).unwrap();
    let options = SlotObjectOptions {
        follow_slot_color: true,
        ..SlotObjectOptions::default()
    };
    stage.add(ARM, object, options);
    stage.frame();
    // The attachment itself is only half red. It has no say in the color of the node.
    assert_eq!(stage.scene.drawn_tint(object), Some([128, 128, 0]));
    stage.view().set_color([0.5, 0.25, 1.0, 0.5]);
    assert!(!stage.frame());
    assert_eq!(stage.scene.drawn_tint(object), Some([63, 32, 0]));
    let alpha = stage.element(object, 0).colors[0][3];
    assert!((alpha - 0.25 * 128.0 / 255.0).abs() < 1e-5);

    stage.add(ARM, object, SlotObjectOptions::default());
    stage.frame();
    assert_eq!(stage.scene.drawn_tint(object), Some([128, 255, 200]));
    assert_eq!(stage.element(object, 0).colors[0][3], alpha);
    stage.add(ARM, object, options);
    stage.frame();
    Spine::remove_slot_object(&mut stage.scene, stage.spine, ARM).unwrap();
    stage.scene.add_child(stage.root, object).unwrap();
    stage.frame();
    assert_eq!(stage.scene.drawn_tint(object), Some([128, 255, 200]));
    assert_eq!(stage.element(object, 0).colors[0][3], 0.5);
}

#[test]
fn nodes_are_hidden_with_their_slots() {
    let mut stage = Stage::new();
    assert_eq!(stage.view().attachment_name(HAT), None);
    assert_eq!(stage.view().attachment_name(BOX), Some("box"));
    assert_eq!(stage.view().attachment_name(usize::MAX), None);
    let (object, follower) = (stage.object(), stage.object());
    // The slot has no attachment without the skin.
    stage.add(HAT, object, SlotObjectOptions::default());
    let options = SlotObjectOptions {
        follow_attachment: true,
        ..SlotObjectOptions::default()
    };
    stage.add(HAT, follower, options);
    assert_eq!(stage.scene.parent(object), None, "a slot has one node");
    stage.frame();
    assert_eq!(stage.order(), ["0", "2"]);
    stage.view().set_skins(&["small hat"]).expect("known skin");
    stage.frame();
    assert_eq!(stage.view().attachment_name(HAT), Some("hat"));
    assert_eq!(stage.order(), ["0", "2", "3", "object"]);

    stage.add(HAT, object, SlotObjectOptions::default());
    stage.view().set_skins(&[]).expect("no skin");
    stage.frame();
    assert_eq!(stage.order(), ["0", "2", "object"]);
    stage.view().set_color([1.0, 1.0, 1.0, 0.0]);
    stage.frame();
    assert_eq!(stage.order(), [""; 0]);
}

#[test]
fn nodes_change_slots_and_leave() {
    let mut stage = Stage::new();
    let object = stage.object();
    let none = SlotObjectOptions::default();
    stage.add(ARM, object, none);
    stage.add(BOX, object, none);
    assert_eq!(stage.view().slot_object(ARM), None);
    stage.frame();
    assert_eq!(stage.order(), ["0", "2", "object"]);

    let (scene, spine) = (&mut stage.scene, stage.spine);
    assert_eq!(Spine::remove_slot_object(scene, spine, ARM), Ok(None));
    assert_eq!(
        Spine::remove_slot_object(scene, spine, BOX),
        Ok(Some(object))
    );
    assert_eq!(scene.parent(object), None);
    stage.frame();
    assert_eq!(stage.order(), ["0", "2"]);

    // Somebody else takes it, or deletes it.
    stage.add(ARM, object, none);
    stage.frame();
    stage
        .scene
        .add_child(stage.root, object)
        .expect("a container");
    stage.frame();
    assert_eq!(stage.order(), ["0", "2", "object"]);
    assert_eq!(stage.view().slot_object(ARM), None);
    let other = stage.object();
    stage.add(ARM, other, none);
    stage.scene.destroy(other).expect("a node");
    stage.frame();
    assert_eq!(stage.order(), ["0", "2", "object"]);
    assert_eq!(stage.view().slot_object(ARM), None);
}

#[test]
fn nodes_in_impossible_places_are_errors() {
    let mut stage = Stage::new();
    let object = stage.object();
    let options = SlotObjectOptions::default();
    let (spine, root) = (stage.spine, stage.root);
    let mut add =
        |node, slot, child| Spine::add_slot_object(&mut stage.scene, node, slot, child, options);
    assert_eq!(
        add(spine, 99, object),
        Err(SpineError::UnknownSlot("99".into()))
    );
    assert!(matches!(
        add(root, 0, object),
        Err(SpineError::InvalidArgument(_))
    ));
    let inside_itself = Err(SpineError::Scene(SceneError::Cycle(root)));
    assert_eq!(add(spine, 0, root), inside_itself);
    assert_eq!(stage.scene.parent(object), None);
    stage.frame();
    assert_eq!(stage.order(), ["0", "2"]);
}

#[test]
fn clipping_reaches_the_nodes_in_its_slots() {
    let mut stage = Stage::new();
    let objects: Vec<_> = (0..5).map(|_| stage.object()).collect();
    for (slot, object) in objects.iter().enumerate() {
        stage.add(slot, *object, SlotObjectOptions::default());
    }
    stage.frame();
    // It starts after the slot with the outline and ends after the last slot, as for the meshes.
    let expected = [
        "0", "object", "object", "2", "[4", "object", "]", "object", "object",
    ];
    assert_eq!(stage.order(), expected);
    // The outline moves without anything being emitted again.
    let mut stage = Stage::with(&common::moving_clip());
    let object = stage.object();
    stage.add(CLIPPED, object, SlotObjectOptions::default());
    stage
        .view()
        .play(0, "swap", false)
        .expect("known animation");
    stage.view().update(0.0);
    stage.frame();
    stage.view().update(1.0);
    stage.frame();
    let mut steps = stage.renderer.recording().steps.iter();
    let points = steps.find_map(|step| match step {
        Step::BeginSection {
            kind: SectionKind::PolygonMask { points, .. },
            ..
        } => Some(points.iter().map(|point| [point.x, point.y]).collect()),
        _ => None,
    });
    let points: Vec<_> = points.expect("an outline");
    let expected = [[-3.0, 4.0], [5.0, 4.0], [5.0, -4.0], [-3.0, -4.0]];
    assert!(near(&points, &expected), "{points:?}");
}

/// Left, top, right and bottom.
#[track_caller]
fn check_bounds(stage: &mut Stage, [left, top, right, bottom]: [f32; 4]) {
    let bounds = stage.bounds();
    let corners = corners(&bounds);
    assert!(
        near(&corners, &[[left, top], [right, bottom]]),
        "{bounds:?}"
    );
}

const fn corners(bounds: &Bounds) -> [[f32; 2]; 2] {
    [
        [bounds.left(), bounds.top()],
        [bounds.right(), bounds.bottom()],
    ]
}

#[test]
fn bounds_are_those_of_the_boxes_or_of_whole_images() {
    let mut stage = Stage::new();
    check_bounds(&mut stage, [0.0, -10.0, 10.0, 0.0]);
    let hits = |stage: &mut Stage, x, y| {
        let hit = stage.scene.view_contains(stage.spine, Point::new(x, y));
        hit.expect("a node")
    };
    assert!(hits(&mut stage, 5.0, -5.0));
    assert!(!hits(&mut stage, 5.0, 5.0));

    // The image in the clipped slot is 16 wide and high, of which 8 are visible.
    let skeleton = SKELETON.replace(r#""attachment": "box""#, r#""attachment": null"#);
    let mut stage = Stage::with(&skeleton);
    check_bounds(&mut stage, [-8.0, -32.0, 14.0, 8.0]);
    stage.view().set_color([1.0, 1.0, 1.0, 0.0]);
    check_bounds(&mut stage, [-8.0, -32.0, 14.0, 8.0]);
    // They follow the animation.
    stage
        .view()
        .play(0, "swap", false)
        .expect("known animation");
    stage.view().update(1.0);
    check_bounds(&mut stage, [-8.0, -32.0, 24.0, 8.0]);
}

#[test]
fn sampled_bounds_follow_skins_and_clipping_but_include_transparent_images() {
    let source = SKELETON.replace("ff800080", "ff800000");
    let data = SpineData::from_json(&source, &atlas()).unwrap();
    let mut options = BoundsOptions::default();
    let check = |options, expected: [[f32; 2]; 2]| {
        let rect = data.sample_bounds(options).unwrap();
        let actual = [[rect.x, rect.y], [rect.right(), rect.bottom()]];
        assert!(near(&actual, &expected), "{actual:?} != {expected:?}");
    };
    check(options, [[-8.0, -32.0], [14.0, 8.0]]);
    options.clipping = true;
    check(options, [[-4.0, -32.0], [14.0, 4.0]]);
    options.skins = &["big hat", "small hat"];
    check(options, [[-4.0, -44.0], [14.0, 4.0]]);
    options.skins = &["small hat", "big hat"];
    check(options, [[-40.0, -44.0], [40.0, 4.0]]);
}

#[test]
fn clipped_mesh_bounds_accumulate_the_animated_outline() {
    let source = common::moving_clip()
        .replace(
            r#""second": { "width": 16, "height": 16 }"#,
            r#""second": { "type": "mesh", "uvs": [0,0, 1,0, 1,1, 0,1],
        "triangles": [0,1,2, 0,2,3], "vertices": [-8,-8, 8,-8, 8,8, -8,8], "hull": 4 }"#,
        )
        .replace(r#""attachment": "quad""#, r#""attachment": null"#);
    let data = SpineData::from_json(&source, &atlas()).unwrap();
    let options = BoundsOptions {
        animation: Some("swap"),
        time_step: 0.5,
        clipping: true,
        ..BoundsOptions::default()
    };
    let rect = data.sample_bounds(options).unwrap();
    let actual = [[rect.x, rect.y], [rect.right(), rect.bottom()]];
    assert!(near(&actual, &[[-4.0, -4.0], [4.5, 4.0]]), "{actual:?}");
}

#[test]
fn fixed_and_animation_bounds_preserve_pose_events_and_polygon_hit_testing() {
    let mut stage = Stage::new();
    check_bounds(&mut stage, [0.0, -10.0, 10.0, 0.0]);
    let spine = stage.view();
    spine.play(0, "wave", true).unwrap();
    spine.update(0.3);
    let previous = spine.bone_transform(2);
    let images = spine.visible_bounds();
    let options = BoundsOptions {
        animation: Some("swap"),
        time_step: 0.25,
        ..BoundsOptions::default()
    };
    let rect = spine.data().sample_bounds(options).unwrap();
    assert_eq!(spine.bone_transform(2), previous);
    assert_eq!(spine.drain_events().count(), 1);
    spine.set_fixed_bounds(Some(rect));
    assert_eq!(spine.visible_bounds(), images);
    // Samples at 0, 0.25, 0.5 and 0.75. The arm travels 10 units in one second.
    check_bounds(&mut stage, [-8.0, -32.0, 21.5, 8.0]);
    stage.view().update(0.2);
    stage.view().set_skins(&["big hat"]).unwrap();
    check_bounds(&mut stage, [-8.0, -32.0, 21.5, 8.0]);
    let rect = Rectangle::new(30.0, 0.0, 5.0, 6.0);
    stage.view().set_fixed_bounds(Some(rect));
    check_bounds(&mut stage, [30.0, 0.0, 35.0, 6.0]);
    assert_eq!(stage.view().hit_test(5.0, -5.0), Some(BOX));
    assert!(
        !stage
            .scene
            .view_contains(stage.spine, Point::new(5.0, -5.0))
            .unwrap()
    );
    stage.view().set_fixed_bounds(None);
    check_bounds(&mut stage, [0.0, -10.0, 10.0, 0.0]);
}

#[test]
fn sampling_rejects_unknown_names_and_degenerate_steps() {
    let mut stage = Stage::new();
    let data = stage.view().data();
    let options = BoundsOptions {
        animation: Some("swap"),
        ..BoundsOptions::default()
    };
    for time_step in [-1.0, 0.0, f32::NAN, f32::INFINITY, f32::MIN_POSITIVE] {
        assert!(matches!(
            data.sample_bounds(BoundsOptions {
                time_step,
                ..options
            }),
            Err(SpineError::InvalidArgument(_))
        ));
    }
    assert!(matches!(
        data.sample_bounds(BoundsOptions {
            animation: Some("gone"),
            ..options
        }),
        Err(SpineError::UnknownAnimation(_))
    ));
    assert!(matches!(
        data.sample_bounds(BoundsOptions {
            skins: &["gone"],
            ..options
        }),
        Err(SpineError::UnknownSkin(_))
    ));
    let source =
        r#"{"skeleton":{"spine":"4.3.00"},"bones":[{"name":"root"}],"animations":{"still":{}}}"#;
    let data = SpineData::from_json(source, &atlas()).unwrap();
    let options = BoundsOptions {
        animation: Some("still"),
        ..options
    };
    assert_eq!(data.sample_bounds(options).unwrap(), Rectangle::EMPTY);
}

#[test]
fn bounds_leave_out_what_the_atlas_has_cut_off() {
    // Of 16 pixels, 4 are missing on the left and 2 below. Turned images are stored lying down.
    for region in [
        "bounds: 0, 0, 10, 12\n\toffsets: 4, 2, 16, 16",
        "bounds: 0, 0, 10, 12\n\toffsets: 4, 2, 16, 16\n\trotate: 90",
    ] {
        let text = ATLAS.replacen("bounds: 0, 0, 16, 16", region, 1);
        let atlas = SpineAtlas::parse(&text).expect("valid atlas");
        let skeleton = SKELETON
            .replace(r#""attachment": "box""#, r#""attachment": null"#)
            .replace(r#""attachment": "second""#, r#""attachment": null"#)
            .replace(r#""rotation": 90"#, r#""rotation": 0"#);
        let data = SpineData::from_json(&skeleton, &atlas).expect("valid skeleton");
        let mut spine = Spine::new(&data);
        let mut drawn = Bounds::default();
        spine.for_each_slot(|mesh| {
            let positions = mesh.positions.as_flattened();
            drawn.add_vertex_data(positions, 0, positions.len(), None);
        });
        let bounds = rpixi_core::interface::View::bounds(&spine);
        assert!(
            near(&corners(&bounds), &corners(&drawn)),
            "{bounds:?} is not {drawn:?}"
        );
        // The bone is at 10, -20. The whole image would begin 4 pixels further left and 1 below.
        let expected = [[10.0, -23.0], [20.0, -17.0]];
        assert!(near(&corners(&bounds), &expected), "{bounds:?}");
    }
}

#[test]
fn skeletons_without_textures_are_reported() {
    let mut stage = Stage::new();
    let data = SpineData::from_json(SKELETON, &atlas()).expect("valid skeleton");
    let node = stage.scene.create_view(Spine::new(&data));
    stage
        .scene
        .add_child(stage.root, node)
        .expect("a container");
    let report = stage.update();
    let errors: Vec<_> = report
        .errors
        .iter()
        .map(|error| (error.node, error.to_string()))
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, Some(node));
    assert!(errors[0].1.contains("with_textures"), "{}", errors[0].1);
    assert_eq!(stage.order(), ["0", "2"], "the other one is still there");

    let few = atlas().with_textures(stage.pages[..1].to_vec());
    assert!(matches!(few, Err(SpineError::InvalidArgument(_))));
}

#[test]
fn a_skeleton_can_leave_and_return() {
    let mut stage = Stage::new();
    let sprite = stage.scene.create(Sprite::new(stage.pages[0]));
    stage.add(ARM, sprite, SlotObjectOptions::default());
    stage.frame();
    let before = stage.renderer.recording().clone();
    stage.scene.detach(stage.spine).expect("a node");
    stage.frame();
    assert_eq!(stage.order(), [""; 0]);
    stage
        .scene
        .add_child(stage.root, stage.spine)
        .expect("a container");
    stage.frame();
    let after = stage.renderer.recording();
    assert!(before.elements().eq(after.elements()));
}

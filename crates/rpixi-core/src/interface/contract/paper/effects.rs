//! Masks, filters and cached groups.

use std::rc::Rc;

use crate::interface::contract::views::{Part, Puppet, Row};
use crate::interface::contract::{Log, Stage};
use crate::interface::testing::{RecordingRenderer, Step};
use crate::interface::{
    CacheOptions, Effects, Filter, FilterProgram, Mask, MaskChannel, MaskMethod, NodeId, NodeKind,
    Payload, PipeId, SectionKind, Shader, ShaderSource, TextureDescriptor,
};
use crate::math::Matrix;
use crate::scene::Sprite;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn puppet(stage: &mut Stage, x: f32) -> NodeId {
    stage.add(Puppet::new("", &Default::default(), &[Part::new(0, x)]))
}

/// The steps between the begin and the end of the root group.
fn steps(stage: &Stage) -> Vec<String> {
    let steps = &stage.renderer.recording().steps;
    let steps = steps[1..steps.len() - 1].iter().map(|step| match step {
        Step::Element(element) => format!("draw {}", element.positions[0][0]),
        Step::BeginSection {
            kind,
            bounds,
            mask_bounds,
            ..
        } => {
            let bounds = [bounds, mask_bounds].map(|bounds| {
                let bounds = bounds.rectangle();
                format!("{}..{}", bounds.left(), bounds.right())
            });
            match kind {
                SectionKind::Mask {
                    method,
                    inverse,
                    channel,
                } => {
                    let channel = match channel {
                        MaskChannel::Red => "",
                        MaskChannel::Alpha => " of alpha",
                    };
                    format!("{method:?}{channel} {inverse} {}", bounds.join(" "))
                }
                SectionKind::Filter { filters } => {
                    format!("{} filters {}", filters.len(), bounds[0])
                }
                SectionKind::ColorMask { channels } => format!("{channels:?}"),
                _ => panic!("unexpected section"),
            }
        }
        Step::MaskReady => "ready".into(),
        Step::EndSection { .. } => "end".into(),
        Step::BeginGroup(_) => "group".into(),
        Step::EndGroup => "end group".into(),
        Step::Custom { .. } => "custom".into(),
        Step::Cache { bounds, .. } => {
            let bounds = bounds.rectangle();
            format!("cache {}..{}", bounds.left(), bounds.right())
        }
    });
    steps.collect()
}

#[test]
fn a_mask_is_drawn_before_what_it_masks_and_nowhere_else() {
    let mut stage = Stage::new();
    let descriptor = TextureDescriptor::new(1, 1);
    let texture = stage.scene.textures.create(descriptor, vec![0; 4]).unwrap();
    let sprite = stage.scene.create(Sprite::new(texture));
    stage.scene.add_child(stage.root, sprite).unwrap();
    let shape = puppet(&mut stage, 3.0);
    let a = puppet(&mut stage, 10.0);
    let b = puppet(&mut stage, 20.0);

    stage.scene.set_mask(a, Some(Mask::new(sprite))).unwrap();
    let mask = Mask {
        inverse: true,
        ..Mask::new(shape)
    };
    stage.scene.set_mask(b, Some(mask)).unwrap();
    stage.frame();
    assert_eq!(
        steps(&stage),
        [
            "Alpha false 10..20 0..1",
            "draw 0",
            "ready",
            "draw 10",
            "end",
            "Stencil true 0..0 0..0",
            "draw 3",
            "ready",
            "draw 20",
            "end"
        ]
    );

    // Moving the mask is no new structure. Both nodes can share one, even one without a parent.
    stage.move_to(shape, 1.0, 0.0);
    assert!(!stage.frame());
    let mask = Mask {
        method: Some(MaskMethod::Scissor),
        channel: MaskChannel::Alpha,
        ..Mask::new(shape)
    };
    stage.scene.set_mask(a, Some(mask)).unwrap();
    stage.scene.detach(shape).unwrap();
    assert!(stage.frame());
    assert_eq!(
        steps(&stage)[..3],
        ["draw 0", "Scissor of alpha false 10..20 4..14", "draw 4"]
    );
    stage.move_to(shape, 2.0, 0.0);
    assert!(!stage.frame());
    let steps_with_mask = steps(&stage);
    let drawn = steps_with_mask.iter().filter(|step| **step == "draw 5");
    assert_eq!(drawn.count(), 2);

    stage.scene.destroy(shape).unwrap();
    assert!(stage.frame());
    assert_eq!(steps(&stage), ["draw 0", "draw 10", "draw 20"]);
}

#[test]
fn masks_and_color_masks_can_change_later() {
    let mut stage = Stage::new();
    let shape = puppet(&mut stage, 3.0);
    let node = puppet(&mut stage, 10.0);
    stage.frame();
    assert_eq!(steps(&stage), ["draw 3", "draw 10"]);

    stage.scene.set_mask(node, Some(Mask::new(shape))).unwrap();
    assert!(stage.frame());
    let mask = ["Stencil false 0..0 0..0", "draw 3", "ready"];
    assert_eq!(steps(&stage), [&mask[..], &["draw 10", "end"]].concat());

    // The mask stays, whatever these effects say about it.
    for channels in [[true, false, true, true], [false; 4]] {
        let effects = Effects {
            color_mask: Some(channels),
            ..Effects::default()
        };
        stage.scene.set_effects(node, effects).unwrap();
        assert!(stage.frame());
        let color_mask = format!("{channels:?}");
        let expected = [&[&color_mask[..]], &mask[..], &["draw 10", "end", "end"]];
        assert_eq!(steps(&stage), expected.concat());
    }

    stage.scene.set_effects(node, Effects::default()).unwrap();
    stage.scene.set_mask(node, None).unwrap();
    assert!(stage.frame());
    assert_eq!(steps(&stage), ["draw 3", "draw 10"]);
}

#[test]
fn masks_can_come_and_go_with_other_nodes() {
    let mut stage = Stage::new();
    let node = puppet(&mut stage, 10.0);
    // Everything about the mask happens in another render group.
    let group = stage.container();
    stage.scene.set_render_group(group, true).unwrap();
    let around = stage.scene.create(NodeKind::Container);
    stage.scene.add_child(group, around).unwrap();
    let square = |x| Puppet::new("", &Default::default(), &[Part::new(0, x)]);
    let shape = stage.add_to(around, square(3.0));
    stage.scene.set_mask(node, Some(Mask::new(shape))).unwrap();
    stage.frame();
    let mask = |stage: &Stage| {
        let steps = steps(stage);
        let ready = steps.iter().position(|step| step == "ready");
        ready.map(|ready| steps[1..ready].join(", "))
    };
    assert_eq!(mask(&stage), Some("draw 3".into()));

    let part = stage.add_to(shape, square(4.0));
    stage.frame();
    assert_eq!(mask(&stage), Some("draw 3, draw 4".into()));
    // A hidden mask shows nothing of the node.
    stage.scene.set_visible(around, false).unwrap();
    stage.frame();
    assert_eq!(mask(&stage), Some(String::new()));
    stage.scene.set_visible(around, true).unwrap();
    stage.scene.destroy(part).unwrap();
    stage.frame();
    assert_eq!(mask(&stage), Some("draw 3".into()));
    // Without the mask, all of it is visible.
    stage.scene.destroy(around).unwrap();
    stage.frame();
    assert_eq!(mask(&stage), None);
    // Even if the mask was not drawn before.
    let hidden = stage.scene.create(NodeKind::Container);
    stage.scene.set_visible(hidden, false).unwrap();
    stage.scene.set_mask(node, Some(Mask::new(hidden))).unwrap();
    stage.frame();
    assert_eq!(mask(&stage), Some(String::new()));
    stage.scene.set_mask(node, None).unwrap();
    stage.frame();
    assert_eq!(mask(&stage), None);

    // The mask is drawn like any other node when nobody needs it any more.
    let shape = puppet(&mut stage, 5.0);
    stage.scene.set_mask(node, Some(Mask::new(shape))).unwrap();
    stage.frame();
    stage.scene.destroy(node).unwrap();
    stage.frame();
    assert_eq!(steps(&stage), ["group", "end group", "draw 5"]);
}

#[test]
fn a_view_can_place_a_mask_but_not_draw_it() {
    let mut stage = Stage::new();
    let parent = puppet(&mut stage, 0.0);
    let square = |x| Puppet::new("", &Log::default(), &[Part::new(0, x)]);
    let shape = stage.add_to(parent, square(3.0));
    let node = stage.add_to(parent, square(10.0));
    stage.scene.view_mut::<Puppet>(parent).unwrap().child = Some(shape);
    stage.scene.set_mask(node, Some(Mask::new(shape))).unwrap();
    stage.frame();
    let mask = ["Stencil false 0..0 0..0", "draw 8", "ready"];
    assert_eq!(
        steps(&stage),
        [&["draw 0"], &mask[..], &["draw 10", "end"]].concat()
    );
}

#[test]
fn a_mask_for_several_nodes_is_prepared_once() {
    let mut stage = Stage::new();
    let log = Log::default();
    let shape = Puppet::new("mask", &log, &[Part::new(0, 0.0)]);
    let shape = stage.scene.create_view(shape);
    for x in [10.0, 20.0] {
        let node = puppet(&mut stage, x);
        stage.scene.set_mask(node, Some(Mask::new(shape))).unwrap();
    }
    stage.frame();
    log.take();
    stage.scene.view_mut::<Puppet>(shape).unwrap().parts[0].x = 5.0;
    assert!(!stage.frame());
    // Its elements are there for each of them.
    let update = ["update mask"; 2];
    assert_eq!(
        log.take(),
        [&["prepare mask", "validate mask"][..], &update].concat()
    );
    assert_eq!(stage.renderer.recording().changed_elements, 2);
}

/// A map that a sprite moves, as for the displacement filter of PixiJS.
#[test]
fn a_filter_can_follow_a_node() {
    let mut stage = Stage::new();
    let group = stage.container();
    stage.scene.set_render_group(group, true).unwrap();
    let node = stage.add_to(
        group,
        Puppet::new("", &Default::default(), &[Part::new(0, 0.0)]),
    );
    // It is not drawn itself, and its parent moves as well.
    let around = stage.container();
    let map = stage.scene.create(NodeKind::Container);
    stage.scene.add_child(around, map).unwrap();
    stage.scene.set_visible(map, false).unwrap();
    let mut filters = [blur(), blur()];
    filters[1].follow = Some(map);
    let effects = Effects {
        filters: Some(filters.into()),
        ..Effects::default()
    };
    stage.scene.set_effects(node, effects.clone()).unwrap();
    let followed = |stage: &Stage| {
        let mut steps = stage.renderer.recording().steps.iter();
        steps.find_map(|step| match step {
            Step::BeginSection { followed, .. } => Some(followed.clone()),
            _ => None,
        })
    };
    let at = |x| Some(Matrix::new(1.0, 0.0, 0.0, 1.0, x, 0.0));
    stage.frame();
    assert_eq!(followed(&stage), Some(vec![None, at(0.0)]));

    // The transform leads to the render group of the filter, like the bounds.
    stage.move_to(stage.root, 1000.0, 0.0);
    stage.move_to(group, 100.0, 0.0);
    stage.move_to(around, 10.0, 0.0);
    stage.move_to(map, 1.0, 0.0);
    assert!(!stage.frame());
    assert_eq!(followed(&stage), Some(vec![None, at(-89.0)]));

    // It makes no difference what is around the root.
    let outside = stage.scene.create(NodeKind::Container);
    stage.move_to(outside, 500.0, 0.0);
    stage.scene.add_child(outside, stage.root).unwrap();
    stage.frame();
    assert_eq!(followed(&stage), Some(vec![None, at(-89.0)]));

    // A view can place it, also if all of it is hidden.
    let row = stage.add(Row::new(&Default::default()));
    stage.scene.set_visible(row, false).unwrap();
    for child in [around, map] {
        stage.scene.add_child(row, child).unwrap();
    }
    stage.frame();
    assert_eq!(followed(&stage), Some(vec![None, at(-89.0)]));
    stage.scene.add_child(row, around).unwrap();
    stage.frame();
    assert_eq!(followed(&stage), Some(vec![None, at(-99.0)]));

    stage.scene.destroy(map).unwrap();
    stage.frame();
    assert_eq!(followed(&stage), Some(vec![None, None]));
    let effects = Effects {
        filters: Some([blur()].into()),
        ..effects
    };
    stage.scene.set_effects(node, effects).unwrap();
    assert!(!stage.frame());
    assert_eq!(followed(&stage), Some(vec![]));
}

fn blur() -> Filter {
    Filter::new(FilterProgram::Pipe {
        pipe: PipeId("blur"),
        parameters: Payload::new(8.0_f32),
    })
}

fn filters(count: usize) -> Option<Rc<[Filter]>> {
    let shader = FilterProgram::Shader(Shader::new(ShaderSource::new("noise", "// WGSL")));
    Some([blur(), Filter::new(shader)][..count].into())
}

#[test]
fn filters_wrap_a_node_with_its_children() {
    let mut stage = Stage::new();
    let node = puppet(&mut stage, 0.0);
    stage.add_to(
        node,
        Puppet::new("", &Default::default(), &[Part::new(0, 30.0)]),
    );
    let effects = Effects {
        filters: filters(1),
        ..Effects::default()
    };
    stage.scene.set_effects(node, effects.clone()).unwrap();
    stage.frame();
    assert_eq!(
        steps(&stage),
        ["1 filters 0..40", "draw 0", "draw 30", "end"]
    );

    // Bounds follow without a rebuild, and so do other filters.
    stage.move_to(node, 5.0, 0.0);
    assert!(!stage.frame());
    assert_eq!(steps(&stage)[0], "1 filters 5..45");
    let effects = Effects {
        filters: filters(2),
        filter_area: Some(Rectangle::new(0.0, 0.0, 100.0, 100.0)),
        ..effects
    };
    stage.scene.set_effects(node, effects).unwrap();
    assert!(!stage.frame());
    assert_eq!(steps(&stage)[0], "2 filters 5..105");

    let effects = Effects {
        color_mask: Some([true, false, false, true]),
        ..Effects::default()
    };
    stage.scene.set_effects(node, effects).unwrap();
    assert!(stage.frame());
    assert_eq!(
        steps(&stage),
        ["[true, false, false, true]", "draw 5", "draw 35", "end"]
    );
}

#[test]
fn a_cached_group_is_drawn_as_a_whole() {
    let mut stage = Stage::new();
    let node = stage.container();
    let part = [Part::new(0, 1.0)];
    let child = stage.add_to(node, Puppet::new("", &Default::default(), &part));
    let options = Some(CacheOptions::default());
    stage.scene.set_cache(node, options).unwrap();
    stage.scene.set_alpha(node, 0.5).unwrap();
    stage.move_to(node, 50.0, 0.0);
    stage.frame();
    let id = stage.scene.render_group(node).unwrap();
    let group = stage.scene.render_groups().get(id).unwrap();
    assert_eq!((group.alpha, group.transform.tx), (0.5, 50.0));
    assert_eq!(
        group.bounds.rectangle(),
        Rectangle::new(1.0, 0.0, 10.0, 10.0)
    );
    assert_eq!(stage.element(child, 0).colors[0][3], 1.0);
    assert_eq!(
        steps(&stage),
        ["group", "draw 1", "end group", "cache 1..11"]
    );

    // A group inside of it is relative to its texture.
    stage.scene.set_render_group(child, true).unwrap();
    stage.move_to(child, 3.0, 0.0);
    stage.frame();
    let inner = stage.scene.render_group(child).unwrap();
    let inner = stage.scene.render_groups().get(inner).unwrap();
    assert_eq!((inner.alpha, inner.transform.tx), (1.0, 3.0));

    stage.scene.set_cache(node, None).unwrap();
    assert_eq!(stage.scene.render_group(node), None);
}

#[test]
fn a_cached_texture_follows_its_content_only_on_request() {
    let mut stage = Stage::new();
    let outer = stage.container();
    let part = [Part::new(0, 1.0)];
    let inner = stage.add_to(outer, Puppet::new("", &Default::default(), &part));
    for node in [outer, inner] {
        let options = Some(CacheOptions::default());
        stage.scene.set_cache(node, options).unwrap();
    }
    let revisions = |stage: &Stage| {
        [outer, inner].map(|node| {
            let id = stage.scene.render_group(node).unwrap();
            let group = stage.scene.render_groups().get(id).unwrap();
            group.cache.unwrap().revision
        })
    };
    let everything = |cache: &str| {
        let steps = [
            "group",
            "group",
            "draw",
            "end group",
            cache,
            "end group",
            cache,
        ];
        steps.map(|step| step.replace("draw", &format!("draw {}", &cache[6..7])))
    };
    stage.frame();
    assert_eq!(steps(&stage), everything("cache 1..11"));

    // The renderer also keeps the bounds.
    let first = revisions(&stage);
    stage.scene.view_mut::<Puppet>(inner).unwrap().parts[0].x = 2.0;
    stage.frame();
    assert_eq!(revisions(&stage), first);
    assert_eq!(steps(&stage), ["cache 1..11"]);

    stage.scene.update_cache(inner).unwrap();
    let second = revisions(&stage);
    assert!(second[0] > first[0] && second[1] > first[1]);
    stage.frame();
    assert_eq!(steps(&stage), everything("cache 2..12"));

    // Cached groups inside keep their texture.
    stage.scene.update_cache(outer).unwrap();
    let third = revisions(&stage);
    assert!(third[0] > second[0] && third[1] == second[1]);
    stage.frame();
    assert_eq!(
        steps(&stage),
        ["group", "cache 2..12", "end group", "cache 2..12"]
    );

    stage.resolution = 2.0;
    stage.frame();
    assert_eq!(steps(&stage), everything("cache 2..12"));
    stage.renderer = RecordingRenderer::new();
    stage.frame();
    assert_eq!(steps(&stage), everything("cache 2..12"));

    // Setting the same options again is a request as well.
    let options = Some(CacheOptions::default());
    stage.scene.set_cache(outer, options).unwrap();
    let before = revisions(&stage);
    stage.scene.set_cache(outer, options).unwrap();
    assert!(revisions(&stage)[0] > before[0]);
}

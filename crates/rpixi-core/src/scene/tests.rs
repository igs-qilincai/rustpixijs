//! What cannot be seen from outside.

use super::{MAX_DEPTH, MAX_NESTED, RenderLayer, Scene, Sprite};
use crate::bounds::Bounds;
use crate::interface::{
    CacheOptions, Effects, EmitContext, Filter, FilterProgram, FrameInput, Mask, NodeId, NodeKind,
    Payload, PipeId, Placement, PrepareContext, Structure, Texture, TextureDescriptor,
    UpdateContext, ValidateContext, View,
};
use crate::math::Point;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

impl Scene {
    /// How many nodes are noted somewhere.
    fn notes(&self) -> usize {
        let lists = [
            &self.restructured,
            &self.unsorted,
            &self.with_gaps,
            &self.remeasured,
            &self.unfitted,
            &self.masked_nodes,
            &self.unseen_masks,
            &self.layered_nodes,
            &self.layers,
            &self.readers,
            &self.following,
            &self.callbacks,
        ];
        let spaces = (0..self.spaces.len()).filter_map(|index| self.spaces.get(index));
        lists.into_iter().map(Vec::len).sum::<usize>()
            + self.hidden_masks.len()
            + self.copies.len()
            + self.dependencies.notes()
            + spaces.map(super::space::Space::notes).sum::<usize>()
    }
}

fn draw(scene: &mut Scene, root: NodeId) {
    let report = scene.update(&FrameInput {
        root,
        resolution: 1.0,
        delta_ms: 16.0,
    });
    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

/// Draws its children itself.
#[derive(Default)]
struct Frame {
    children: Vec<NodeId>,
}

impl View for Frame {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.children = ctx.children().to_vec();
        for child in &self.children {
            ctx.place_child(*child, Placement::default()).unwrap();
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        for child in &self.children {
            ctx.child(*child);
        }
    }

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}

    fn accepts_children(&self) -> bool {
        true
    }
}

/// In a browser, this uses the stack that applications have there.
#[test]
fn the_deepest_scenes_fit_into_the_stack() {
    type Nest = fn(&mut Scene, NodeId, NodeId);
    let child: Nest = |scene, outer, inner| scene.add_child(outer, inner).unwrap();
    let group: Nest = |scene, outer, inner| {
        scene.add_child(outer, inner).unwrap();
        scene.set_render_group(inner, true).unwrap();
    };
    let mask: Nest = |scene, outer, inner| {
        scene.set_mask(outer, Some(Mask::new(inner))).unwrap();
    };
    let masked: Nest = |scene, outer, inner| {
        let mask = scene.create(Sprite::default());
        scene.add_child(outer, inner).unwrap();
        scene.add_child(outer, mask).unwrap();
        scene.set_mask(outer, Some(Mask::new(mask))).unwrap();
    };
    let apart: Nest = |scene, outer, inner| {
        let mut last = outer;
        for _ in 1..MAX_DEPTH / MAX_NESTED {
            let next = scene.create(NodeKind::Container);
            scene.add_child(last, next).unwrap();
            last = next;
        }
        scene.add_child(last, inner).unwrap();
    };
    let container: fn() -> NodeKind = || NodeKind::Container;
    let sprite: fn() -> NodeKind = || Sprite::default().into();
    let view: fn() -> NodeKind = || NodeKind::Custom(Box::new(Frame::default()));
    for (count, create, nest) in [
        (MAX_DEPTH, container, child),
        (MAX_DEPTH, sprite, child),
        (MAX_NESTED, view, child),
        (MAX_NESTED, view, group),
        (MAX_NESTED, sprite, mask),
        (MAX_NESTED, container, masked),
        // Together, that is everything that is allowed.
        (MAX_NESTED - 1, view, apart),
    ] {
        let mut scene = Scene::new();
        let first = scene.create(Sprite::default());
        let mut root = first;
        for _ in 0..count {
            let outer = scene.create(create());
            nest(&mut scene, outer, root);
            root = outer;
        }
        for x in [0.0, 1.0] {
            scene.set_position(first, Point::new(x, 0.0)).unwrap();
            draw(&mut scene, root);
            scene.global_bounds(root).unwrap();
            scene.fast_global_bounds(root, true).unwrap();
            scene.hit_test_all(root, Point::new(0.5, 0.5)).unwrap();
        }
        scene.destroy(root).unwrap();
    }
}

#[test]
fn only_filters_that_follow_something_are_looked_at() {
    let mut scene = Scene::new();
    let [root, node, other] = [(); 3].map(|()| scene.create(NodeKind::Container));
    scene.add_child(root, node).unwrap();
    let effects = |follow| {
        let mut filter = Filter::new(FilterProgram::Pipe {
            pipe: PipeId("anything"),
            parameters: Payload::new(()),
        });
        filter.follow = follow;
        Effects {
            filters: Some(vec![filter].into()),
            ..Effects::default()
        }
    };
    for _ in 0..3 {
        scene.set_effects(node, effects(Some(other))).unwrap();
        draw(&mut scene, root);
        assert_eq!(scene.following, [node]);
        scene.set_effects(node, effects(None)).unwrap();
        draw(&mut scene, root);
        assert!(scene.following.is_empty());
    }
}

/// Changes something and changes it back, again and again.
#[test]
fn nothing_is_remembered_forever() {
    type Change = fn(&mut Scene, NodeId, NodeId);
    let changes: [(&str, Change); 7] = [
        ("child", |scene, parent, child| {
            scene.add_child(parent, child).unwrap();
            scene.detach(child).unwrap();
        }),
        ("new child", |scene, parent, _| {
            let node = scene.create(Sprite::default());
            scene.add_child(parent, node).unwrap();
            scene.destroy(node).unwrap();
        }),
        ("visibility", |scene, parent, child| {
            scene.add_child(parent, child).unwrap();
            scene.set_visible(child, false).unwrap();
            scene.set_visible(child, true).unwrap();
            scene.detach(child).unwrap();
        }),
        ("layer", |scene, parent, child| {
            let layer = scene.create(RenderLayer::new());
            scene.add_child(parent, layer).unwrap();
            scene.attach_to_layer(layer, child).unwrap();
            scene.destroy(layer).unwrap();
        }),
        ("mask", |scene, parent, child| {
            scene.set_mask(parent, Some(Mask::new(child))).unwrap();
            scene.set_mask(parent, None).unwrap();
        }),
        ("group", |scene, parent, child| {
            scene.add_child(parent, child).unwrap();
            scene
                .set_cache(child, Some(CacheOptions::default()))
                .unwrap();
            scene.set_render_group(child, false).unwrap();
            scene.detach(child).unwrap();
        }),
        ("order", |scene, parent, child| {
            scene.add_child(parent, child).unwrap();
            scene.set_z_index(child, 1.0).unwrap();
            scene.set_z_index(child, 0.0).unwrap();
            scene.detach(child).unwrap();
        }),
    ];
    for (name, change) in changes {
        for is_visible in [true, false] {
            for has_group in [true, false] {
                let mut scene = Scene::new();
                let [root, parent, child] = [(); 3].map(|()| scene.create(NodeKind::Container));
                let sprite = scene.create(Sprite::default());
                scene.add_child(root, parent).unwrap();
                scene.add_child(child, sprite).unwrap();
                scene.set_render_group(parent, has_group).unwrap();
                for round in 0..500 {
                    // It was shown once.
                    scene.set_visible(parent, is_visible || round == 0).unwrap();
                    change(&mut scene, parent, child);
                    draw(&mut scene, root);
                }
                let notes = scene.notes();
                assert!(notes < 100, "{name}, {is_visible}, {has_group}: {notes}");
            }
        }
    }
}

#[test]
fn textures_that_nobody_shows_any_more_are_forgotten() {
    let mut scene = Scene::new();
    let descriptor = TextureDescriptor::new(1, 1);
    let source = scene.textures.create_target(descriptor).unwrap();
    let sprite = scene.create(Sprite::default());
    for _ in 0..2000 {
        let texture = Texture::from(source);
        scene
            .view_mut::<Sprite>(sprite)
            .unwrap()
            .set_texture(texture);
        draw(&mut scene, sprite);
    }
    assert!(scene.notes() < 500, "{}", scene.notes());
}

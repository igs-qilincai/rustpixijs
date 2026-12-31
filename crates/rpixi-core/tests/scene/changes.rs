//! Changes that are easy to lose: they happen together with others, or while nobody looks.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    ElementDesc, ElementKey, EmitContext, GeometryRef, Mask, NodeId, Placement, PrepareContext,
    Structure, TextureDescriptor, TextureId, UpdateContext, ValidateContext, View,
};
use rpixi_core::scene::RenderLayer;
use rpixi_core::shapes::Rectangle;

use crate::support::{Block, World, assert_bounds};

/// Places all of its children in the same way.
#[derive(Default)]
struct Shelf(Placement);

impl View for Shelf {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        for child in ctx.children().to_vec() {
            ctx.place_child(child, self.0).unwrap();
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}

    fn accepts_children(&self) -> bool {
        true
    }
}

fn change(world: &mut World, block: NodeId) {
    world.view_mut::<Block>(block).unwrap().area.width += 1.0;
}

/// The right edges of everything that is drawn.
fn widths(world: &mut World) -> Vec<f32> {
    let recording = world.record();
    let elements = recording.elements();
    elements.map(|element| element.positions[2][0]).collect()
}

/// Draws a texture that it replaces whenever it is asked to validate.
#[derive(Default)]
struct Painting(Option<TextureId>);

impl Painting {
    fn element(&self) -> ElementDesc<'static> {
        let geometry = GeometryRef::Quad {
            rect: Rectangle::new(0.0, 0.0, 1.0, 1.0),
            uvs: [[0.0; 2]; 4],
        };
        let mut element = ElementDesc::new(ElementKey(0), geometry);
        element.texture = self.0;
        element
    }
}

impl View for Painting {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        let textures = ctx.textures();
        if let Some(old) = self.0 {
            textures.destroy(old);
        }
        self.0 = textures.create_target(TextureDescriptor::new(1, 1)).ok();
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        ctx.element(&self.element());
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        ctx.element(&self.element());
    }
}

/// Handing over what `validate` computed for a preload must not leave the scene with something older.
#[test]
fn a_preload_leaves_no_old_content_in_the_scene() {
    let mut world = World::new();
    let root = world.container();
    let painting = world.create_view(Painting::default());
    world.add(root, [painting]);
    world.frame(root);
    world.preload(root).unwrap();
    assert!(!world.rebuilds(root));
    let recording = world.record();
    let texture = recording.elements().next().unwrap().texture.unwrap();
    assert!(world.textures.contains(texture));
}

/// Whoever changed first, views see where their parents put them, and only once per frame.
#[test]
fn views_run_after_those_around_them() {
    let mut world = World::new();
    let root = world.container();
    let shelf = world.create_view(Shelf::default());
    let container = world.container();
    let inner = world.create_view(Shelf::default());
    let block = world.square();
    world.add(root, [shelf]);
    world.add(shelf, [container]);
    world.add(container, [inner]);
    world.add(inner, [block]);
    world.frame(root);
    let runs = world.runs(block);
    for x in 1..4 {
        let before = runs.prepare.get();
        change(&mut world, block);
        for shelf in [inner, shelf] {
            let view = world.view_mut::<Shelf>(shelf).unwrap();
            view.0.transform.tx = x as f32;
        }
        world.frame(root);
        assert_eq!(runs.prepare.get(), before + 1);
        assert_eq!(world.drawn_at(block), [2.0 * x as f32, 0.0]);
    }

    // It is not asked at all if it is hidden in the same frame.
    let before = runs.prepare.get();
    change(&mut world, block);
    world.view_mut::<Shelf>(shelf).unwrap().0.visible = false;
    world.frame(root);
    assert_eq!(runs.prepare.get(), before);
}

#[test]
fn a_view_that_changes_while_its_group_disappears_catches_up() {
    let mut world = World::new();
    let root = world.container();
    let shelf = world.create_view(Shelf::default());
    let group = world.group();
    let block = world.square();
    world.add(root, [shelf]);
    world.add(shelf, [group]);
    world.add(group, [block]);
    world.frame(root);
    let show = |world: &mut World, visible: bool| {
        world.view_mut::<Shelf>(shelf).unwrap().0.visible = visible;
        world.frame(root);
    };
    for step in 1..4 {
        change(&mut world, block);
        show(&mut world, false);
        assert!(widths(&mut world).is_empty());
        show(&mut world, true);
        assert_eq!(widths(&mut world), [100.0 + step as f32]);
    }
}

#[test]
fn a_node_leaves_the_scene_with_its_new_parent() {
    let mut world = World::new();
    let [root, stranger, inside] = world.containers();
    let block = world.square();
    world.add(root, [inside, block]);
    world.frame(root);
    let runs = world.runs(block);
    world.add(inside, [block]);
    world.frame(root);
    assert_eq!(runs.removed.get(), 0);
    world.add(stranger, [block]);
    world.frame(root);
    assert_eq!(runs.removed.get(), 1);
}

/// The frame of a root has nothing to do with views that are below another root now.
#[test]
fn a_node_belongs_to_the_scene_of_its_new_parent() {
    let mut world = World::new();
    let [first, second, parent] = world.containers();
    let block = world.square();
    world.add(first, [block]);
    world.frame(first);
    world.frame(second);
    world.add(second, [parent]);
    world.add(parent, [block]);
    change(&mut world, block);
    let runs = world.runs(block);
    let before = runs.prepare.get();
    world.frame(first);
    assert_eq!(runs.prepare.get(), before);
    world.frame(second);
    assert_eq!(runs.prepare.get(), before + 1);
    assert_eq!(widths(&mut world), [101.0]);
}

/// The next group gets the number of the one that is gone.
#[test]
fn a_former_mask_does_not_move_anything_in_a_new_group() {
    let mut world = World::new();
    let root = world.container();
    let create = |world: &mut World| {
        let group = world.group();
        let [mask, content] = world.squares();
        world.add(group, [mask, content]);
        world.set_mask(content, Some(Mask::new(mask))).unwrap();
        world.add(root, [group]);
        world.frame(root);
        (group, mask, content)
    };
    let (group, mask, _) = create(&mut world);
    world.add(root, [mask]);
    world.destroy(group).unwrap();
    let (_, new_mask, new_content) = create(&mut world);
    world.move_to(mask, 50.0, 0.0);
    world.frame(root);
    let recording = world.record();
    let at = |node: NodeId| {
        let mut elements = recording.elements();
        elements
            .find(|element| element.node == node)
            .unwrap()
            .positions[0]
    };
    assert_eq!(at(mask), [50.0, 0.0]);
    assert_eq!(at(new_mask), [0.0, 0.0]);
    assert_eq!(at(new_content), [0.0, 0.0]);
}

/// The new root does not walk through what is hidden there, unless something may have come from elsewhere.
#[test]
fn a_node_below_a_hidden_one_is_not_drawn_after_the_root_changed() {
    let mut world = World::new();
    let [outer, root, hidden, parent] = world.containers();
    let group = world.group();
    let block = world.square();
    world.add(outer, [root]);
    world.add(root, [hidden, parent]);
    world.add(parent, [group]);
    world.add(group, [block]);
    world.set_visible(hidden, false).unwrap();
    world.frame(outer);
    assert!(world.drawn_transform(block).is_some());
    world.add(hidden, [parent]);
    world.frame(root);
    assert_eq!(world.drawn_transform(block), None);
    assert!(widths(&mut world).is_empty());
}

/// A group that is drawn in several places is a part of the instructions there. Another one is not.
#[test]
fn a_group_that_was_the_root_follows_its_changes_again() {
    let mut world = World::new();
    let root = world.container();
    let group = world.group();
    let [first, second] = [(); 2].map(|()| world.group());
    let users: [_; 2] = world.squares();
    let shape = world.block(0.0, 0.0, 1.0, 1.0);
    world.add(root, [first, second]);
    world.add(group, [shape]);
    for (parent, user) in [first, second].into_iter().zip(users) {
        world.add(parent, [user]);
        world.set_mask(user, Some(Mask::new(group))).unwrap();
    }
    world.frame(root);
    assert_eq!(widths(&mut world), [1.0, 100.0, 1.0, 100.0]);
    world.frame(group);
    assert_eq!(widths(&mut world), [1.0]);
    world.destroy(second).unwrap();
    world.frame(root);
    let new = world.block(0.0, 0.0, 2.0, 2.0);
    world.add(group, [new]);
    world.frame(root);
    assert_eq!(widths(&mut world), [1.0, 2.0, 100.0]);
}

#[test]
fn a_mask_is_where_its_view_puts_it_even_before_a_frame() {
    let mut world = World::new();
    let root = world.container();
    let shelf = world.create_view(Shelf::default());
    let [user, mask] = world.squares();
    world.add(root, [user, shelf]);
    world.add(shelf, [mask]);
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    for x in [30.0, 40.0] {
        world.view_mut::<Shelf>(shelf).unwrap().0.transform.tx = x;
        assert_bounds(&world.global_bounds(user).unwrap(), [x, 0.0, 100.0, 100.0]);
    }
}

/// The mask of the mask does not belong to the scene, so nobody inside hears of it.
#[test]
fn local_bounds_follow_masks_of_masks_wherever_they_are() {
    let mut world = World::new();
    let [root, outside] = world.containers();
    let [user, mask, inner] = world.squares();
    world.add(root, [user, mask]);
    world.add(outside, [inner]);
    world.set_mask(user, Some(Mask::new(mask))).unwrap();
    world.set_mask(mask, Some(Mask::new(inner))).unwrap();
    for x in [10.0, 20.0] {
        world.move_to(outside, x, 0.0);
        let expected = [x, 0.0, 100.0, 100.0];
        assert_bounds(&world.local_bounds(root).unwrap(), expected);
    }
}

/// It draws nothing if it is hidden by what is around it, and a view is.
#[test]
fn a_view_can_hide_a_layer() {
    let mut world = World::new();
    let root = world.container();
    let shelf = world.create_view(Shelf::default());
    let layer = world.create(RenderLayer::new());
    let block = world.square();
    world.add(root, [shelf, block]);
    world.add(shelf, [layer]);
    world.attach_to_layer(layer, block).unwrap();
    for visible in [true, false, true] {
        world.view_mut::<Shelf>(shelf).unwrap().0.visible = visible;
        world.frame(root);
        assert_eq!(world.emitted(block).is_some(), visible);
    }
}

//! What a scene does with views, apart from the contract tests of the interface.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::testing::RecordingRenderer;
use rpixi_core::interface::{
    ElementDesc, ElementKey, EmitContext, GeometryRef, Structure, UpdateContext, ValidateContext,
    View,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;

use crate::support::{Block, Random, World};

#[test]
fn a_view_is_prepared_before_it_is_asked_what_it_contains() {
    let mut world = World::new();
    let root = world.container();
    let texture = world.texture(4, 4);
    let sprite = world.create(Sprite::new(texture));
    let block = world.square();
    world.add(root, [sprite, block]);
    world.frame(root);
    let [inside, outside] = [Point::new(3.0, 3.0), Point::new(-1.0, -1.0)];
    assert!(world.view_contains(sprite, inside).unwrap());
    let anchor = Point::new(1.0, 1.0);
    let view = world.view_mut::<Sprite>(sprite).unwrap();
    view.set_anchor(anchor);
    assert!(!world.view_contains(sprite, inside).unwrap());
    assert!(world.view_contains(sprite, outside).unwrap());

    let runs = world.runs(block);
    let before = runs.prepare.get();
    assert!(world.view_contains(block, inside).unwrap());
    assert_eq!(runs.prepare.get(), before);
    world.view_mut::<Block>(block).unwrap().area = Rectangle::new(-2.0, -2.0, 2.0, 2.0);
    assert!(!world.view_contains(block, inside).unwrap());
    assert!(world.view_contains(block, outside).unwrap());
    assert_eq!(runs.prepare.get(), before + 1);
}

/// Has many elements and passes on changes of some of them in any order.
#[derive(Default)]
struct Row {
    lefts: Vec<f32>,
    changed: Vec<usize>,
}

impl Row {
    fn element(&self, index: usize) -> ElementDesc<'static> {
        let geometry = GeometryRef::Quad {
            rect: Rectangle::new(self.lefts[index], 0.0, 1.0, 1.0),
            uvs: [[0.0; 2]; 4],
        };
        ElementDesc::new(ElementKey(index as u64), geometry)
    }
}

impl View for Row {
    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        for index in 0..self.lefts.len() {
            ctx.element(&self.element(index));
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        for &index in &self.changed {
            ctx.element(&self.element(index));
        }
    }
}

/// Elements are looked up from where the last one was, but that must not matter.
#[test]
fn elements_can_be_updated_in_any_order() {
    for seed in 0..300 {
        let mut random = Random::new(seed);
        let count = 1 + random.below(80);
        let mut world = World::new();
        let root = world.container();
        let node = world.create_view(Row {
            lefts: (0..count).map(|index| index as f32).collect(),
            changed: Vec::new(),
        });
        world.add(root, [node]);
        world.frame(root);
        let mut renderer = RecordingRenderer::new();
        for frame in 1..4 {
            // Some neighbors, then jumps to anywhere.
            let start = random.below(count);
            let neighbors = (0..random.below(6)).map(|step| (start + step) % count);
            let mut changed: Vec<_> = neighbors.collect();
            changed.extend((0..random.below(40)).map(|_| random.below(count)));
            let row = world.view_mut::<Row>(node).unwrap();
            for &index in &changed {
                row.lefts[index] = index as f32 + frame as f32 / 4.0;
            }
            row.changed = changed;
            let expected = row.lefts.clone();
            assert!(!world.rebuilds(root), "seed {seed}");
            world.draw(&mut renderer);
            let elements = renderer.recording().elements();
            let lefts: Vec<_> = elements.map(|element| element.positions[0][0]).collect();
            assert_eq!(lefts, expected, "seed {seed}");
        }
    }
}

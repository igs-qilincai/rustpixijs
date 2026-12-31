//! What a scene does with views, apart from the contract tests of the interface.

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::testing::RecordingRenderer;
use rpixi_core::interface::{
    ElementDesc, ElementKey, EmitContext, GeometryRef, NodeId, PrepareContext, SharedResource,
    Structure, TextureId, UpdateContext, ValidateContext, View,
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

/// What a [`Reader`] looks at in `prepare` and in `validate`.
#[derive(Clone, Copy, Default)]
struct Reads {
    transform: bool,
    paint: bool,
    resolution: bool,
    texture: Option<TextureId>,
    fonts: bool,
}

/// Draws nothing and remembers what it has seen.
#[derive(Default)]
struct Reader {
    prepare: Reads,
    validate: Reads,
    runs: [u32; 2],
    widths: [f32; 2],
    fonts: [u64; 2],
}

struct Fonts(u64);

impl SharedResource for Fonts {
    fn version(&self) -> u64 {
        self.0
    }
}

impl Reader {
    fn read(
        &mut self,
        phase: usize,
        reads: Reads,
        ctx: &mut rpixi_core::interface::ViewContext<'_>,
    ) {
        self.runs[phase] += 1;
        assert!(self.runs[phase] < 50, "it runs again and again");
        if reads.transform {
            ctx.world_transform();
        }
        if reads.resolution {
            ctx.resolution();
        }
        if let Some(texture) = reads.texture {
            self.widths[phase] = ctx
                .textures()
                .size(texture)
                .map_or(0.0, |size| size.x as f32);
        }
        if reads.fonts {
            self.fonts[phase] = ctx.resources().get::<Fonts>().unwrap().0;
        }
    }
}

impl View for Reader {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.read(0, self.prepare, ctx);
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        self.read(1, self.validate, ctx);
        if self.validate.paint {
            ctx.alpha();
            ctx.blend();
        }
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

/// Not a number is different from itself, which must not make views run again and again.
#[test]
fn views_run_once_for_something_that_is_not_a_number() {
    let everything = Reads {
        transform: true,
        paint: true,
        resolution: true,
        ..Reads::default()
    };
    for (prepare, validate) in [
        (everything, Reads::default()),
        (Reads::default(), everything),
    ] {
        let mut world = World::new();
        let [root, parent] = world.containers();
        let node = world.create_view(Reader {
            prepare,
            validate,
            ..Reader::default()
        });
        world.add(root, [parent]);
        world.add(parent, [node]);
        world.move_to(parent, f32::NAN, 0.0);
        world.set_alpha(parent, f32::NAN).unwrap();
        let input = rpixi_core::interface::FrameInput {
            root,
            resolution: f32::NAN,
            delta_ms: 16.0,
        };
        world.update(&input);
        let runs = world.view::<Reader>(node).unwrap().runs;
        world.update(&input);
        // Something else has to do.
        world.move_to(root, 1.0, 0.0);
        world.move_to(root, 0.0, 0.0);
        world.update(&input);
        let reader = world.view::<Reader>(node).unwrap();
        assert_eq!(reader.runs, runs);
        world.move_to(parent, 1.0, 0.0);
        world.update(&input);
        assert_ne!(world.view::<Reader>(node).unwrap().runs, runs);
    }

    // A parent without a size has no inverse.
    let mut world = World::new();
    let [root, flat] = world.containers();
    let node = world.create_view(Reader {
        prepare: everything,
        ..Reader::default()
    });
    world.add(root, [flat, node]);
    world.set_scale(flat, (0.0, 0.0)).unwrap();
    world.reparent_child(flat, node).unwrap();
    world.frame(root);
}

/// Lists of those who read something are cleaned up now and then. Nobody who still reads it may get lost.
#[test]
fn everyone_hears_of_what_they_have_read() {
    const OLD: usize = 100;
    for phases in [[true, false], [false, true], [true, true]] {
        for (removed, later) in (0..=OLD)
            .step_by(3)
            .flat_map(|count| [(count, 0), (count, 20)])
        {
            let mut world = World::new();
            world.resources.insert(Fonts(1));
            let texture = world.texture(10, 10).source();
            let root = world.container();
            let add = |world: &mut World| -> [NodeId; 2] {
                let reads = |is_wanted: bool| Reads {
                    texture: is_wanted.then_some(texture),
                    fonts: is_wanted,
                    ..Reads::default()
                };
                let reader = world.create_view(Reader {
                    prepare: reads(phases[0]),
                    validate: reads(phases[1]),
                    ..Reader::default()
                });
                let sprite = world.create(Sprite::new(texture));
                world.add(root, [reader, sprite]);
                [reader, sprite]
            };
            let mut nodes: Vec<_> = (0..OLD).map(|_| add(&mut world)).collect();
            world.frame(root);
            for count in [removed, later.min(OLD - removed)] {
                for node in nodes.drain(..count).flatten() {
                    world.destroy(node).unwrap();
                }
                world.frame(root);
                nodes.push(add(&mut world));
                world.frame(root);
            }

            world.textures.resize_target(texture, 20, 20).unwrap();
            world.resources.get_mut::<Fonts>().unwrap().0 = 2;
            world.frame(root);
            let expected = |phase: usize, value: f32| if phases[phase] { value } else { 0.0 };
            for [reader, sprite] in nodes {
                let reader = world.view::<Reader>(reader).unwrap();
                let case = format!("{phases:?}, {removed} and {later} removed");
                assert_eq!(
                    reader.widths,
                    [0, 1].map(|phase| expected(phase, 20.0)),
                    "{case}"
                );
                let fonts = reader.fonts.map(|version| version as f32);
                assert_eq!(fonts, [0, 1].map(|phase| expected(phase, 2.0)), "{case}");
                let bounds = world.view::<Sprite>(sprite).unwrap().visual_bounds();
                assert_eq!(bounds.rectangle().width, 20.0, "{case}");
            }
        }
    }
}

// `Parts::matrix` is ported from PixiJS v8.24.0 src/scene/container/Container.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! Changes single parts of transforms at random. The scene keeps what it can between two changes, and has to give
//! exactly the same as if it computed everything anew. More seeds as in `random.rs`.

use rpixi_core::interface::NodeId;
use rpixi_core::math::{Matrix, Point};

use crate::random::{assert_same, copy, describe, seeds};
use crate::support::{Block, Random, World};

const NODES: usize = 7;
const STEPS: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Parts {
    position: Point,
    scale: Point,
    pivot: Point,
    skew: Point,
    origin: Point,
    rotation: f32,
}

impl Parts {
    fn of(world: &World, node: NodeId) -> Self {
        Self {
            position: world.position(node),
            scale: world.scale(node),
            pivot: world.pivot(node),
            skew: world.skew(node),
            origin: world.origin(node),
            rotation: world.rotation(node),
        }
    }

    fn random(random: &mut Random) -> Self {
        Self {
            position: point(random, &[0.0, 8.0, -24.5]),
            scale: point(random, &[1.0, -1.0, 0.5, 3.0]),
            pivot: Point::ZERO,
            skew: point(random, &[0.0, 0.25]),
            origin: Point::ZERO,
            rotation: angle(random),
        }
    }

    fn matrix(&self) -> Matrix {
        let wide = |point: Point| (f64::from(point.x), f64::from(point.y));
        let (x, y) = wide(self.position);
        let (scale_x, scale_y) = wide(self.scale);
        let (pivot_x, pivot_y) = wide(self.pivot);
        let (skew_x, skew_y) = wide(self.skew);
        let (origin_x, origin_y) = wide(self.origin);
        let (origin_x, origin_y) = (-origin_x, -origin_y);
        let rotation = f64::from(self.rotation);
        let a = (rotation + skew_y).cos() * scale_x;
        let b = (rotation + skew_y).sin() * scale_x;
        let c = -(rotation - skew_x).sin() * scale_y;
        let d = (rotation - skew_x).cos() * scale_y;
        let x = x - (pivot_x * a + pivot_y * c) + (origin_x * a + origin_y * c) - origin_x;
        let y = y - (pivot_x * b + pivot_y * d) + (origin_x * b + origin_y * d) - origin_y;
        let [a, b, c, d, x, y] = [a, b, c, d, x, y].map(|value| value as f32);
        Matrix::new(a, b, c, d, x, y)
    }
}

fn point(random: &mut Random, values: &[f32]) -> Point {
    Point::new(random.pick(values), random.pick(values))
}

fn angle(random: &mut Random) -> f32 {
    random.pick(&[0.0, 0.0, 0.5, 0.75, -2.0, 7.0])
}

/// Changes one thing and returns what it was.
fn change(world: &mut World, node: NodeId, random: &mut Random) -> String {
    let old = (Parts::of(world, node), world.transform(node));
    let mut expected = old.0;
    let action = random.below(8);
    let result = match action {
        0 | 1 => {
            expected.position = point(random, &[0.0, 8.0, -24.5, 1000.25]);
            world.set_position(node, expected.position)
        }
        2 => {
            expected.rotation = angle(random);
            world.set_rotation(node, expected.rotation)
        }
        3 => {
            expected.scale = point(random, &[1.0, 1.0, 1.0, -1.0, 0.0, 0.5, 3.0]);
            world.set_scale(node, expected.scale)
        }
        4 => {
            // Both angles are the same for (0.25, -0.25).
            expected.skew = point(random, &[0.0, 0.0, 0.0, 0.25, -0.25]);
            world.set_skew(node, expected.skew)
        }
        5 => {
            expected.pivot = point(random, &[0.0, 0.0, 0.0, 5.0, -3.5]);
            world.set_pivot(node, expected.pivot)
        }
        6 => {
            expected.origin = point(random, &[0.0, 0.0, 0.0, 5.0, -3.5]);
            world.set_origin(node, expected.origin)
        }
        _ => {
            let matrix = Parts::random(random).matrix();
            world.set_transform(node, matrix).unwrap();
            assert_eq!(world.transform(node), matrix);
            let new = Parts::of(world, node);
            assert_eq!((new.pivot, new.origin), (old.0.pivot, old.0.origin));
            return format!("{node:?}: {matrix:?}");
        }
    };
    result.unwrap();
    let new = Parts::of(world, node);
    assert_eq!(new, expected, "before: {old:?}");
    let [x, y] = [new.position.x, new.position.y];
    let transform = if new == old.0 {
        old.1
    } else if action < 2 && [new.pivot, new.origin] == [Point::ZERO; 2] {
        // What was set as a matrix stays as it is otherwise.
        Matrix::new(old.1.a, old.1.b, old.1.c, old.1.d, x, y)
    } else {
        new.matrix()
    };
    assert_eq!(world.transform(node), transform, "{new:?}");
    format!("{node:?}: {new:?}")
}

/// Zeros keep the sign that they had first.
fn without_signs(steps: &[String]) -> Vec<String> {
    let change = |step: &String| {
        [",", "]", " "].iter().fold(step.clone(), |step, end| {
            step.replace(&format!("-0.0{end}"), &format!("0.0{end}"))
        })
    };
    steps.iter().map(change).collect()
}

#[test]
fn transforms_are_as_if_they_were_computed_anew() {
    for seed in seeds() {
        let mut random = Random::new(seed);
        let mut world = World::new();
        let root = world.container();
        let mut nodes = vec![root];
        for index in 1..NODES {
            let node = if random.one_in(3) {
                world.container()
            } else {
                world.block(index as f32, 2.0, 16.0, 8.0)
            };
            let parent = random.pick(&nodes);
            world.add(parent, [node]);
            world.set_render_group(node, random.one_in(4)).unwrap();
            nodes.push(node);
        }
        let mut changes = Vec::new();
        for _ in 0..STEPS {
            let node = random.pick(&nodes);
            changes.push(change(&mut world, node, &mut random));
            match random.below(12) {
                0 => _ = world.frame(root),
                1 => _ = world.local_bounds(root).unwrap(),
                2 => _ = world.global_bounds(random.pick(&nodes)).unwrap(),
                3 => {
                    let mut new = World::new();
                    let copies = copy(&world, &nodes, &mut new, |new, node| {
                        let area = world.view::<Block>(node).unwrap().area;
                        new.block(area.x, area.y, area.width, area.height)
                    });
                    for (node, copy) in nodes.iter().zip(&copies) {
                        let all = |world: &mut World, node| {
                            let local = world.local_bounds(node).unwrap();
                            (local, world.global_bounds(node).unwrap())
                        };
                        let (actual, expected) = (all(&mut world, *node), all(&mut new, *copy));
                        assert_eq!(
                            actual, expected,
                            "seed {seed}, bounds of {node:?}: {changes:#?}"
                        );
                    }
                    world.frame(root);
                    new.frame(copies[0]);
                    let actual = without_signs(&describe(&mut world, &nodes, &[]));
                    assert_same(&actual, &without_signs(&describe(&mut new, &copies, &[])));
                    changes.clear();
                }
                _ => {}
            }
        }
    }
}

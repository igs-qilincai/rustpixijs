use super::*;
use crate::graphics::limits::with_limits;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

type Ring = Vec<Vertex>;

/// The same numbers as in `compare/polygons.mjs`
struct Random(u32);

impl Random {
    fn below(&mut self, end: u32) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from((self.0 >> 16) % end)
    }

    fn ring(&mut self, count: f64, mut number: impl FnMut(&mut Self) -> f64) -> Ring {
        let points = 0..count as usize;
        points
            .map(|_| {
                let x = number(self);
                [x, number(self)]
            })
            .collect()
    }

    fn is_zero(&mut self, end: u32) -> bool {
        self.below(end) == 0.0
    }
}

fn frame([left, top, right, bottom]: [f64; 4]) -> Ring {
    vec![[left, top], [right, top], [right, bottom], [left, bottom]]
}

/// Many of these touch or cross themselves.
fn on_a_small_grid(random: &mut Random) -> Vec<Ring> {
    let size = 2 + random.below(8) as u32;
    let count = 3.0 + random.below(12);
    let mut rings = vec![random.ring(count, |random| random.below(size))];
    for _ in 0..random.below(5) as usize {
        let count = 1.0 + random.below(5);
        rings.push(random.ring(count, |random| random.below(size)));
    }
    rings
}

fn without_an_order(random: &mut Random) -> Vec<Ring> {
    let count = 3.0 + random.below(150);
    vec![random.ring(count, |random| random.below(1000) * 0.1)]
}

fn scribbled(random: &mut Random) -> Vec<Ring> {
    let count = 10.0 + random.below(300);
    let mut last = [0.0; 2];
    let steps = random.ring(count, |random| (random.below(101) - 50.0) * 0.1);
    let points = steps.iter().map(|[x, y]| {
        last = [last[0] + x, last[1] + y];
        last
    });
    vec![points.collect()]
}

fn with_rows_of_holes(random: &mut Random) -> Vec<Ring> {
    let size = 1 + random.below(9) as u32;
    let mut rings = vec![frame([
        0.0,
        0.0,
        f64::from(size) * 10.0,
        f64::from(size) * 10.0,
    ])];
    for index in 0..size * size {
        let left = (f64::from(index % size) * 10.0) + random.below(3);
        let top = (f64::from(index / size) * 10.0) + random.below(3);
        let right = left + 2.0 + random.below(9);
        let bottom = top + 2.0 + random.below(9);
        let mut hole = frame([left, top, right, bottom]);
        if random.is_zero(2) {
            hole.reverse();
        }
        if !random.is_zero(5) {
            rings.push(hole);
        }
    }
    rings
}

/// These start at the same points, and some of them have it twice.
fn with_holes_that_meet(random: &mut Random) -> Vec<Ring> {
    let mut rings = vec![frame([-9.0, -9.0, 40.0, 40.0])];
    for _ in 0..2 + random.below(61) as usize {
        let x = random.below(3) * 10.0;
        let y = random.below(3) * 10.0;
        let mut hole = vec![[x, y]];
        let count = 1.0 + random.below(3);
        let others = random.ring(count, |random| random.below(4));
        hole.extend(
            others
                .iter()
                .map(|other| [x + other[0], y + other[1] - 2.0]),
        );
        if random.is_zero(3) {
            hole.insert(0, [x, y]);
        }
        rings.push(hole);
    }
    rings
}

fn with_unusual_numbers(random: &mut Random) -> Vec<Ring> {
    const UNUSUAL: [f64; 9] = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f32::MAX as f64,
        1.0e-45,
        0.0,
        -0.0,
        1.0,
        1.0e20,
    ];
    let number = |random: &mut Random| {
        if random.is_zero(10) {
            UNUSUAL[random.below(9) as usize]
        } else {
            random.below(50) - 25.0
        }
    };
    let count = 3.0 + random.below(120);
    let mut rings = vec![random.ring(count, number)];
    for _ in 0..random.below(4) as usize {
        let count = 1.0 + random.below(6);
        rings.push(random.ring(count, number));
    }
    rings
}

/// All points, and where each hole starts
fn polygon(rings: &[Ring]) -> (Ring, Vec<u32>) {
    let mut points = Vec::new();
    let mut holes = Vec::new();
    for ring in rings {
        holes.push(points.len() as u32);
        points.extend_from_slice(ring);
    }
    holes.remove(0);
    (points, holes)
}

/// Of the indices for 300 polygons of each kind. `compare/polygons.mjs` prints these numbers.
#[test]
fn polygons_have_the_triangles_of_upstream() {
    type Kind = fn(&mut Random) -> Vec<Ring>;
    let kinds: [(&str, Kind, u32); 6] = [
        ("on a small grid", on_a_small_grid, 3_879_591_792),
        ("without an order", without_an_order, 1_176_663_122),
        ("scribbled", scribbled, 1_305_605_875),
        ("with rows of holes", with_rows_of_holes, 426_646_263),
        ("with holes that meet", with_holes_that_meet, 569_734_897),
        ("with unusual numbers", with_unusual_numbers, 3_723_264_519),
    ];
    let mut random = Random(1);
    let mut earcut = Earcut::default();
    let mut triangles = Vec::new();
    let mut results = Vec::new();
    for (name, make, _) in &kinds {
        let mut checksum = 0x811c_9dc5;
        for _ in 0..300 {
            let (points, holes) = polygon(&make(&mut random));
            earcut.divide(&points, &holes, &mut triangles).unwrap();
            for number in [triangles.len() as u32].iter().chain(&triangles) {
                checksum = (checksum ^ number).wrapping_mul(16_777_619);
            }
        }
        results.push((*name, checksum));
    }
    let expected = kinds.map(|(name, _, checksum)| (name, checksum));
    assert_eq!(results, expected);
}

/// PixiJS never comes to an end for these.
#[test]
fn holes_that_break_a_ring_are_an_error() {
    let going_around = [
        [0.0, 1.0],
        [1.0, 3.0],
        [0.0, 2.0],
        [2.0, 0.0],
        [3.0, 3.0],
        [1.0, 1.0],
        [3.0, 3.0],
        [1.0, 2.0],
        [2.0, 2.0],
    ];
    let filtering = [
        [0.0, 2.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [2.0, 2.0],
        [2.0, 1.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [2.0, 1.0],
    ];
    assert_eq!(earcut(&going_around, &[5, 7]), Err(EarcutError::Endless));
    assert_eq!(earcut(&filtering, &[8]), Err(EarcutError::Endless));
    // PixiJS removes the same points of this one again and again.
    let removing = [
        [2.0, 2.0],
        [0.0, 2.0],
        [2.0, 0.0],
        [2.0, 0.0],
        [1.0, 1.0],
        [2.0, 2.0],
        [2.0, 2.0],
        [1.0, 2.0],
        [2.0, 2.0],
        [2.0, 1.0],
    ];
    assert_eq!(earcut(&removing, &[3, 4, 6, 9]), Err(EarcutError::Endless));

    // This one also breaks, but still ends, because a corner of an ear is found again on the way around.
    let ending = [
        [0.0, 0.0],
        [2.0, 2.0],
        [2.0, 1.0],
        [2.0, 0.0],
        [1.0, 1.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 0.0],
        [0.0, 2.0],
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 2.0],
        [2.0, 2.0],
        [2.0, 0.0],
        [2.0, 1.0],
    ];
    assert_eq!(earcut(&ending, &[12]), Ok(vec![7, 8, 9, 6, 7, 5]));

    // The next polygon is not affected.
    let mut earcut = Earcut::default();
    let mut triangles = Vec::new();
    let result = earcut.divide(&filtering, &[8], &mut triangles);
    assert_eq!(
        (result, &triangles[..]),
        (Err(EarcutError::Endless), &[][..])
    );
    let result = earcut.divide(&frame([0.0, 0.0, 1.0, 1.0]), &[], &mut triangles);
    assert_eq!((result, triangles.len()), (Ok(()), 6));
}

/// No known polygon needs this, because others of these ways are always noticed first.
#[test]
fn ways_that_do_not_lead_back_are_left() {
    // The first node is no longer in the ring but still leads into it. No corner is an ear, and none is in line.
    let broken = || {
        let mut earcut = Earcut::default();
        let points = [[0.0, 0.0], [2.0, 0.0], [3.0, 2.0], [1.0, 4.0], [-1.0, 2.0]];
        earcut.add_ring(&points, 0, true);
        if earcut.turn(1) < 0.0 {
            earcut = Earcut::default();
            earcut.add_ring(&points, 0, false);
        }
        earcut.remove(0);
        assert!(earcut.can_go_on());
        earcut
    };
    let mut earcut = broken();
    earcut.filter(0, 0);
    assert!(earcut.is_endless.get());

    let mut earcut = broken();
    earcut.cure(0, &mut Vec::new());
    assert!(earcut.is_endless.get());

    let mut earcut = broken();
    let mut triangles = Vec::new();
    earcut.cut_ears(0, &mut triangles);
    assert!(earcut.is_endless.get());
    assert!(triangles.is_empty());

    // Nodes that are sorted in a circle
    let mut earcut = Earcut::default();
    let points = frame([0.0, 0.0, 9.0, 9.0]);
    earcut.grid = Grid::new(&points);
    earcut.add_ring(&points, 0, true);
    let ear = (0..4).find(|node| earcut.turn(*node) < 0.0).unwrap();
    assert!(earcut.is_ear(ear));
    let next = earcut.next(ear);
    earcut.nodes[ear as usize].previous_z = next;
    earcut.nodes[next as usize].previous_z = next;
    earcut.nodes[next as usize].z = i32::MAX;
    assert!(!earcut.is_ear(ear));
    assert!(earcut.is_endless.get());
}

/// Otherwise, the limit would not end what takes too long.
#[test]
fn all_that_takes_time_is_counted() {
    let steps = |rings: &[Ring]| {
        let (points, holes) = polygon(rings);
        let mut earcut = Earcut::default();
        assert_eq!(earcut.divide(&points, &holes, &mut Vec::new()), Ok(()));
        earcut.steps.get()
    };
    // Every corner of this is an ear.
    let bow = |count: u32| {
        (0..count)
            .map(|x| [f64::from(x), f64::from(x * x)])
            .collect()
    };
    // One step for each ear, and one for each of the other points
    assert_eq!(steps(&[bow(10)]), 9 + (8 * 7 / 2));
    assert_eq!(steps(&[bow(80)]), 79 + (78 * 77 / 2));
    // With the grid, most steps are for sorting, and few points are near an ear.
    assert!((13_000..15_000).contains(&steps(&[bow(1000)])));

    // Dividing a polygon without ears
    let star = |count: u32| {
        let corner = |index: u32| {
            let angle = f64::from(index * (count / 2)) / f64::from(count) * std::f64::consts::TAU;
            [angle.cos() * 1000.0, angle.sin() * 1000.0].map(f64::round)
        };
        (0..count).map(corner).collect()
    };
    assert!((900..1300).contains(&steps(&[star(41)])));

    // Going around the outline and all holes before for each hole
    let mut rings = vec![frame([0.0, 0.0, 1000.0, 1000.0])];
    rings.extend((0..16).map(|index| {
        let left = f64::from(index) * 10.0;
        frame([left + 2.0, 10.0, left + 7.0, 15.0])
    }));
    assert!((4000..5000).contains(&steps(&rings)));
}

#[test]
fn all_polygons_of_a_drawing_share_the_steps() {
    let (points, holes) = polygon(&without_an_order(&mut Random(3)));
    let mut earcut = Earcut::default();
    let mut triangles = Vec::new();
    let mut divide = |earcut: &mut Earcut| {
        let result = earcut.divide(&points, &holes, &mut triangles);
        assert_eq!(result.is_ok(), !triangles.is_empty());
        result
    };
    assert_eq!(divide(&mut earcut), Ok(()));
    let steps = earcut.steps.get();
    assert!(steps > points.len() as u64);

    with_limits(
        |limits| limits.divide_steps = steps + 1,
        || {
            assert_eq!(divide(&mut earcut), Err(EarcutError::TooLong));
            earcut.start_drawing();
            assert_eq!(divide(&mut earcut), Ok(()));
            assert_eq!(divide(&mut earcut), Err(EarcutError::TooLong));
        },
    );
    with_limits(
        |limits| limits.divide_steps = steps,
        || {
            earcut.start_drawing();
            assert_eq!(divide(&mut earcut), Err(EarcutError::TooLong));
            // It gives up without going on for long.
            assert!(earcut.steps.get() < steps + 1000);
        },
    );
}

#[test]
fn holes_without_points_or_outside_of_the_list_are_ignored() {
    let square = frame([0.0, 0.0, 10.0, 10.0]);
    let expected = Ok(vec![2, 3, 0, 0, 1, 2]);
    for holes in [&[][..], &[4], &[9], &[4, 4], &[9, 4], &[u32::MAX]] {
        assert_eq!(earcut(&square, holes), expected, "{holes:?}");
    }
    let mut points = square;
    points.extend(frame([4.0, 4.0, 6.0, 6.0]));
    let expected = earcut(&points, &[4]);
    assert_eq!(expected.as_ref().map(Vec::len), Ok(24));
    assert_eq!(earcut(&points, &[4, 4]), expected);
    assert_eq!(earcut(&points, &[4, 8]), expected);
    assert_eq!(earcut(&points, &[0, 4]), Ok(vec![]));
    assert_eq!(earcut(&[], &[]), Ok(vec![]));
}

/// The second and the third hole are in order, but only because the fourth has no direction.
#[test]
fn holes_without_a_direction_have_the_place_that_v8_gives_them() {
    let (points, holes) = polygon(&[
        frame([-9.0, -9.0, 40.0, 40.0]),
        vec![[10.0, 10.0], [11.0, 9.0]],
        vec![[10.0, 20.0], [13.0, 21.0]],
        vec![[10.0, 20.0], [10.0, 20.0], [12.0, 18.0]],
        vec![[10.0, 20.0], [12.0, 18.0]],
        vec![[20.0, 10.0], [20.0, 9.0]],
    ]);
    // The indices of PixiJS in Node.js
    let expected = [
        14, 0, 1, 1, 2, 3, 3, 0, 11, 12, 11, 0, 0, 14, 13, 13, 14, 1, 1, 3, 11, 12, 0, 13, 1, 11,
        12, 12, 13, 1,
    ];
    assert_eq!(earcut(&points, &holes).unwrap(), expected);
}

/// The sorting of V8 is only copied for fewer.
#[test]
fn many_holes_can_start_at_the_same_point() {
    let mut rings = vec![frame([-9.0, -9.0, 40.0, 40.0])];
    for index in 0..100 {
        let y = f64::from(index * 7 % 40);
        let second = if index % 3 == 0 { [20.0; 2] } else { [30.0, y] };
        rings.push(vec![[20.0; 2], second, [31.0, y]]);
    }
    let (points, holes) = polygon(&rings);
    let triangles = earcut(&points, &holes).unwrap();
    assert!(triangles.len() > 100);
}

/// The sign of NaN depends on the processor.
#[test]
fn signs_of_zero_and_nan_do_not_change_the_order_of_holes() {
    let mut random = Random(1);
    for _ in 0..20 {
        let mut rings = vec![frame([-9.0, -9.0, 40.0, 40.0])];
        rings.extend((0..70).map(|_| {
            let start = [random.below(2), random.below(2)];
            let second = match random.below(4) as u8 {
                0 => start,
                1 => [f64::NAN, 1.0],
                _ => [2.0 + random.below(3), random.below(4)],
            };
            vec![start, second, [5.0, 2.0 + random.below(3)]]
        }));
        let (points, holes) = polygon(&rings);
        let others = points.iter().map(|point| {
            point.map(|value| {
                let is_changed = (value == 0.0 || value.is_nan()) && random.is_zero(2);
                if is_changed { -value } else { value }
            })
        });
        let others: Ring = others.collect();
        assert_eq!(earcut(&others, &holes), earcut(&points, &holes));
    }
}

#[test]
fn numbers_become_integers_like_in_javascript() {
    let values = [
        (0.9, 0),
        (-1.9, -1),
        (2_147_483_647.5, i32::MAX),
        (2_147_483_648.0, i32::MIN),
        (-2_147_483_648.0, i32::MIN),
        (-2_147_483_649.0, i32::MAX),
        (4_294_967_297.5, 1),
        (1.0e20, 1_661_992_960),
        (f64::INFINITY, 0),
        (f64::NAN, 0),
    ];
    for (value, expected) in values {
        assert_eq!(to_integer(value), expected, "{value}");
    }
}

#[test]
fn the_memory_of_large_polygons_is_not_kept() {
    use crate::graphics::build::{MOST_KEPT, SCRATCH};
    use crate::graphics::{GraphicsPath, build_geometry_from_path};

    let kept_after = |count: usize| {
        let mut path = GraphicsPath::new();
        let points = (0..count).flat_map(|index| [index as f32, (index % 2) as f32]);
        path.poly(points.collect::<Vec<_>>(), true);
        build_geometry_from_path(&path, None);
        SCRATCH.with_borrow(|scratch| scratch.points.capacity())
    };
    assert!((100..=MOST_KEPT).contains(&kept_after(100)));
    assert_eq!(kept_after(MOST_KEPT + 1), 0);
}

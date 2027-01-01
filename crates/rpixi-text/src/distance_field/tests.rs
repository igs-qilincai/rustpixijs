use super::*;

fn rectangle(shape: &mut Shape, from: (f32, f32), to: (f32, f32), clockwise: bool) {
    let mut points = [from, (to.0, from.1), to, (from.0, to.1)].map(|(x, y)| Vector::new(x, -y));
    if !clockwise {
        points.reverse();
    }
    let verbs = [
        Verb::MoveTo,
        Verb::LineTo,
        Verb::LineTo,
        Verb::LineTo,
        Verb::Close,
    ];
    shape.add(&points, &verbs, 0.0, 0.0);
}

fn image(shape: &Shape, kind: DistanceFieldKind) -> Vec<[u8; 4]> {
    let data = draw(shape, 20, 20, DistanceField { kind, range: 4.0 }).unwrap();
    data.as_chunks::<4>().0.to_vec()
}

fn value(image: &[[u8; 4]], x: usize, y: usize) -> u8 {
    let [r, g, b, a] = image[y * 20 + x];
    assert_eq!(a, 255);
    r.min(g).max(r.max(g).min(b))
}

const BOTH: [DistanceFieldKind; 2] = [DistanceFieldKind::Sdf, DistanceFieldKind::Msdf];

#[test]
fn distances_are_those_to_the_edge() {
    for clockwise in [true, false] {
        let mut shape = Shape::default();
        rectangle(&mut shape, (5.0, 5.0), (15.0, 15.0), clockwise);
        for kind in BOTH {
            let image = image(&shape, kind);
            // The pixel centers are at 0.5, and a pixel of distance is a quarter of the values.
            let row: Vec<u8> = (1..11).map(|x| value(&image, x, 10)).collect();
            assert_eq!(
                row,
                [0, 0, 32, 96, 159, 223, 255, 255, 255, 255],
                "{kind:?}"
            );
        }
    }
}

#[test]
fn several_channels_keep_corners_sharp() {
    let mut shape = Shape::default();
    rectangle(&mut shape, (5.0, 5.0), (15.0, 15.0), true);
    let (plain, separate) = (image(&shape, BOTH[0]), image(&shape, BOTH[1]));
    // Outside, the distance to the corner is larger than the one to each of the extended edges.
    assert_eq!(value(&separate, 4, 4), 96);
    assert!(value(&plain, 4, 4) < 90);
    assert_eq!(value(&separate, 3, 3), 32);
    assert_eq!(value(&plain, 3, 3), 0);
    // Where no corner is near, it makes no difference.
    for x in 0..20 {
        for y in 7..13 {
            assert_eq!(value(&separate, x, y), value(&plain, x, y));
        }
    }
}

#[test]
fn overlapping_contours_become_one() {
    let mut whole = Shape::default();
    rectangle(&mut whole, (3.0, 5.0), (17.0, 15.0), true);
    for clockwise in [true, false] {
        let mut parts = Shape::default();
        rectangle(&mut parts, (3.0, 5.0), (10.0, 15.0), clockwise);
        rectangle(&mut parts, (8.0, 5.0), (17.0, 15.0), clockwise);
        // Completely inside, which changes nothing either.
        rectangle(&mut parts, (6.0, 7.0), (12.0, 12.0), clockwise);
        assert_eq!(merge(&parts.contours).unwrap().len(), 1);
        for kind in BOTH {
            let (parts, whole) = (image(&parts, kind), image(&whole, kind));
            let same =
                |at: usize| value(&parts, at % 20, at / 20) == value(&whole, at % 20, at / 20);
            assert!((0..400).all(same), "{kind:?}");
        }
    }
}

#[test]
fn crossing_contours_get_corners_where_they_meet() {
    let mut plus = Shape::default();
    rectangle(&mut plus, (8.0, 2.0), (12.0, 18.0), true);
    rectangle(&mut plus, (2.0, 8.0), (18.0, 12.0), true);
    let merged = merge(&plus.contours).unwrap();
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].iter().filter(|line| line.is_corner).count(), 12);
    let image = image(&plus, DistanceFieldKind::Msdf);
    assert_eq!(value(&image, 10, 10), 223);
    // Next to an inner corner.
    assert_eq!(value(&image, 7, 7), 96);
}

#[test]
fn holes_stay_open() {
    let mut ring = Shape::default();
    rectangle(&mut ring, (2.0, 2.0), (18.0, 18.0), true);
    rectangle(&mut ring, (7.0, 7.0), (13.0, 13.0), false);
    assert_eq!(merge(&ring.contours).unwrap().len(), 2);
    for kind in BOTH {
        let image = image(&ring, kind);
        assert_eq!((value(&image, 10, 10), value(&image, 4, 10)), (0, 255));
        assert_eq!((value(&image, 6, 10), value(&image, 7, 10)), (159, 96));
    }
}

#[test]
fn curves_have_no_corners() {
    // A circle of four arcs.
    let (r, k) = (7.0, 7.0 * 0.552_285);
    let center = |x: f32, y: f32| Vector::new(10.0 + x, -10.0 + y);
    let points = [
        center(r, 0.0),
        center(r, k),
        center(k, r),
        center(0.0, r),
        center(-k, r),
        center(-r, k),
        center(-r, 0.0),
        center(-r, -k),
        center(-k, -r),
        center(0.0, -r),
        center(k, -r),
        center(r, -k),
        center(r, 0.0),
    ];
    let verbs = [
        Verb::MoveTo,
        Verb::CurveTo,
        Verb::CurveTo,
        Verb::CurveTo,
        Verb::CurveTo,
        Verb::Close,
    ];
    let mut circle = Shape::default();
    circle.add(&points, &verbs, 0.0, 0.0);
    let corners = circle.contours[0].iter().filter(|line| line.is_corner);
    assert_eq!(corners.count(), 0);
    assert_eq!(image(&circle, BOTH[0]), image(&circle, BOTH[1]));
}

#[test]
fn a_single_corner_is_sharp_too() {
    // A drop with its tip at the top.
    let points =
        [(10.0, -2.0), (20.0, -18.0), (0.0, -18.0), (10.0, -2.0)].map(|(x, y)| Vector::new(x, y));
    let mut drop = Shape::default();
    drop.add(
        &points,
        &[Verb::MoveTo, Verb::CurveTo, Verb::Close],
        0.0,
        0.0,
    );
    let corners = drop.contours[0].iter().filter(|line| line.is_corner);
    assert_eq!(corners.count(), 1);
    let (plain, separate) = (image(&drop, BOTH[0]), image(&drop, BOTH[1]));
    assert!(value(&separate, 10, 1) > value(&plain, 10, 1));
}

#[test]
fn damaged_outlines_are_harmless() {
    let verbs = [
        Verb::LineTo,
        Verb::CurveTo,
        Verb::QuadTo,
        Verb::Close,
        Verb::MoveTo,
        Verb::LineTo,
    ];
    for bad in [f32::NAN, f32::INFINITY, 1e30] {
        for count in 0..8 {
            let mut points = vec![Vector::new(3.0, -4.0); count];
            points.push(Vector::new(bad, 9.0));
            points.push(Vector::new(7.0, bad));
            let mut shape = Shape::default();
            shape.add(&points, &verbs, 0.0, 0.0);
            draw(
                &shape,
                20,
                20,
                DistanceField {
                    kind: DistanceFieldKind::Msdf,
                    range: 4.0,
                },
            );
        }
    }
    let empty = Shape::default();
    assert!(
        draw(
            &empty,
            20,
            20,
            DistanceField {
                kind: DistanceFieldKind::Sdf,
                range: 4.0
            }
        )
        .is_none()
    );
}

#[test]
fn damaged_outlines_are_refused_before_they_take_long() {
    // Nearly every line crosses every other one.
    let count = 4000;
    let mut state = 12345_u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) as f32 / 655.36
    };
    let points: Vec<Vector> = (0..count).map(|_| Vector::new(next(), next())).collect();
    let mut verbs = vec![Verb::LineTo; count];
    verbs[0] = Verb::MoveTo;
    let mut shape = Shape::default();
    shape.add(&points, &verbs, 0.0, 100.0);
    let field = DistanceField {
        kind: DistanceFieldKind::Msdf,
        range: 4.0,
    };
    assert!(draw(&shape, 100, 100, field).is_none());

    let mut shape = Shape::default();
    rectangle(&mut shape, (1.0, 1.0), (9.0, 9.0), true);
    assert!(draw(&shape, 2000, 2000, field).is_some());
    assert!(draw(&shape, 2000, 8000, field).is_none());
}

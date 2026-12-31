use super::*;
use crate::interface::GradientOptions;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RED: ColorStop = ColorStop {
    offset: 0.0,
    color: [1.0, 0.0, 0.0, 1.0],
};
const BLUE: ColorStop = ColorStop {
    offset: 1.0,
    color: [0.0, 0.0, 1.0, 1.0],
};

fn linear(start: [f32; 2], end: [f32; 2], options: GradientOptions) -> Rc<Gradient> {
    let kind = GradientKind::Linear {
        start: start.into(),
        end: end.into(),
    };
    Rc::new(Gradient::new(kind, vec![RED, BLUE], options))
}

fn radial(radius: f32, stops: Vec<ColorStop>) -> Rc<Gradient> {
    let kind = GradientKind::Radial {
        center: Point::splat(0.5),
        inner_radius: 0.0,
        outer_center: Point::splat(0.5),
        outer_radius: radius,
        scale: 1.0,
        rotation: 0.0,
    };
    Rc::new(Gradient::new(kind, stops, GradientOptions::default()))
}

#[test]
fn linear_gradients_go_from_the_first_to_the_last_color() {
    let gradient = linear([0.0, 0.0], [1.0, 0.0], GradientOptions::default());
    let pixels = pixels(&gradient);
    assert_eq!(pixels.len(), 256 * 4);
    assert_eq!(pixels[..4], [255, 0, 0, 255]);
    assert_eq!(pixels[255 * 4..], [0, 0, 255, 255]);
    let middle = &pixels[128 * 4..129 * 4];
    assert!((126..=129).contains(&middle[0]) && (126..=129).contains(&middle[2]));
}

#[test]
fn reversed_gradients_are_mirrored() {
    let forward = pixels(&linear([0.0, 0.0], [1.0, 0.0], GradientOptions::default()));
    let reversed = pixels(&linear([1.0, 0.0], [0.0, 0.0], GradientOptions::default()));
    let forward: Vec<_> = forward
        .as_chunks::<4>()
        .0
        .iter()
        .rev()
        .flatten()
        .copied()
        .collect();
    assert_eq!(forward, reversed);
}

#[test]
fn the_matrix_of_a_global_gradient_covers_the_line() {
    let options = GradientOptions {
        space: TextureSpace::Global,
        ..GradientOptions::default()
    };
    let gradient = linear([100.0, 50.0], [100.0, 250.0], options);
    let matrix = gradient_matrix(&gradient);
    let assert_at = |x: f32, expected: [f32; 2]| {
        let point = matrix.apply(Point::new(x, 0.0));
        assert!((point.x - expected[0]).abs() < 1.0e-3 && (point.y - expected[1]).abs() < 1.0e-3);
    };
    assert_at(0.0, [100.0, 50.0]);
    assert_at(256.0, [100.0, 250.0]);
}

#[test]
fn radial_gradients_have_the_first_color_in_the_center_and_the_last_in_the_corners() {
    let gradient = radial(0.5, vec![RED, BLUE]);
    let pixels = pixels(&gradient);
    assert_eq!(pixels.len(), 256 * 256 * 4);
    assert_eq!(pixels[..4], [0, 0, 255, 255]);
    let center = (128 * 256 + 128) * 4;
    assert!(pixels[center] > 250 && pixels[center + 2] < 5);
}

#[test]
fn gradients_can_be_anywhere() {
    let options = || GradientOptions {
        space: TextureSpace::Global,
        ..GradientOptions::default()
    };
    let assert_corners = |gradient: &Gradient, end: [f32; 2], expected: [[f32; 2]; 2]| {
        let matrix = gradient_matrix(gradient);
        for (point, [x, y]) in [Point::ZERO, end.into()].into_iter().zip(expected) {
            let point = matrix.apply(point);
            assert!((point.x - x).abs() < 1.0e-3 && (point.y - y).abs() < 1.0e-3);
        }
    };
    // A line that goes up is mirrored instead.
    let up = linear([10.0, 50.0], [40.0, 10.0], options());
    assert_corners(&up, [256.0, 0.0], [[10.0, 10.0], [40.0, 50.0]]);

    let kind = GradientKind::Radial {
        center: Point::new(25.0, 80.0),
        inner_radius: 0.0,
        outer_center: Point::new(30.0, 70.0),
        outer_radius: 20.0,
        scale: 1.0,
        rotation: 0.0,
    };
    let circle = Gradient::new(kind, vec![RED, BLUE], options());
    assert_corners(&circle, [256.0; 2], [[10.0, 50.0], [50.0, 90.0]]);
    // The first color is where the center of the inner circle is.
    let pixels = pixels(&circle);
    let reddest = (0..256 * 256)
        .max_by_key(|index| pixels[index * 4])
        .unwrap();
    let [x, y] = [reddest % 256, reddest / 256];
    assert!(
        (94..=97).contains(&x) && (190..=193).contains(&y),
        "{x} {y}"
    );
}

#[test]
fn unusual_gradients_have_pixels() {
    for stops in [
        vec![],
        vec![RED],
        vec![ColorStop {
            offset: f32::NAN,
            ..RED
        }],
    ] {
        for radius in [0.0, -1.0, f32::NAN, f32::INFINITY, 1.0e30] {
            assert_eq!(pixels(&radial(radius, stops.clone())).len(), 256 * 256 * 4);
        }
    }
    for size in [0, 1, u32::MAX] {
        let options = GradientOptions {
            texture_size: size,
            ..GradientOptions::default()
        };
        let gradient = linear([0.0, 0.0], [0.0, 0.0], options);
        let expected = size.clamp(1, LARGEST_SIZE) as usize * 4;
        assert_eq!(pixels(&gradient).len(), expected);
        _ = gradient_matrix(&gradient);
    }
}

#[test]
fn stops_are_sorted_without_changing_the_order_of_equal_ones() {
    let stop = |offset, color| ColorStop { offset, color };
    let [red, green, blue] = [
        [1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0, 1.0],
    ];
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(1.0, 0.0),
    };
    // From red to green, then from blue to red
    let stops = vec![
        stop(1.0, red),
        stop(0.5, green),
        stop(0.5, blue),
        stop(0.0, red),
    ];
    let pixels = pixels(&Gradient::new(kind, stops, GradientOptions::default()));
    let pixel = |index: usize| &pixels[index * 4..][..4];
    assert_eq!(pixel(0), [254, 1, 0, 255]);
    assert_eq!(pixel(127), [1, 254, 0, 255]);
    assert_eq!(pixel(128), [1, 0, 254, 255]);
    assert_eq!(pixel(255), [254, 0, 1, 255]);
}

#[test]
fn the_last_stop_in_the_list_surrounds_a_radial_gradient() {
    let green = ColorStop {
        offset: 0.5,
        color: [0.0, 1.0, 0.0, 1.0],
    };
    let clear = ColorStop {
        offset: 1.0,
        color: [0.0; 4],
    };
    let corner = |stops: Vec<ColorStop>| {
        let pixels = pixels(&radial(0.5, stops));
        [pixels[0], pixels[1], pixels[2], pixels[3]]
    };
    // The color outside of the circle is that of the highest offset, on top of the last one in the list.
    assert_eq!(corner(vec![RED, green, clear]), [0, 0, 0, 0]);
    assert_eq!(corner(vec![clear, RED, green]), [0, 255, 0, 255]);
    assert_eq!(corner(vec![BLUE, green, RED]), [0, 0, 255, 255]);
}

#[test]
fn stops_without_a_place_are_ignored() {
    let stops = |extra: Option<ColorStop>| [RED, BLUE].into_iter().chain(extra).collect();
    let nowhere = ColorStop {
        offset: f32::NAN,
        color: [0.0, 1.0, 0.0, 1.0],
    };
    let [with, without] = [Some(nowhere), None].map(|stop| pixels(&radial(0.5, stops(stop))));
    assert_eq!(with, without);
}

/// The gradient is less high than its texture, so its edge goes through the middle of the first row of pixels.
#[test]
fn the_edge_of_a_stretched_radial_gradient_is_mixed_with_the_background() {
    let kind = GradientKind::Radial {
        center: Point::splat(0.5),
        inner_radius: 0.0,
        outer_center: Point::splat(0.5),
        outer_radius: 0.5,
        scale: 0.75,
        rotation: 0.0,
    };
    let options = GradientOptions {
        texture_size: 4,
        ..GradientOptions::default()
    };
    let pixels = pixels(&Gradient::new(kind, vec![BLUE, RED], options));
    let pixel = |x: usize, y: usize| pixels.as_chunks::<4>().0[y * 4 + x];
    // Outside of the circle, there is only the blue of its edge, half of it over the red background.
    for [red, green, blue, alpha] in [pixel(0, 0), pixel(3, 3)] {
        assert!((127..=128).contains(&red) && (127..=128).contains(&blue));
        assert_eq!([green, alpha], [0, 255]);
    }
    // The second row is completely inside of the gradient, at (1.5, 0.5 / 0.75) from the center of a circle with the
    // radius 2.
    assert_eq!(pixel(0, 1), [46, 0, 209, 255]);
}

#[test]
fn positions_in_a_radial_gradient_are_the_last_circles_through_a_point() {
    let circles = |offset: Vertex, radius: f64, growth: f64| Circles {
        start: [10.0, 20.0],
        offset,
        radius,
        growth,
    };
    // Growing, shrinking, moving faster than growing, and moving at the same speed
    for circles in [
        circles([3.0, -4.0], 2.0, 10.0),
        circles([3.0, -4.0], 12.0, -9.0),
        circles([30.0, 40.0], 5.0, 7.0),
        circles([3.0, 4.0], 2.0, 5.0),
    ] {
        let distance = |[x, y]: Vertex, time: f64| {
            let center = [
                10.0 + (circles.offset[0] * time),
                20.0 + (circles.offset[1] * time),
            ];
            let radius = circles.radius + (circles.growth * time);
            (radius >= 0.0).then(|| (x - center[0]).hypot(y - center[1]) - radius)
        };
        let mut found = 0;
        for index in 0..100 {
            let point = [
                f64::from(index % 10) * 5.0 - 11.0,
                f64::from(index / 10) * 6.0 - 7.0,
            ];
            let position = circles.position(point);
            if let Some(time) = position {
                found += 1;
                assert!(distance(point, time).unwrap().abs() < 1.0e-9);
            }
            // The distance does not become zero again later.
            let first = position.unwrap_or(-50.0) + 1.0e-6;
            let later =
                (0..2000).filter_map(|step| distance(point, first + (f64::from(step) * 0.05)));
            let signs: Vec<_> = later.map(|distance| distance > 0.0).collect();
            assert!(
                signs.iter().all(|sign| *sign == signs[0]),
                "{point:?} {position:?}"
            );
        }
        assert!(found > 10);
    }
}

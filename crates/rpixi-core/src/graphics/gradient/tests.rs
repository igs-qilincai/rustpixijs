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

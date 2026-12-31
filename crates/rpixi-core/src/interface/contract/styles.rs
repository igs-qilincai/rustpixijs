use crate::interface::{
    ColorStop, Gradient, GradientKind, GradientOptions, Pattern, Repetition, Texture,
    TextureDescriptor, TextureLibrary, TextureSpace,
};
use crate::math::{Matrix, Point};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn gradients_keep_the_order_of_their_stops() {
    let stops = [(1.0, 0.1), (0.0, 0.2), (0.5, 0.3), (0.5, 0.4), (0.0, 0.5)];
    let stops = stops.map(|(offset, red)| ColorStop {
        offset,
        color: [red, 0.0, 0.0, 1.0],
    });
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(1.0, 0.0),
    };
    let gradient = Gradient::new(kind, stops.to_vec(), GradientOptions::default());
    assert_eq!(gradient.stops(), stops);
}

#[test]
fn patterns_repeat_in_global_space_unless_told_otherwise() {
    let mut library = TextureLibrary::default();
    let id = library.create(TextureDescriptor::new(1, 1), vec![0; 4]);
    let texture = Texture::from(id.unwrap());
    let pattern = Pattern::new(texture.clone());
    assert_eq!(pattern.texture.source(), texture.source());
    assert_eq!(pattern.repetition, Repetition::Repeat);
    assert_eq!(pattern.transform, Matrix::IDENTITY);
    assert_eq!(pattern.space, TextureSpace::Global);
}

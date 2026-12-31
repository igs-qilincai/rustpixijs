// Ported from PixiJS v8.24.0 src/color/__tests__/Color.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::*;

struct Expected {
    array: [f32; 4],
    hexa: &'static str,
    number: u32,
    rgba_string: &'static str,
    uint8_rgb_array: [u8; 3],
}

const TRANSPARENT: Expected = Expected {
    array: [0.0, 0.0, 0.0, 0.0],
    hexa: "#00000000",
    number: 0,
    rgba_string: "rgba(0,0,0,0)",
    uint8_rgb_array: [0, 0, 0],
};
const BLACK: Expected = Expected {
    array: [0.0, 0.0, 0.0, 1.0],
    hexa: "#000000ff",
    number: 0,
    rgba_string: "rgba(0,0,0,1)",
    uint8_rgb_array: [0, 0, 0],
};
const WHITE: Expected = Expected {
    array: [1.0, 1.0, 1.0, 1.0],
    hexa: "#ffffffff",
    number: 0xffffff,
    rgba_string: "rgba(255,255,255,1)",
    uint8_rgb_array: [255, 255, 255],
};
const RED: Expected = Expected {
    array: [1.0, 0.0, 0.0, 1.0],
    hexa: "#ff0000ff",
    number: 0xff0000,
    rgba_string: "rgba(255,0,0,1)",
    uint8_rgb_array: [255, 0, 0],
};
const SEMI_RED: Expected = Expected {
    array: [1.0, 0.0, 0.0, 0.5],
    hexa: "#ff000080",
    number: 0xff0000,
    rgba_string: "rgba(255,0,0,0.5)",
    uint8_rgb_array: [255, 0, 0],
};
// A hex alpha byte is exact: 0x80 is 128 / 255, not 0.5.
const SEMI_RED_HEX: Expected = Expected {
    array: [1.0, 0.0, 0.0, 128.0 / 255.0],
    rgba_string: "rgba(255,0,0,0.501960813999176)",
    ..SEMI_RED
};

#[track_caller]
fn assert_color(source: impl Into<ColorSource>, expected: &Expected) {
    let source = source.into();
    let color = Color::new(source.clone()).unwrap();
    let [r, g, b, a] = expected.array;
    assert_eq!(color.to_array(), expected.array, "{source:?}");
    assert_eq!(color.to_rgb_array(), [r, g, b], "{source:?}");
    assert_eq!(color.to_hex(), expected.hexa[..7], "{source:?}");
    assert_eq!(color.to_hexa(), expected.hexa, "{source:?}");
    assert_eq!(color.to_number(), expected.number, "{source:?}");
    assert_eq!(color.to_rgb(), RgbColor { r, g, b }, "{source:?}");
    assert_eq!(color.to_rgba(), RgbaColor { r, g, b, a }, "{source:?}");
    assert_eq!(color.to_rgba_string(), expected.rgba_string, "{source:?}");
    assert_eq!(
        color.to_uint8_rgb_array(),
        expected.uint8_rgb_array,
        "{source:?}"
    );
}

#[test]
fn rejects_invalid_values() {
    assert_eq!(
        Color::new(-1).unwrap_err(),
        ColorError::Invalid(ColorSource::Number(-1))
    );
    assert!(Color::new(0x100_0000).is_err());
    for text in ["", "0xfffff", "#ff", "ff"] {
        assert_eq!(
            Color::new(text).unwrap_err(),
            ColorError::Invalid(ColorSource::Text(text.into()))
        );
    }

    assert_eq!(
        ColorSource::try_from(&[1.0, 1.0][..]),
        Err(ColorError::ComponentCount(2))
    );
    assert_eq!(
        ColorSource::try_from(&[255, 255][..]),
        Err(ColorError::ComponentCount(2))
    );
    assert_eq!(
        ColorSource::try_from(&[1.0, 1.0, 1.0, 1.0, 0.0][..]),
        Err(ColorError::ComponentCount(5))
    );
}

#[test]
fn invalid_value_leaves_the_color_unchanged() {
    let mut color = Color::new(0xff0000).unwrap();
    for _ in 0..2 {
        assert!(color.set_value("no-such-color").is_err());
        assert!(color.multiply("no-such-color").is_err());
        assert_eq!(color.value(), Some(&ColorSource::Number(0xff0000)));
        assert_eq!(color.to_number(), 0xff0000);
    }
}

#[test]
fn accepts_values_out_of_range() {
    assert_eq!(
        Color::new([1.0, 1.0, -1.0, 1.0]).unwrap().to_array(),
        [1.0, 1.0, 0.0, 1.0]
    );
    assert_eq!(
        Color::new([1.0, 1.0, 1.1, 1.0]).unwrap().to_array(),
        [1.0; 4]
    );
    let source = RgbaColor {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.1,
    };
    assert_eq!(Color::new(source).unwrap().alpha(), 1.0);
}

#[test]
fn defaults_to_white() {
    assert_eq!(Color::default().to_hexa(), "#ffffffff");
}

#[test]
fn clones_value_and_components() {
    let color = Color::new("red").unwrap();
    let color2 = color.clone();
    assert_eq!(color.value(), color2.value());
    assert_eq!(color.to_array(), color2.to_array());
}

#[test]
fn converts_arrays() {
    assert_color([0.0, 0.0, 0.0, 0.0], &TRANSPARENT);
    assert_color([1.0, 0.0, 0.0, 0.5], &SEMI_RED);
    assert_color([1.0, 0.0, 0.0], &RED);
    assert_color([0.0, 0.0, 0.0], &BLACK);
    assert_color([1.0, 1.0, 1.0], &WHITE);
    assert_color([1.0, 1.0, 1.0, 1.0], &WHITE);

    assert_color([255, 0, 0], &RED);
    assert_color([0, 0, 0], &BLACK);
    assert_color([255, 255, 255], &WHITE);
    assert_color([255, 0, 0, 128], &SEMI_RED_HEX);

    assert_color(
        ColorSource::try_from(&[1.0, 0.0, 0.0, 0.5][..]).unwrap(),
        &SEMI_RED,
    );
    assert_color(ColorSource::try_from(&[255, 0, 0][..]).unwrap(), &RED);
}

#[test]
fn converts_names_and_hex() {
    for (text, expected) in [
        ("transparent", TRANSPARENT),
        ("white", WHITE),
        ("red", RED),
        ("Red", RED),
        ("black", BLACK),
        ("F00", RED),
        ("f00", RED),
        ("#f00", RED),
        ("ff0000", RED),
        ("0xff0000", RED),
        ("#ff0000", RED),
        ("ff000080", SEMI_RED_HEX),
        ("#ff000080", SEMI_RED_HEX),
        ("0xff000080", SEMI_RED_HEX),
        ("#ffffff", WHITE),
        ("#fff", WHITE),
        ("fff", WHITE),
        ("0xfff", WHITE),
        ("#000", BLACK),
        ("#000000", BLACK),
        ("#00000000", TRANSPARENT),
    ] {
        assert_color(text, &expected);
    }
}

#[test]
fn converts_numbers() {
    assert_color(0xff0000, &RED);
    assert_color(0xffffff, &WHITE);
    assert_color(0, &BLACK);
}

#[test]
fn converts_rgb() {
    let rgb = |r, g, b| RgbColor { r, g, b };
    let rgba = |r, g, b, a| RgbaColor { r, g, b, a };
    assert_color(rgb(255.0, 0.0, 0.0), &RED);
    assert_color(rgba(255.0, 0.0, 0.0, 0.5), &SEMI_RED);
    assert_color(rgb(0.0, 0.0, 0.0), &BLACK);
    assert_color(rgba(0.0, 0.0, 0.0, 1.0), &BLACK);
    assert_color(rgba(0.0, 0.0, 0.0, 0.0), &TRANSPARENT);
    assert_color(rgb(255.0, 255.0, 255.0), &WHITE);
    assert_color(rgba(255.0, 255.0, 255.0, 1.0), &WHITE);

    for (text, expected) in [
        ("rgb(255, 0, 0)", RED),
        ("rgba(255, 0, 0, 0.5)", SEMI_RED),
        ("rgba(255, 0, 0, 50%)", SEMI_RED),
        ("rgba(100% 0% 0% / 50%)", SEMI_RED),
        ("rgba(255, 255, 255)", WHITE),
        ("rgba(255, 255, 255, 100%)", WHITE),
        ("rgba(100% 100% 100% / 100%)", WHITE),
        ("rgba(0, 0, 0)", BLACK),
        ("rgba(0, 0, 0, 0)", TRANSPARENT),
        ("rgba(0% 0% 0% / 0%)", TRANSPARENT),
    ] {
        assert_color(text, &expected);
    }
}

#[test]
fn converts_hsl_and_hsv() {
    let (h, s, l) = (0.0, 100.0, 50.0);
    assert_color(HslColor { h, s, l }, &RED);
    assert_color(HslaColor { h, s, l, a: 0.5 }, &SEMI_RED);
    let black = HslaColor {
        a: 1.0,
        ..HslaColor::default()
    };
    assert_color(black, &BLACK);

    for (text, expected) in [
        ("hsl(0, 100%, 50%)", RED),
        ("hsla(0, 100%, 50%, 0.5)", SEMI_RED),
        ("hsla(0, 0%, 0%, 1)", BLACK),
        ("hsla(0, 0%, 0%, 0)", TRANSPARENT),
    ] {
        assert_color(text, &expected);
    }

    let v = 100.0;
    assert_color(HsvColor { h, s, v }, &RED);
    assert_color(HsvaColor { h, s, v, a: 0.5 }, &SEMI_RED);
    let black = HsvaColor {
        a: 1.0,
        ..HsvaColor::default()
    };
    assert_color(black, &BLACK);
    assert_color(HsvaColor::default(), &TRANSPARENT);
}

#[test]
fn converts_every_hue_sector() {
    for (degrees, expected) in [
        (0, 0xff0000),
        (60, 0xffff00),
        (120, 0x00ff00),
        (180, 0x00ffff),
        (240, 0x0000ff),
        (300, 0xff00ff),
        (360, 0xff0000),
        (-60, 0xff00ff),
        (480, 0x00ff00),
        (30, 0xff8000),
        (20, 0xff5500),
        (80, 0xaaff00),
        (140, 0x00ff55),
        (200, 0x00aaff),
        (260, 0x5500ff),
        (320, 0xff00aa),
    ] {
        let color = Color::new(format!("hsl({degrees}, 100%, 50%)")).unwrap();
        assert_eq!(color.to_number(), expected, "{degrees}");
    }
    for (text, expected) in [
        ("hsl(120deg 100% 50%)", 0x00ff00),
        ("hsl(0.5turn, 100%, 50%)", 0x00ffff),
        ("hsl(200grad 100% 50% / 1)", 0x00ffff),
        ("hsl(3.141592653589793rad, 100%, 50%)", 0x00ffff),
        // colord ignores a unit that is not lowercase.
        ("HSL(120TURN, 100%, 50%)", 0x00ff00),
    ] {
        assert_eq!(Color::new(text).unwrap().to_number(), expected, "{text}");
    }
}

#[test]
fn follows_the_grammar_of_colord() {
    for text in [
        " #ff0000 ",
        "\u{feff}red\n",
        "RGB(255,0,0)",
        "rgba( 255 , 0 , 0 )",
        "rgb(255 0 0)",
        "rgb(+255 -0 .0/1)",
        "rgb(300, -5, 0)",
        "#f00f",
    ] {
        assert_eq!(Color::new(text).unwrap().to_hexa(), "#ff0000ff", "{text}");
    }
    for text in [
        // Only strings starting with `#` may have four digits or surrounding whitespace.
        "f00f",
        "0xf00f",
        " f00 ",
        "#ff0000f",
        "0x",
        "#",
        "rgb",
        "rgb()",
        "rgb(255, 0)",
        "rgb(255, 0%, 0)",
        "rgb(255, 0, 0",
        "rgb(255, 0, 0))",
        "rgb(255, 0 0)",
        "rgb(255 0 0 1)",
        "rgb(255 0 0, 1)",
        "rgb(255, 0, 0 / 1)",
        "rgb(1e2, 0, 0)",
        "rgb(1., 0, 0)",
        "rgb (255, 0, 0)",
        "rgbaa(255, 0, 0)",
        "hsl(0, 100, 50)",
        "hsl(0 100%50%)",
        "hsv(0, 100%, 100%)",
        "\u{85}red",
        "\u{e9}\u{e9}\u{e9}",
        "hsl(1\u{e9}\u{e9}, 0%, 0%)",
    ] {
        assert!(Color::new(text).is_err(), "{text}");
    }
}

#[test]
fn clamps_inputs_over_1() {
    let color = Color::new("rgba(150% 150% 150% / 150%)").unwrap();
    assert_eq!(color.to_array(), [1.0; 4]);
}

#[test]
fn clamps_when_premultiplying() {
    let mut color = Color::new(0xffffff).unwrap();
    color.premultiply(2.0, true);
    assert_eq!(color.to_array(), [1.0; 4]);
}

#[test]
fn clamps_when_multiplying() {
    let mut color = Color::new(0xffffff).unwrap();
    color.multiply([1.1, 1.1, 1.1]).unwrap().set_alpha(1.1);
    assert_eq!(color.to_array(), [1.0; 4]);
}

#[test]
fn multiplies() {
    let mut color = Color::new([0.5; 4]).unwrap();
    color.multiply([0.5; 4]).unwrap();
    assert_eq!(color.to_array(), [0.25; 4]);
    // 0.25 * 255 = 63.75, which rounds to 0x40
    assert_eq!(color.to_number(), 0x404040);
}

#[test]
fn rounds_the_same_way_in_every_output() {
    let color = Color::new([0.5, 0.25, 0.75]).unwrap();
    assert_eq!(color.to_uint8_rgb_array(), [0x80, 0x40, 0xbf]);
    assert_eq!(color.to_rgba_string(), "rgba(128,64,191,1)");
    assert_eq!(color.to_number(), 0x8040bf);
    assert_eq!(color.to_hex(), "#8040bf");
    assert_eq!(color.to_hexa(), "#8040bfff");
    assert_eq!(color.to_bgr_number(), 0xbf4080);
    assert_eq!(color.to_little_endian_number(), color.to_bgr_number());
}

#[test]
fn modifying_invalidates_the_value() {
    let mut color = Color::new(0xff0000).unwrap();
    assert_eq!(color.value(), Some(&ColorSource::Number(0xff0000)));
    color.multiply(0xcccccc).unwrap();
    assert_eq!(color.value(), None);
    color.set_value(0x999999).unwrap();
    assert_eq!(color.value(), Some(&ColorSource::Number(0x999999)));
}

#[test]
fn setting_the_same_number_after_set_alpha_resets_alpha() {
    let mut color = Color::default();
    color.set_value(0xffffff).unwrap().set_alpha(0.8);
    assert_eq!(color.to_hexa(), "#ffffffcc");
    color.set_value(0xffffff).unwrap();
    assert_eq!(color.to_hexa(), "#ffffffff");
    assert_eq!(color.alpha(), 1.0);
}

#[test]
fn premultiplies() {
    let mut color = Color::new([0.5, 0.5, 0.5, 1.0]).unwrap();
    color.premultiply(0.5, true);
    assert_eq!(color.to_array(), [0.25, 0.25, 0.25, 0.5]);

    let mut color = Color::new([0.5, 0.5, 0.5, 1.0]).unwrap();
    color.premultiply(0.5, false);
    assert_eq!(color.to_array(), [0.5; 4]);
}

#[test]
fn packs_premultiplied_integers() {
    let color = Color::new([0.5, 0.5, 0.5, 1.0]).unwrap();
    assert_eq!(color.to_premultiplied(0.0, true), 0);
    assert_eq!(color.to_premultiplied(0.0, false), 0x808080);
    assert_eq!(color.to_premultiplied(0.5, true), 0x7f404040);
    assert_eq!(color.to_premultiplied(0.5, false), 0x7f808080);
    assert_eq!(color.to_premultiplied(1.0, true), 0xff808080);

    // Every channel rounds half up.
    let odd = Color::new(0xff0301).unwrap();
    assert_eq!(odd.to_premultiplied(0.5, true), 0x7f800201);

    // Out of range values wrap instead of panicking.
    assert_eq!(color.to_premultiplied(2.0, false), 0xfe808080);
    assert_eq!(color.to_premultiplied(-0.5, false), 0x81808080);
    assert_eq!(color.to_premultiplied(f32::NAN, true), 0);
    color.to_premultiplied(f32::MAX, true);
}

#[test]
fn value_keeps_the_clamped_source() {
    let color = Color::new([2.0, 0.0, -0.0, 1.0]).unwrap();
    assert_eq!(
        color.value(),
        Some(&ColorSource::RgbaFloats([1.0, 0.0, 0.0, 1.0]))
    );
}

#[test]
fn formats_tiny_alpha_like_javascript() {
    let string_with_alpha = |alpha| {
        let mut color = Color::default();
        color.set_alpha(alpha);
        color.to_rgba_string()
    };
    assert_eq!(
        string_with_alpha(1e-7),
        "rgba(255,255,255,1.0000000116860974e-7)"
    );
    assert_eq!(string_with_alpha(-0.0), "rgba(255,255,255,0)");
}

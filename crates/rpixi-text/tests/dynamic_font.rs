//! Bitmap fonts made from the fonts in `tests/fonts`.

use rpixi_core::interface::{ColorStop, Gradient, GradientKind, GradientOptions, Paint};
use rpixi_core::math::Point;
use rpixi_text::TextError;
use rpixi_text::bitmap_layout::BitmapTextLayout;
use rpixi_text::dynamic_font::{
    ALPHANUMERIC, CharacterSet, DynamicBitmapFont, DynamicFontKey, DynamicFontOptions, GlyphCell,
    page_gradient, resolve_characters,
};
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{layout_text, measure_advance};
use rpixi_text::paint::GlyphPart;
use rpixi_text::raster::rasterize;
use rpixi_text::style::{DropShadow, FontStyle, StrokeStyle, TextStyle};

fn library() -> FontLibrary {
    let mut fonts = FontLibrary::new();
    for name in [
        "RpixiTestSans.ttf",
        "RpixiTestTC.otf",
        "RpixiTestVariable.ttf",
        "RpixiTestSized.ttf",
        "RpixiTestOptical.ttf",
        "RpixiTestEmoji.ttf",
    ] {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
        let data = std::fs::read(directory.join(name)).unwrap();
        fonts.add(data, &FontDescriptor::default()).unwrap();
    }
    fonts
}

fn style() -> TextStyle {
    TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned()],
        font_size: 20.0,
        ..TextStyle::default()
    }
}

fn stroked(width: f32) -> TextStyle {
    TextStyle {
        stroke: Some(StrokeStyle {
            width,
            ..StrokeStyle::default()
        }),
        ..style()
    }
}

fn shadowed(distance: f32) -> TextStyle {
    TextStyle {
        drop_shadow: Some(DropShadow {
            distance,
            ..DropShadow::default()
        }),
        ..style()
    }
}

/// Draws the cells and checks that each image stays in its cell.
fn assert_inside(fonts: &mut FontLibrary, cells: &[GlyphCell]) {
    for cell in cells {
        let draws: Vec<_> = cell
            .draws()
            .map(|draw| (draw.key, draw.x, draw.y, draw.is_shadow))
            .collect();
        assert!(!draws.is_empty());
        for (key, x, y, _) in draws.into_iter().filter(|draw| !draw.3) {
            let image = rasterize(fonts, &key).unwrap();
            let (left, top) = (x + image.left, y + image.top);
            assert!(left >= cell.x as i32 && top >= cell.y as i32, "{cell:?}");
            assert!(left + image.width as i32 <= (cell.x + cell.width) as i32);
            assert!(top + image.height as i32 <= (cell.y + cell.height) as i32);
        }
    }
}

fn assert_apart(cells: &[GlyphCell]) {
    for (index, a) in cells.iter().enumerate() {
        for b in &cells[index + 1..] {
            let beside = a.x + a.width <= b.x || b.x + b.width <= a.x;
            let above = a.y + a.height <= b.y || b.y + b.height <= a.y;
            assert!(a.page != b.page || beside || above);
        }
    }
}

#[test]
fn character_sets_are_resolved() {
    let all = resolve_characters(&ALPHANUMERIC).unwrap();
    assert_eq!(all.len(), 26 + 26 + 10 + 1);
    assert!(all.starts_with("abc") && all.ends_with("789 "));
    let sets = [CharacterSet::Range('0', '2'), CharacterSet::Each("né")];
    assert_eq!(resolve_characters(&sets).unwrap(), "012né");
    assert_eq!(
        resolve_characters(&[CharacterSet::Range('a', 'a')]).unwrap(),
        "a"
    );
    for wrong in [
        &[CharacterSet::Range('b', 'a')][..],
        &[],
        &[CharacterSet::Each("")],
    ] {
        assert!(matches!(
            resolve_characters(wrong),
            Err(TextError::InvalidCharacters(_))
        ));
    }
}

#[test]
fn glyphs_are_drawn_once_when_they_are_needed() {
    let mut fonts = library();
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), options).unwrap();
    assert_eq!(
        (
            font.page_count(),
            font.page_pixels(),
            font.page_resolution()
        ),
        (0, 512, 1.0)
    );
    let id = font.face().id();

    let cells = font.ensure_characters(&mut fonts, "Hello\n World").unwrap();
    let texts: Vec<&str> = font
        .face()
        .glyphs()
        .iter()
        .map(|glyph| &*glyph.text)
        .collect();
    assert_eq!(texts, ["H", "e", "l", "o", "\n", " ", "W", "r", "d"]);
    assert_eq!(
        cells.iter().map(|cell| cell.glyph).collect::<Vec<_>>(),
        [0, 1, 2, 3, 6, 7, 8]
    );
    assert_ne!(font.face().id(), id);
    assert_eq!(font.page_count(), 1);
    assert_inside(&mut fonts, &cells);
    assert_apart(&cells);

    let id = font.face().id();
    assert!(
        font.ensure_characters(&mut fonts, "lo He")
            .unwrap()
            .is_empty()
    );
    assert_eq!(font.face().id(), id);
}

#[test]
fn metrics_are_for_a_size_of_100() {
    let mut fonts = library();
    let hundred = TextStyle {
        font_size: 100.0,
        ..style()
    };
    let expected = layout_text(&mut fonts, "W", &hundred).unwrap();
    let options = DynamicFontOptions {
        resolution: 2.0,
        ..DynamicFontOptions::default()
    };
    for (font, size) in [
        (
            DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), options.clone()),
            100.0,
        ),
        (
            DynamicBitmapFont::for_size(&mut fonts, &style(), options.clone()),
            20.0,
        ),
    ] {
        let mut font = font.unwrap();
        let cells = font.ensure_characters(&mut fonts, "W").unwrap();
        let metrics = *font.face().metrics();
        assert_eq!((metrics.size, metrics.rendered_size), (100.0, size));
        assert_eq!(metrics.font_height, expected.font_metrics.font_size);
        assert_eq!(metrics.line_height, metrics.font_height);
        assert_eq!(font.page_pixels(), 1024);
        let scale = size / 100.0;
        assert_eq!(font.page_resolution(), 2.0 * scale);

        let glyph = &font.face().glyphs()[0];
        let advance = measure_advance(&mut fonts, "W", &hundred).unwrap();
        assert!((glyph.x_advance - advance).abs() < 0.001);
        assert_eq!(
            (glyph.x_offset, glyph.y_offset),
            (-4.0 / scale, -4.0 / scale)
        );
        let (page, frame) = glyph.image.unwrap();
        let width = ((expected.width * scale).ceil() + 8.0) / scale;
        assert_eq!((page, frame.x, frame.y), (0, 0.0, 0.0));
        assert!((frame.width - width).abs() < 0.001);
        assert!((frame.height - expected.height - 8.0 / scale).abs() < 0.001);
        assert_eq!(cells[0].width, (width * 2.0 * scale).round() as u32);
        assert_inside(&mut fonts, &cells);
    }
}

/// Chrome draws a font for 17.3 px at 17.29 px, and the advances come from there.
#[test]
fn advances_are_those_of_the_drawing() {
    let mut fonts = library();
    let style = TextStyle {
        font_size: 17.3,
        ..style()
    };
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_size(&mut fonts, &style, options).unwrap();
    font.ensure_characters(&mut fonts, "TA").unwrap();
    let glyph = |text| font.face().find(text).unwrap();
    for (text, expected) in [("T", 55.5678), ("A", 63.8631)] {
        let advance = font.face().glyphs()[glyph(text) as usize].x_advance;
        assert!((advance - expected).abs() < 1e-3, "{text}: {advance}");
    }
    let kerning = font.face().kerning(glyph("T"), glyph("A"));
    assert!((kerning + 6.9959).abs() < 1e-3, "{kerning}");
}

/// For fonts whose letters change with the font size, PixiJS takes the extent from letters of 100 px, and everything else
/// from those that it draws. The numbers are from PixiJS 8.24.0 in Chrome 159.
#[test]
fn letters_are_those_of_the_size_that_is_drawn() {
    let mut fonts = library();
    // Whether the font is for all sizes, which PixiJS draws at 100 px; height of the font; advances and widths of the
    // cells of "T", "A" and "o"; kerning of "TA", "To", "Ao" and "AA".
    for (family, font_size, is_for_all, height, advances, widths, kerning) in [
        (
            "Sized",
            20.0,
            false,
            123.2422,
            [63.3789, 67.7735, 58.2683],
            [105.0, 110.0, 95.0],
            [-8.9192, -9.44, -2.8972, 1.3021],
        ),
        (
            "Sized",
            200.0,
            false,
            123.2422,
            [61.0352, 65.332, 54.8828],
            [65.5, 69.5, 59.0],
            [-9.7656, -12.6953, -1.9531, 0.9766],
        ),
        (
            "Sized",
            20.0,
            true,
            123.2422,
            [61.0352, 65.332, 54.8828],
            [70.0, 74.0, 63.0],
            [-9.7656, -12.6953, -1.9531, 0.9766],
        ),
        (
            "Optical",
            20.0,
            false,
            121.6743,
            [56.0331, 60.7314, 55.2054],
            [90.0, 95.0, 90.0],
            [-5.9187, -6.9703, -0.5728, 0.0],
        ),
        (
            "Optical",
            200.0,
            false,
            121.6743,
            [47.0703, 49.3164, 45.3125],
            [51.5, 55.0, 50.0],
            [-3.4668, -4.6875, -0.4883, 0.0],
        ),
        (
            "Optical",
            20.0,
            true,
            121.6743,
            [47.4803, 49.8386, 45.7651],
            [56.0, 59.0, 54.0],
            [-3.579, -4.7919, -0.4922, 0.0],
        ),
    ] {
        let what = format!("{family} {font_size} {is_for_all}");
        let style = TextStyle {
            font_family: vec![format!("Rpixi Test {family}")],
            font_size,
            ..style()
        };
        let make = if is_for_all {
            DynamicBitmapFont::for_all_sizes
        } else {
            DynamicBitmapFont::for_size
        };
        let mut font = make(&mut fonts, &style, DynamicFontOptions::default()).unwrap();
        let cells = font.ensure_characters(&mut fonts, "TAo").unwrap();
        assert_inside(&mut fonts, &cells);

        let face = font.face();
        let found = face.metrics().font_height;
        assert!((found - height).abs() < 1e-3, "{what}: {found}");
        let [t, a, o] = ["T", "A", "o"].map(|text| face.find(text).unwrap());
        for (index, glyph) in [t, a, o].into_iter().enumerate() {
            let glyph = &face.glyphs()[glyph as usize];
            let found = [glyph.x_advance, glyph.image.unwrap().1.width];
            for (found, expected) in found.into_iter().zip([advances[index], widths[index]]) {
                assert!((found - expected).abs() < 1e-3, "{what}: {found}");
            }
        }
        for ((first, second), expected) in [(t, a), (t, o), (a, o), (a, a)].into_iter().zip(kerning)
        {
            let found = face.kerning(first, second);
            assert!((found - expected).abs() < 1e-3, "{what}: {found}");
        }
    }
}

#[test]
fn strokes_and_shadows_get_room() {
    let mut fonts = library();
    let options = DynamicFontOptions::default;
    let mut offset_of = |style: &TextStyle| {
        let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, style, options()).unwrap();
        let cells = font.ensure_characters(&mut fonts, "AgM").unwrap();
        assert_inside(&mut fonts, &cells);
        assert_apart(&cells);
        let parts: Vec<_> = cells[0]
            .draws()
            .map(|draw| (draw.is_shadow, draw.part))
            .collect();
        (
            font.face().glyphs()[0].x_offset,
            parts,
            font.face().metrics().is_tintable,
        )
    };
    let (stroke, fill) = (GlyphPart::Stroke, GlyphPart::Fill);
    // Both are five times as large at 100 pixels.
    assert_eq!(
        offset_of(&stroked(2.0)),
        (-14.0, vec![(false, stroke), (false, fill)], false)
    );
    assert_eq!(
        offset_of(&shadowed(3.0)),
        (-19.0, vec![(true, fill), (false, fill)], false)
    );
    let both = TextStyle {
        stroke: stroked(2.0).stroke,
        ..shadowed(3.0)
    };
    let parts = vec![(true, stroke), (false, stroke), (false, fill)];
    assert_eq!(offset_of(&both), (-29.0, parts, false));
}

#[test]
fn shadows_are_as_translucent_as_what_casts_them() {
    let mut fonts = library();
    let mut alpha_of = |fill: f32, stroke: Option<f32>, is_tintable| {
        let mut style = shadowed(3.0);
        style.drop_shadow.as_mut().unwrap().alpha = 0.5;
        style.fill.alpha = fill;
        style.stroke = stroke.map(|alpha| {
            let mut stroke = stroked(2.0).stroke.unwrap();
            stroke.fill.alpha = alpha;
            stroke
        });
        let options = DynamicFontOptions {
            is_tintable: Some(is_tintable),
            ..DynamicFontOptions::default()
        };
        let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style, options).unwrap();
        let cells = font.ensure_characters(&mut fonts, "a").unwrap();
        let draw = cells[0].draws().next().unwrap();
        assert!(draw.is_shadow);
        draw.style.drop_shadow.as_ref().unwrap().alpha
    };
    assert_eq!(alpha_of(1.0, None, false), 0.5);
    assert_eq!(alpha_of(0.5, None, false), 0.25);
    assert_eq!(alpha_of(0.5, Some(1.0), false), 0.5);
    assert_eq!(alpha_of(1.0, Some(0.25), false), 0.125);
    // White letters get the alpha of the text together with their shadow.
    assert_eq!(alpha_of(0.5, None, true), 0.5);
}

#[test]
fn italics_get_more_room() {
    let mut fonts = library();
    let italic = TextStyle {
        font_style: FontStyle::Italic,
        ..style()
    };
    let mut width = |style: &TextStyle| {
        let options = DynamicFontOptions::default();
        let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, style, options).unwrap();
        let cells = font.ensure_characters(&mut fonts, "W").unwrap();
        assert_inside(&mut fonts, &cells);
        cells[0].width - 8
    };
    assert!(width(&italic) >= 2 * width(&style()) - 2);
}

#[test]
fn full_pages_are_followed_by_others() {
    let mut fonts = library();
    let listed =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts/characters-tc.txt");
    let listed = std::fs::read_to_string(listed).unwrap();
    let text: String = listed
        .chars()
        .filter(|c| *c >= '\u{4E00}')
        .take(100)
        .collect();
    let options = DynamicFontOptions {
        skip_kerning: true,
        ..DynamicFontOptions::default()
    };
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), options).unwrap();
    let cells = font.ensure_characters(&mut fonts, &text).unwrap();
    // Each holds four rows of four glyphs.
    assert_eq!(font.page_count(), 7);
    let size = font.page_pixels();
    assert!(
        cells
            .iter()
            .all(|cell| cell.x + cell.width <= size && cell.y + cell.height <= size)
    );
    assert_apart(&cells);
    assert_eq!(cells.last().unwrap().page + 1, font.page_count());
}

#[test]
fn a_blank_does_not_hide_the_first_letter_of_a_page() {
    let mut fonts = library();
    // The shadow leaves room for one letter in a row, and not even for a blank next to it.
    let mut font = DynamicBitmapFont::for_all_sizes(
        &mut fonts,
        &shadowed(15.0),
        DynamicFontOptions::default(),
    )
    .unwrap();
    let cells = font.ensure_characters(&mut fonts, "ab c").unwrap();
    assert_eq!(cells.len(), 3);
    assert_apart(&cells);
}

#[test]
fn text_is_as_wide_as_with_the_vector_font() {
    let mut fonts = library();
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), options).unwrap();
    for text in ["Hello", "AVAT", "To", "繁體中文"] {
        font.ensure_characters(&mut fonts, text).unwrap();
        let mut layout = BitmapTextLayout::default();
        layout.update(font.face(), text, &style());
        let width = layout.width * layout.scale;
        let expected = measure_advance(&mut fonts, text, &style()).unwrap();
        assert!(
            (width - expected).abs() < 0.01,
            "{text}: {width} {expected}"
        );
    }
    let plain = DynamicFontOptions {
        skip_kerning: true,
        ..DynamicFontOptions::default()
    };
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), plain).unwrap();
    font.ensure_characters(&mut fonts, "AV").unwrap();
    assert_eq!(font.face().kerning(0, 1), 0.0);
}

/// A pair of letters is also moved when it is the other way round, if that order has no kerning of its own. This is a
/// mistake of PixiJS that changes what texts look like.
#[test]
fn kerning_counts_in_both_directions() {
    let mut fonts = library();
    let advance = |fonts: &mut FontLibrary, text: &str| {
        let hundred = TextStyle {
            font_size: 100.0,
            ..style()
        };
        measure_advance(fonts, text, &hundred).unwrap()
    };
    let kerning = |fonts: &mut FontLibrary, pair: &str| {
        let parts: f32 = pair.chars().map(|c| advance(fonts, &c.to_string())).sum();
        advance(fonts, pair) - parts
    };
    assert!(kerning(&mut fonts, "yo").abs() < 0.001);
    let expected = kerning(&mut fonts, "oy");
    assert!(expected < -1.0);
    for text in ["oy", "yo"] {
        let options = DynamicFontOptions::default();
        let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), options).unwrap();
        font.ensure_characters(&mut fonts, text).unwrap();
        let (y, o) = (
            font.face().find("y").unwrap(),
            font.face().find("o").unwrap(),
        );
        for kerning in [font.face().kerning(y, o), font.face().kerning(o, y)] {
            assert!((kerning - expected).abs() < 0.001);
        }
    }
}

/// Ligatures of this font are not as wide as their letters, and letter spacing prevents them. Texts that differ in it share
/// a font, so it must not matter which one comes first.
#[test]
fn kerning_does_not_depend_on_letter_spacing() {
    let mut fonts = library();
    let style = TextStyle {
        font_family: vec!["Rpixi Test Optical".to_owned()],
        font_weight: 550,
        ..style()
    };
    let spaced = TextStyle {
        letter_spacing: 3.0,
        ..style.clone()
    };
    assert!(DynamicFontKey::new(&style).matches(&spaced));
    let [joined, apart] = [&style, &spaced].map(|style| {
        let layout = layout_text(&mut fonts, "fi", style).unwrap();
        layout.glyphs.iter().map(|glyph| glyph.advance).sum::<f32>()
    });
    assert!((joined - apart).abs() > 0.1, "{joined} {apart}");

    let [kerning, other] = [&style, &spaced].map(|style| {
        let options = DynamicFontOptions::default();
        let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, style, options).unwrap();
        font.ensure_characters(&mut fonts, "office").unwrap();
        let count = font.face().glyphs().len() as u32;
        let pairs = (0..count).flat_map(|first| (0..count).map(move |second| (first, second)));
        let kerning = pairs.map(|(first, second)| font.face().kerning(first, second));
        kerning.collect::<Vec<_>>()
    });
    assert!(kerning.iter().any(|amount| *amount != 0.0));
    assert_eq!(kerning, other);
}

/// The stroke is what casts the shadow, and emoji have none of their own.
#[test]
fn emoji_with_a_stroke_cast_a_shadow() {
    let mut fonts = library();
    let style = TextStyle {
        font_family: vec!["Rpixi Test Emoji".to_owned()],
        drop_shadow: shadowed(3.0).drop_shadow,
        ..stroked(2.0)
    };
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_size(&mut fonts, &style, options).unwrap();
    let cells = font.ensure_characters(&mut fonts, "😀").unwrap();
    let draws: Vec<_> = cells[0]
        .draws()
        .map(|draw| (draw.is_shadow, draw.part, draw.key))
        .collect();
    let images = draws
        .iter()
        .map(|(is_shadow, part, key)| (*is_shadow, *part, rasterize(&mut fonts, key).is_some()));
    assert_eq!(
        images.collect::<Vec<_>>(),
        [
            (true, GlyphPart::Stroke, true),
            (false, GlyphPart::Stroke, true),
            (false, GlyphPart::Fill, true)
        ]
    );
}

#[test]
fn only_white_text_is_tinted_when_installed() {
    let mut fonts = library();
    let mut is_tintable = |style: &TextStyle| {
        let options = DynamicFontOptions::default();
        let font = DynamicBitmapFont::for_size(&mut fonts, style, options).unwrap();
        font.face().metrics().is_tintable
    };
    let white = |mut style: TextStyle| {
        style.fill.color = [1.0; 3];
        style
    };
    assert!(is_tintable(&white(style())));
    assert!(!is_tintable(&style()));
    assert!(!is_tintable(&white(stroked(1.0))));
    assert!(is_tintable(&white(shadowed(1.0))));
    let mut colored = white(shadowed(1.0));
    colored.drop_shadow.as_mut().unwrap().color = [1.0, 0.0, 0.0];
    assert!(!is_tintable(&colored));
}

fn gradient(space: rpixi_core::interface::TextureSpace) -> std::rc::Rc<Gradient> {
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(0.0, 1.0),
    };
    let stop = |offset, alpha| ColorStop {
        offset,
        color: [0.5, 0.5, 0.5, alpha],
    };
    let options = GradientOptions {
        space,
        ..GradientOptions::default()
    };
    Gradient::new(kind, vec![stop(1.0, 1.0), stop(0.0, 0.5)], options).into()
}

#[test]
fn texts_share_fonts_when_the_letters_look_the_same() {
    let filled = |paint: Paint, mut style: TextStyle| {
        style.fill.paint = paint;
        style
    };
    let key = DynamicFontKey::new(&style());
    let other = |change: &dyn Fn(&mut TextStyle)| {
        let mut style = style();
        change(&mut style);
        style
    };
    assert!(key.matches(&other(&|style| {
        style.font_size = 90.0;
        style.fill.color = [1.0, 0.0, 0.0];
        style.letter_spacing = 3.0;
        style.line_height = 50.0;
    })));
    assert!(!key.matches(&other(&|style| style.font_weight = 700)));
    assert!(!key.matches(&other(&|style| style.font_style = FontStyle::Italic)));
    assert!(!key.matches(&other(&|style| style.font_family.push("B".to_owned()))));
    assert!(!key.matches(&stroked(1.0)) && !key.matches(&shadowed(1.0)));

    let key = DynamicFontKey::new(&stroked(1.0));
    assert!(key.matches(&stroked(1.0)) && !key.matches(&stroked(2.0)));
    assert!(!key.matches(&TextStyle {
        font_size: 21.0,
        ..stroked(1.0)
    }));

    let paint = Paint::Gradient(gradient(rpixi_core::interface::TextureSpace::Local));
    let key = DynamicFontKey::new(&filled(paint.clone(), style()));
    assert!(key.matches(&filled(paint.clone(), style())) && !key.matches(&style()));
    let other = Paint::Gradient(gradient(rpixi_core::interface::TextureSpace::Local));
    assert!(!key.matches(&filled(other, style())));

    let mut fonts = library();
    let font = DynamicFontKey::new(&TextStyle {
        line_height: 70.0,
        ..style()
    })
    .create(&mut fonts)
    .unwrap();
    // The line height belongs to the text, not to the font.
    let metrics = font.face().metrics();
    assert!(metrics.is_tintable);
    assert_eq!(metrics.line_height, metrics.font_height);
}

#[test]
fn gradients_of_pages_keep_their_coordinates() {
    let gradient = gradient(rpixi_core::interface::TextureSpace::Local);
    let resolved = page_gradient(&gradient);
    assert_eq!(resolved.kind, *gradient.kind());
    let stops: Vec<_> = resolved
        .stops
        .iter()
        .map(|stop| (stop.offset, stop.color[3]))
        .collect();
    assert_eq!(stops, [(0.0, 1.0), (1.0, 1.0)]);
}

#[test]
fn odd_options_are_harmless() {
    let mut fonts = library();
    for value in [0.0, -1.0, f32::NAN, f32::INFINITY, 1e30, 1e-30] {
        let style = TextStyle {
            font_size: value,
            line_height: value,
            ..stroked(value)
        };
        let options = DynamicFontOptions {
            resolution: value,
            padding: value,
            page_size: if value > 0.0 { u32::MAX } else { 0 },
            ..DynamicFontOptions::default()
        };
        for font in [
            DynamicBitmapFont::for_all_sizes(&mut fonts, &style, options.clone()),
            DynamicBitmapFont::for_size(&mut fonts, &style, options.clone()),
        ] {
            let mut font = font.unwrap();
            let cells = font.ensure_characters(&mut fonts, "A b\u{301}").unwrap();
            for cell in &cells {
                cell.draws().count();
            }
        }
    }
}

/// "\r\n" is measured as two lines.
#[test]
fn a_tall_character_only_makes_its_own_row_taller() {
    let mut fonts = library();
    let options = DynamicFontOptions::default();
    let mut font = DynamicBitmapFont::for_all_sizes(&mut fonts, &style(), options).unwrap();
    let cells = font
        .ensure_characters(&mut fonts, "\r\nABCDEFGHIJKLMNOPQRSTUVWXYZ")
        .unwrap();
    let mut rows: Vec<u32> = cells
        .iter()
        .filter(|cell| cell.page == 0)
        .map(|cell| cell.y)
        .collect();
    rows.dedup();
    let [first, second, third, ..] = rows[..] else {
        panic!("{rows:?}");
    };
    assert_eq!(first, 0);
    assert_eq!(second, cells[0].height);
    assert_eq!(third - second, cells[1].height);
    assert!(cells[0].height > cells[1].height);
}

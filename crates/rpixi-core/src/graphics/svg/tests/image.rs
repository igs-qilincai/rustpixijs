//! Documents as a browser draws them. `compare/browser.rs` compares the pixels.

use super::*;
use crate::graphics::GraphicsContext;
use crate::math::Point;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn image(attributes: &str, content: &str) -> SvgDocument {
    let text = format!("<svg {attributes}>{content}</svg>");
    SvgDocument::parse(&text).unwrap()
}

/// Draws into 100 × 100 pixels.
fn draw(content: &str) -> GraphicsContext {
    image("width='100' height='100'", content).draw_image(100.0, 100.0)
}

fn bounds(context: &GraphicsContext) -> [i32; 4] {
    let bounds = context.bounds();
    [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y].map(|value| value.round() as i32)
}

fn contains(context: &GraphicsContext, x: f32, y: f32) -> bool {
    context.contains_point(Point::new(x, y))
}

#[test]
fn sizes_are_those_of_html_images() {
    let size = |attributes| {
        let Point { x, y } = image(attributes, "").size();
        [x, y]
    };
    assert_eq!(size("width='80' height='60px'"), [80.0, 60.0]);
    assert_eq!(size("width='1in' height='2.54cm'"), [96.0, 96.0]);
    assert_eq!(size(""), [300.0, 150.0]);
    assert_eq!(size("viewBox='0 0 100 80'"), [188.0, 150.0]);
    assert_eq!(size("viewBox='0 0 400 80'"), [300.0, 60.0]);
    assert_eq!(size("width='120' viewBox='0,0,100,80'"), [120.0, 96.0]);
    assert_eq!(size("height='120' viewBox='0 0 100 80'"), [150.0, 120.0]);
    assert_eq!(
        size("width='100%' height='100%' viewBox='0 0 100 80'"),
        [188.0, 150.0]
    );
    assert_eq!(
        size("width='-5' height='x' viewBox='0 0 0 5'"),
        [300.0, 150.0]
    );
}

#[test]
fn transforms_and_the_view_box_have_an_effect() {
    let document = image(
        "width='40' height='20' viewBox='0 0 10 10'",
        "<g transform='translate(1 2)'><rect transform='scale(2,3)' width='1' height='1'/></g>",
    );
    // 5 pixels free on each side of the view box, twice as large
    assert_eq!(bounds(&document.draw_image(80.0, 40.0)), [24, 8, 32, 20]);
    // Upstream's way to draw ignores all of that.
    let plain = GraphicsContext::new();
    document.draw(&plain).unwrap();
    assert_eq!(bounds(&plain), [0, 0, 1, 1]);
}

#[test]
fn documents_are_aligned() {
    let bounds = |ratio: &str| {
        let attributes =
            format!("width='100' height='50' viewBox='0 0 10 10' preserveAspectRatio='{ratio}'");
        let document = image(&attributes, "<rect width='10' height='10'/>");
        bounds(&document.draw_image(100.0, 50.0))
    };
    assert_eq!(bounds("xMidYMid"), [25, 0, 75, 50]);
    assert_eq!(bounds("xMinYMin meet"), [0, 0, 50, 50]);
    assert_eq!(bounds("xMaxYMax"), [50, 0, 100, 50]);
    assert_eq!(bounds("xMidYMid slice"), [0, -25, 100, 75]);
    assert_eq!(bounds("xMidYMax slice"), [0, -50, 100, 50]);
    assert_eq!(bounds("none"), [0, 0, 100, 50]);
}

#[test]
fn all_transforms_are_known() {
    let bounds = |transform: &str| {
        bounds(&draw(&format!(
            "<rect transform='{transform}' x='10' width='20' height='10'/>"
        )))
    };
    assert_eq!(bounds("matrix(1 0 0 2 5 5)"), [15, 5, 35, 25]);
    assert_eq!(bounds("translate(3)"), [13, 0, 33, 10]);
    assert_eq!(bounds("rotate(90)"), [-10, 10, 0, 30]);
    assert_eq!(bounds("rotate(180 20 5)"), [10, 0, 30, 10]);
    assert_eq!(bounds("skewX(45)"), [10, 0, 40, 10]);
    assert_eq!(bounds("skewY(45)"), [10, 10, 30, 40]);
    assert_eq!(bounds("translate(10,0) , scale(2)"), [30, 0, 70, 20]);
    // Mistakes make all of it invalid.
    assert_eq!(bounds("translate(3) turn(4)"), [10, 0, 30, 10]);
}

#[test]
fn fill_rules_are_applied_to_crossing_lines() {
    let star = |rule: &str| {
        draw(&format!(
            "<path fill-rule='{rule}' d='M50 5L79 95L3 39H97L21 95Z'/>"
        ))
    };
    assert!(contains(&star("nonzero"), 50.0, 50.0));
    assert!(!contains(&star("evenodd"), 50.0, 50.0));
    for rule in ["nonzero", "evenodd"] {
        assert!(contains(&star(rule), 50.0, 20.0));
        assert!(!contains(&star(rule), 20.0, 20.0));
    }
}

#[test]
fn holes_depend_on_the_fill_rule() {
    let square = |rule: &str, inner: &str| {
        let context = draw(&format!(
            "<path fill-rule='{rule}' d='M0 0H100V100H0Z{inner}'/>"
        ));
        assert!(contains(&context, 10.0, 50.0));
        contains(&context, 50.0, 50.0)
    };
    assert!(square("nonzero", "M20 20H80V80H20Z"));
    assert!(!square("nonzero", "M20 20V80H80V20Z"));
    assert!(!square("evenodd", "M20 20H80V80H20Z"));
}

#[test]
fn strokes_are_stretched_with_their_element() {
    let context =
        draw("<line x1='10' y1='10' x2='10' y2='20' stroke='red' transform='scale(5,1)'/>");
    // Butt caps
    assert_eq!(bounds(&context), [48, 10, 53, 20]);
}

#[test]
fn dashes_leave_gaps() {
    let context = draw(
        "<path d='M0 50H100' stroke='red' stroke-width='2' stroke-dasharray='20 10' stroke-dashoffset='-5'/>",
    );
    let visible: Vec<_> = [2.0, 15.0, 30.0, 45.0, 60.0]
        .map(|x| contains(&context, x, 50.0))
        .into();
    assert_eq!(visible, [false, true, false, true, false]);
}

#[test]
fn copies_have_their_own_place() {
    let context = draw(
        "<defs><rect id='a' width='10' height='10'/></defs>
         <symbol id='b' viewBox='0 0 1 1'><rect width='1' height='1'/></symbol>
         <use href='#a' x='20'/><use xlink:href='#b' x='50' y='50' width='30' height='30'/>",
    );
    assert_eq!(bounds(&context), [20, 0, 80, 80]);
    assert!(!contains(&context, 5.0, 5.0));
}

#[test]
fn copies_of_themselves_end() {
    let circle = "<g id='a'><rect width='10' height='10'/><use href='#b' x='10'/></g>
                  <g id='b'><use href='#a' y='20'/></g>";
    // `b` is not drawn as a part of `a`.
    assert_eq!(bounds(&draw(circle)), [0, 0, 10, 30]);
    // Would be 2^30 rectangles
    let mut many = "<rect id='a0' width='10' height='10'/>".to_owned();
    for index in 0..30 {
        many += &format!(
            "<g id='a{}'><use href='#a{index}'/><use href='#a{index}'/></g>",
            index + 1
        );
    }
    assert_eq!(bounds(&draw(&many)), [0, 0, 10, 10]);
}

#[test]
fn invisible_elements_are_left_out() {
    let hidden = [
        "<rect width='9' height='9' display='none'/>",
        "<rect width='9' height='9' visibility='hidden'/>",
        "<rect width='9' height='9' opacity='0'/>",
        "<rect width='9' height='9' style='fill: none'/>",
        "<rect width='9' height='-9'/>",
        "<rect width='9' height='9' transform='scale(0)'/>",
        "<rect width='9' height='9' fill='url(#nothing)'/>",
        "<clipPath><rect width='9' height='9'/></clipPath>",
        "<symbol><rect width='9' height='9'/></symbol>",
        "<circle r='0' stroke='red'/>",
        "<path d='L10 10H5V5'/>",
        "<image width='9' height='9'/>",
    ];
    for content in hidden {
        assert!(draw(content).is_empty(), "{content}");
    }
}

#[test]
fn unsupported_elements_are_named_once() {
    let names = |content: &str| {
        let document = image("", content);
        let names = super::super::image::unsupported(&document);
        names.into_iter().collect::<Vec<_>>().join(" ")
    };
    let shapes = "<defs><linearGradient id='a'><stop/></linearGradient></defs><title>a</title>
                  <metadata><rdf:RDF><b/></rdf:RDF></metadata><sodipodi:namedview/>
                  <g><path d='M0 0H5V5'/><use href='#a'/></g>";
    assert_eq!(names(shapes), "");
    let others = "<style>rect { fill: red }</style><text>a<tspan>b</tspan></text><text/>
                  <defs><filter><feOffset/></filter><g><clipPath><rect/></clipPath></g></defs>
                  <mask/><pattern/><marker/><foreignObject><p/></foreignObject>";
    assert_eq!(
        names(others),
        "clipPath filter foreignObject marker mask pattern style text"
    );
}

#[test]
fn deep_and_long_documents_are_drawn() {
    let depth = 100_000;
    let deep = format!(
        "{}<rect width='10' height='10'/>{}",
        "<g>".repeat(depth - 10),
        "</g>".repeat(depth - 10)
    );
    assert_eq!(bounds(&draw(&deep)), [0, 0, 10, 10]);
    // Every line is beside every other.
    let zigzag = "L0 100L100 0".repeat(5_000);
    assert_eq!(
        bounds(&draw(&format!("<path d='M0 0{zigzag}'/>"))),
        [0, 0, 100, 100]
    );
}

#[test]
fn copies_of_large_paths_end() {
    let zigzag = "L0 100L100 0".repeat(5_000);
    let copies = "<use href='#a'/>".repeat(50_000);
    let context = draw(&format!(
        "<path id='a' fill='none' d='M0 0{zigzag}'/>{copies}"
    ));
    assert!(context.is_empty());
}

#[test]
fn any_text_can_be_drawn() {
    let mut state = 7_u32;
    let mut below = |end: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) as usize % end
    };
    let pieces = [
        "<g ",
        "<path ",
        "<rect ",
        "<use ",
        "<linearGradient ",
        "<radialGradient ",
        "<stop ",
        "<svg ",
        "<symbol ",
        "/>",
        ">",
        "</g>",
        "d='M0 0",
        "L1e38 -1e38",
        "A1 1 0 1 1 5 5",
        "a0 0 0 0 0 1e9 1",
        "C1 2 3 4 5 6",
        "'",
        "id='a' ",
        "href='#a' ",
        "fill='url(#a)' ",
        "stroke='url(#a) red' ",
        "stroke-width='1e30' ",
        "stroke-width='50%' ",
        "stroke-dasharray='1e-9 0' ",
        "stroke-dasharray='0 3 0' ",
        "transform='scale(1e-20)' ",
        "transform='rotate(1e300)' ",
        "transform='skewX(90)' ",
        "viewBox='0 0 1e-30 1e30' ",
        "viewBox='1 2 3 4' ",
        "r='1e39' ",
        "r='50%' ",
        "fr='2' ",
        "fx='1e20' ",
        "spreadMethod='repeat' ",
        "offset='nan' ",
        "offset='1' ",
        "x='-inf' ",
        "width='1e300' ",
        "height='5' ",
        "width='5' ",
        "stop-opacity='0.5' ",
        "opacity='.5' ",
        "gradientUnits='userSpaceOnUse' ",
        "gradientTransform='matrix(0 0 0 0 0 0)' ",
        "z",
    ];
    for _ in 0..if cfg!(debug_assertions) { 500 } else { 100_000 } {
        let mut text = "<svg ".to_owned();
        for _ in 0..below(40) {
            text += pieces[below(pieces.len())];
        }
        let Ok(document) = SvgDocument::parse(&text) else {
            continue;
        };
        for size in [100.0, 0.0, f32::NAN] {
            let context = document.draw_image(size, 100.0);
            context.bounds();
            contains(&context, 1.0, 2.0);
            let mut library = crate::interface::TextureLibrary::default();
            context.geometry(false, &mut library, &mut Default::default());
        }
    }
}

// The first tests are ported from PixiJS v8.24.0 src/scene/graphics/shared/__tests__/SVGParser.test.ts,
// fillOperations.test.ts, parseSVGDefinitions.test.ts and pathOperations.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::draw::{are_nested, gradients};
use super::path_data::{estimated_area, subpaths};
use super::*;
use crate::bounds::Bounds;
use crate::graphics::{GraphicsInstruction, GraphicsPath, PathInstruction};
use crate::interface::{FillStyle, Gradient, GradientKind, Paint, StrokeStyle, TextureSpace};
use crate::math::Point;
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn drawn(svg: &str) -> GraphicsContext {
    let context = GraphicsContext::new();
    context.svg(svg).unwrap();
    context
}

fn path_with_rule(data: &str, rule: &str) -> GraphicsContext {
    drawn(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">
            <path d="{data}" {rule} fill="black" />
        </svg>"#
    ))
}

fn is_hit(context: &GraphicsContext, x: f32, y: f32) -> bool {
    context.contains_point(Point::new(x, y))
}

fn assert_starts_with_fill(context: &GraphicsContext) {
    let first = &context.instructions()[0];
    assert!(matches!(first, GraphicsInstruction::Fill { .. }));
}

const OUTER_FIRST: &str = "M 10 10 H 190 V 190 H 10 Z M 50 50 H 150 V 150 H 50 Z";
const INNER_FIRST: &str = "M 50 50 H 150 V 150 H 50 Z M 10 10 H 190 V 190 H 10 Z";
const EVENODD: &str = r#"fill-rule="evenodd""#;
const STAR: &str =
    "M 100 20 L 120 80 L 180 80 L 135 120 L 155 180 L 100 145 L 45 180 L 65 120 L 20 80 L 80 80 Z";

#[test]
fn evenodd_cuts_out_the_inner_part() {
    let context = path_with_rule(INNER_FIRST, EVENODD);
    assert_starts_with_fill(&context);
    assert!(is_hit(&context, 20.0, 20.0));
    assert!(!is_hit(&context, 100.0, 100.0));
}

#[test]
fn nonzero_has_no_holes() {
    let context = path_with_rule(OUTER_FIRST, r#"fill-rule="nonzero""#);
    assert_eq!(context.instructions().len(), 1);
    assert_starts_with_fill(&context);
    assert!(is_hit(&context, 100.0, 100.0));
}

#[test]
fn evenodd_with_several_holes() {
    let context = path_with_rule(
        "M 10 10 H 190 V 190 H 10 Z M 30 30 H 80 V 80 H 30 Z M 110 30 H 160 V 80 H 110 Z M 70 110 H 120 V 160 H 70 Z",
        EVENODD,
    );
    assert_starts_with_fill(&context);
    assert!(is_hit(&context, 20.0, 20.0));
    for hole in [[50.0, 50.0], [130.0, 50.0], [90.0, 130.0]] {
        assert!(!is_hit(&context, hole[0], hole[1]), "{hole:?}");
    }
}

#[test]
fn evenodd_with_a_hole_in_a_hole() {
    let context = path_with_rule(
        "M 10 10 H 190 V 190 H 10 Z M 40 40 H 160 V 160 H 40 Z M 70 70 H 130 V 130 H 70 Z",
        EVENODD,
    );
    assert_starts_with_fill(&context);
    assert!(is_hit(&context, 20.0, 20.0));
    assert!(!is_hit(&context, 50.0, 50.0));
    assert!(is_hit(&context, 100.0, 100.0));
}

#[test]
fn a_single_part_is_the_same_for_all_rules() {
    for rule in [EVENODD, r#"fill-rule="nonzero""#] {
        let context = path_with_rule(STAR, rule);
        assert_eq!(context.instructions().len(), 1);
        assert_starts_with_fill(&context);
        assert!(is_hit(&context, 100.0, 100.0));
    }
}

#[test]
fn documents_without_a_rule() {
    let context = drawn(
        r##"<svg width="512" height="512" enable-background="new 0 0 512 512"
            viewBox="0 0 512 512" xmlns="http://www.w3.org/2000/svg">
            <path d="m0 0h512v512h-512z" fill="#272b34"/>
            <g fill="#ea1e63">
                <path d="m177.1 222.4c8.2 0 13.5-5.6 13.5-12.5-.2-7.3-5.3-12.7-13.4-12.7s-13.4
                    5.4-13.2 12.7c-.1 6.9 5.2 12.5 13.1 12.5z"/>
                <path d="m264.1 232.3h-22.6l-7.1 13c-2.1 4-4.1 8.1-6.3 12.4h-.3zm52.3-34.4 21.9-31.7v66.2z"/>
            </g>
        </svg>"##,
    );
    let instructions = context.instructions();
    assert_eq!(instructions.len(), 3);
    let is_fill = |instruction: &&GraphicsInstruction| {
        matches!(instruction, GraphicsInstruction::Fill { .. })
    };
    assert_eq!(instructions.iter().filter(is_fill).count(), 3);
    assert_eq!(context.bounds(), Bounds::new(0.0, 0.0, 512.0, 512.0));
}

#[test]
fn paths_without_a_rule() {
    let context = path_with_rule("M 10 10 H 190 V 190 H 10 Z", "");
    assert_eq!(context.instructions().len(), 1);
    assert!(is_hit(&context, 100.0, 100.0));
}

#[test]
fn the_order_of_parts_does_not_matter() {
    for data in [INNER_FIRST, OUTER_FIRST] {
        let context = path_with_rule(data, EVENODD);
        assert_starts_with_fill(&context);
        assert!(is_hit(&context, 20.0, 20.0));
        assert!(!is_hit(&context, 100.0, 100.0));
    }
}

#[test]
fn several_rules_in_a_document() {
    let context = drawn(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200">
            <path d="M 10 10 H 90 V 90 H 10 Z M 30 30 H 70 V 70 H 30 Z" fill-rule="evenodd" fill="red" />
            <path d="M 110 10 H 190 V 90 H 110 Z M 130 30 H 170 V 70 H 130 Z" fill-rule="nonzero" fill="blue" />
        </svg>"#,
    );
    assert_starts_with_fill(&context);
    assert!(!is_hit(&context, 50.0, 50.0));
    assert!(is_hit(&context, 150.0, 50.0));
}

#[test]
fn unknown_rules_have_no_holes() {
    let context = path_with_rule(OUTER_FIRST, r#"fill-rule="invalid-value""#);
    assert_eq!(context.instructions().len(), 1);
    assert!(is_hit(&context, 100.0, 100.0));
}

fn first_polygon(context: &GraphicsContext) -> Vec<f32> {
    let (GraphicsInstruction::Fill { path, .. } | GraphicsInstruction::Stroke { path, .. }) =
        &context.instructions()[0]
    else {
        panic!("not a path");
    };
    match &path.instructions()[0] {
        PathInstruction::Poly { polygon, .. } => polygon.points.clone(),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn polygons_can_have_decimal_points() {
    let context = drawn(r#"<svg><polygon points="20,20 180.5,180.5 20,180" /></svg>"#);
    assert_eq!(
        first_polygon(&context),
        [20.0, 20.0, 180.5, 180.5, 20.0, 180.0]
    );
}

#[test]
fn polylines_can_have_decimal_points() {
    let points = "479.84 279.78 480.19 279.81 480 280.09 479.84 279.78";
    let context = drawn(&format!(
        r#"<svg><polyline points="{points}" stroke="black" /></svg>"#
    ));
    assert!(matches!(
        context.instructions()[..],
        [GraphicsInstruction::Stroke { .. }]
    ));
    let expected = [
        479.84, 279.78, 480.19, 279.81, 480.0, 280.09, 479.84, 279.78,
    ];
    assert_eq!(first_polygon(&context), expected);
}

#[test]
fn a_large_part_with_a_small_one_is_nested() {
    assert!(are_nested(&[10_000.0, 2500.0]));
}

#[test]
fn few_parts_are_nested() {
    assert!(are_nested(&[10_000.0]));
}

#[test]
fn small_parts_of_similar_size_are_not_nested() {
    assert!(!are_nested(&[10_000.0, 600.0, 550.0, 500.0]));
}

#[test]
fn parts_that_become_smaller_are_nested() {
    assert!(are_nested(&[10_000.0, 2000.0, 200.0]));
}

#[test]
fn the_limits_of_nesting() {
    assert!(are_nested(&[3000.0, 1000.0, 500.0]));
}

fn fill_style(context: &GraphicsContext, index: usize) -> Option<FillStyle> {
    match context.instructions().get(index) {
        Some(GraphicsInstruction::Fill { style, .. }) => Some(style.clone()),
        _ => None,
    }
}

#[test]
fn fills_can_be_read_back() {
    let context = GraphicsContext::new();
    context.fill(0xff0000);
    assert_eq!(fill_style(&context, 0).unwrap().color, [1.0, 0.0, 0.0]);
}

#[test]
fn a_stroke_is_not_a_fill() {
    let context = GraphicsContext::new();
    context.stroke(StrokeStyle::new(2.0, 0x0000ff));
    assert!(fill_style(&context, 0).is_none());
}

#[test]
fn an_empty_context_has_no_fill() {
    assert!(fill_style(&GraphicsContext::new(), 0).is_none());
}

#[test]
fn there_is_no_fill_after_the_last() {
    let context = GraphicsContext::new();
    context.fill(0xff0000);
    assert!(fill_style(&context, 5).is_none());
}

#[test]
fn fills_can_be_found_between_other_instructions() {
    let context = GraphicsContext::new();
    context.stroke(StrokeStyle::new(1.0, 0));
    context.fill(0xff0000).fill(0x00ff00);
    assert_eq!(fill_style(&context, 1).unwrap().color, [1.0, 0.0, 0.0]);
    assert_eq!(fill_style(&context, 2).unwrap().color, [0.0, 1.0, 0.0]);
}

fn definition(id: &str, definitions: &str) -> Gradient {
    let svg = format!(r#"<svg viewBox="0 0 100 100"><defs>{definitions}</defs></svg>"#);
    let document = SvgDocument::parse(&svg).unwrap();
    let gradients = gradients(&document).unwrap();
    (*gradients[id]).clone()
}

const STOPS: &str =
    r##"<stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#000000"/>"##;

fn radial(id: &str, definitions: &str) -> ([Point; 2], [f32; 2]) {
    match *definition(id, definitions).kind() {
        GradientKind::Radial {
            center,
            inner_radius,
            outer_center,
            outer_radius,
            ..
        } => ([center, outer_center], [inner_radius, outer_radius]),
        GradientKind::Linear { .. } => panic!("not a radial gradient"),
    }
}

fn linear(id: &str, definitions: &str) -> [Point; 2] {
    match *definition(id, definitions).kind() {
        GradientKind::Linear { start, end } => [start, end],
        GradientKind::Radial { .. } => panic!("not a linear gradient"),
    }
}

#[test]
fn radial_gradients_are_defined() {
    let definitions =
        format!(r#"<radialGradient id="r" cx="0.25" cy="0.75" r="0.4">{STOPS}</radialGradient>"#);
    let ([_, center], [_, radius]) = radial("r", &definitions);
    assert_eq!(center, Point::new(0.25, 0.75));
    assert_eq!(radius, 0.4);
    let gradient = definition("r", &definitions);
    let stops: Vec<_> = gradient
        .stops()
        .iter()
        .map(|stop| (stop.offset, stop.color))
        .collect();
    assert_eq!(stops, [(0.0, [1.0; 4]), (1.0, [0.0, 0.0, 0.0, 1.0])]);
}

#[test]
fn radial_gradients_have_defaults() {
    let definitions = format!(r#"<radialGradient id="r">{STOPS}</radialGradient>"#);
    let (centers, radii) = radial("r", &definitions);
    assert_eq!(centers, [Point::splat(0.5); 2]);
    assert_eq!(radii, [0.0, 0.5]);
}

#[test]
fn the_focus_is_the_inner_circle() {
    let definitions = format!(
        r#"<radialGradient id="focal" cx="0.5" cy="0.5" r="0.5" fx="0.2" fy="0.3" fr="0.1">{STOPS}</radialGradient>
        <radialGradient id="noFocal" cx="0.2" cy="0.8" r="0.5">{STOPS}</radialGradient>"#
    );
    let ([center, _], [radius, _]) = radial("focal", &definitions);
    assert_eq!(center, Point::new(0.2, 0.3));
    assert_eq!(radius, 0.1);
    let (centers, _) = radial("noFocal", &definitions);
    assert_eq!(centers, [Point::new(0.2, 0.8); 2]);
}

#[test]
fn gradients_can_have_percentages() {
    let definitions = format!(
        r#"<radialGradient id="r" cx="50%" cy="25%" r="50%">{STOPS}</radialGradient>
        <linearGradient id="l" x1="0%" y1="0%" x2="100%" y2="50%">{STOPS}</linearGradient>"#
    );
    let ([_, center], [_, radius]) = radial("r", &definitions);
    assert_eq!(center, Point::new(0.5, 0.25));
    assert_eq!(radius, 0.5);
    assert_eq!(
        linear("l", &definitions),
        [Point::ZERO, Point::new(1.0, 0.5)]
    );
}

#[test]
fn gradient_units_are_the_texture_space() {
    let definitions = format!(
        r#"<radialGradient id="local" gradientUnits="objectBoundingBox">{STOPS}</radialGradient>
        <radialGradient id="global" gradientUnits="userSpaceOnUse" cx="50" cy="50" r="50">{STOPS}</radialGradient>
        <linearGradient id="defaultUnits">{STOPS}</linearGradient>"#
    );
    let space = |id| definition(id, &definitions).options().space;
    assert_eq!(space("local"), TextureSpace::Local);
    assert_eq!(space("global"), TextureSpace::Global);
    assert_eq!(space("defaultUnits"), TextureSpace::Local);
    let ([_, center], _) = radial("global", &definitions);
    assert_eq!(center, Point::splat(50.0));
}

#[test]
fn linear_gradients_are_defined() {
    let definitions = r##"<linearGradient id="l" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#ff0000"/>
        <stop offset="0.5" stop-color="#00ff00"/>
        <stop offset="1" stop-color="#0000ff"/>
    </linearGradient>"##;
    assert_eq!(
        linear("l", definitions),
        [Point::ZERO, Point::new(0.0, 1.0)]
    );
    let gradient = definition("l", definitions);
    let offsets: Vec<_> = gradient.stops().iter().map(|stop| stop.offset).collect();
    assert_eq!(offsets, [0.0, 0.5, 1.0]);
}

#[test]
fn parts_start_with_a_move() {
    let parts = subpaths("M 10 10 L 20 20 M 30 30 L 40 40");
    assert_eq!(parts, ["M 10 10 L 20 20 ", "M 30 30 L 40 40"]);
}

#[test]
fn parts_start_with_a_relative_move() {
    let parts = subpaths("M 10 10 L 20 20 m 5 5 L 15 15");
    assert_eq!(parts, ["M 10 10 L 20 20 ", "m 5 5 L 15 15"]);
}

#[test]
fn what_comes_before_the_first_move_is_a_part() {
    let parts = subpaths("L 10 10 M 20 20 L 30 30");
    assert_eq!(parts, ["L 10 10 ", "M 20 20 L 30 30"]);
}

#[test]
fn there_are_no_empty_parts() {
    let parts = subpaths("M 10 10 L 20 20   M 30 30 L 40 40");
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|part| !part.trim().is_empty()));
}

#[test]
fn a_path_can_have_a_single_part() {
    let data = "M 10 10 L 20 20 L 30 30 Z";
    assert_eq!(subpaths(data), [data]);
}

#[test]
fn areas_are_those_of_the_bounds() {
    assert_eq!(estimated_area("M 0 0 L 10 0 L 10 10 L 0 10 Z"), 100.0);
}

#[test]
fn areas_with_decimal_coordinates() {
    assert_eq!(
        estimated_area("M 0.5 0.5 L 10.5 0.5 L 10.5 10.5 L 0.5 10.5 Z"),
        100.0
    );
}

/// As upstream, exponents are numbers of their own here.
#[test]
fn areas_with_signs_and_exponents() {
    assert_eq!(estimated_area("M +1 +2 L +4 +6"), 12.0);
    assert_eq!(estimated_area("M 0 0 L 2e1 5"), 2.0);
}

#[test]
fn exponents_can_have_a_sign() {
    let expected = [[-150.0, -0.25], [20.0, 3.0]];
    assert_eq!(points_of("M1.5e+2 2.5e-1L2E1 3e0"), expected);
}

#[test]
fn a_point_has_no_area() {
    assert_eq!(estimated_area("M 0 0"), 0.0);
}

#[test]
fn an_empty_path_has_no_area() {
    assert_eq!(estimated_area(""), 0.0);
}

#[test]
fn areas_with_negative_coordinates() {
    assert_eq!(estimated_area("M -5 -5 L 5 -5 L 5 5 L -5 5 Z"), 100.0);
}

fn instruction_count(path: &mut GraphicsPath, data: &str) -> [usize; 2] {
    let before = path.instructions().len();
    parse_path_data(data, path).unwrap();
    [before, path.instructions().len()]
}

#[test]
fn path_data_is_added() {
    assert_eq!(
        instruction_count(&mut GraphicsPath::new(), "M 10 10 L 20 20"),
        [0, 2]
    );
}

#[test]
fn path_data_can_have_short_curves() {
    let counts = instruction_count(&mut GraphicsPath::new(), "M 0 0 Q 50 25 100 0 T 200 0");
    assert_eq!(counts, [0, 3]);
}

#[test]
fn path_data_keeps_what_was_there() {
    let mut path = GraphicsPath::new();
    path.move_to(0.0, 0.0);
    assert_eq!(instruction_count(&mut path, "M 10 10 L 20 20"), [1, 3]);
}

// From here on not from PixiJS.

#[test]
fn styles_are_inherited_and_overridden() {
    let context = drawn(
        r#"<svg fill="red" stroke="blue"><g fill="green" style="stroke-width: 3; fill-opacity: 0.5">
            <rect width="10" height="10"/><rect width="10" height="10" fill="none"/>
        </g></svg>"#,
    );
    let instructions = context.instructions();
    let [
        GraphicsInstruction::Fill { style: fill, .. },
        GraphicsInstruction::Stroke { style: stroke, .. },
        ..,
    ] = &instructions[..]
    else {
        panic!("{instructions:?}");
    };
    assert_eq!(fill.color, [0.0, 128.0 / 255.0, 0.0]);
    assert_eq!(fill.alpha, 0.5);
    assert_eq!(stroke.fill.color, [0.0, 0.0, 1.0]);
    // As upstream, only elements that have a stroke of their own can change its width.
    assert_eq!(stroke.width, 1.0);
}

#[test]
fn transforms_are_ignored_like_upstream() {
    let context = drawn(
        r#"<svg viewBox="0 0 1 1"><g transform="scale(100)"><rect width="10" height="10" transform="translate(5)"/></g></svg>"#,
    );
    assert_eq!(context.bounds(), Bounds::new(0.0, 0.0, 10.0, 10.0));
}

#[test]
fn gradients_are_found_by_their_id() {
    let context = drawn(&format!(
        r##"<svg><defs><linearGradient id="a">{STOPS}</linearGradient></defs>
        <rect width="10" height="10" fill="url(#a)"/><rect width="10" height="10" fill="url('#a')"/></svg>"##
    ));
    for index in 0..2 {
        assert!(matches!(
            fill_style(&context, index).unwrap().paint,
            Paint::Gradient(_)
        ));
    }
}

#[test]
fn mistakes_are_errors() {
    let context = GraphicsContext::new();
    let error = |svg: &str| context.svg(svg).err();
    assert_eq!(error("no svg"), Some(SvgError::NoDocument));
    assert_eq!(
        error(r#"<svg><path d="M 1"/></svg>"#),
        Some(SvgError::PathData)
    );
    assert!(matches!(
        error("<svg><path/></svg>"),
        Some(SvgError::MissingAttribute { .. })
    ));
    assert!(matches!(
        error(r#"<svg><rect fill="no color"/></svg>"#),
        Some(SvgError::Color(_))
    ));
}

#[test]
fn malformed_documents_end() {
    let tags = [
        "<",
        ">",
        "</",
        "/>",
        "<!--",
        "-->",
        "<![CDATA[",
        "<!DOCTYPE [",
        "<?",
        "<svg",
        "<g ",
        "a=",
        "\"",
        "'",
        "&#x;",
        "&amp",
        "é",
        " ",
        "<path d='M 0 0 a 1 1 0 1 1 e 5 5 z 5 l",
        "viewBox",
        "=",
    ];
    // All pairs, triples would take too long in a debug build.
    for first in tags {
        for second in tags {
            for prefix in ["", "<svg>", "<svg><g a='"] {
                _ = GraphicsContext::new().svg(&format!("{prefix}{first}{second}"));
            }
        }
    }
    let deep = "<g>".repeat(100_000);
    drawn(&format!("<svg>{deep}<rect width='1' height='1'/>"));
}

#[test]
fn more_than_three_parts_of_an_evenodd_path_are_a_fill_with_holes() {
    let squares = |count: usize| {
        let squares = [(0, 200), (10, 180), (20, 160), (30, 140)];
        let parts = squares[..count].iter();
        let data: String = parts
            .map(|(at, size)| format!("M{at} {at}h{size}v{size}h-{size}z"))
            .collect();
        path_with_rule(&data, EVENODD).instructions().len()
    };
    // The third of three squares is filled again.
    assert_eq!([squares(2), squares(3), squares(4)], [1, 2, 1]);
}

#[test]
fn lines_are_not_filled() {
    let context = drawn(
        r#"<svg fill="red" stroke="blue"><line x2="10" y2="10"/><polyline points="0 0 9 0 9 9"/></svg>"#,
    );
    let instructions = context.instructions();
    let mut strokes = instructions
        .iter()
        .map(|instruction| matches!(instruction, GraphicsInstruction::Stroke { .. }));
    assert_eq!(strokes.len(), 2);
    assert!(strokes.all(|is_stroke| is_stroke));
}

#[test]
fn lines_have_a_start_and_an_end() {
    let context = drawn(r#"<svg stroke="blue"><line x1="3" y1="4" x2="10" y2="20"/></svg>"#);
    let instructions = context.instructions();
    let [GraphicsInstruction::Stroke { path, .. }] = &instructions[..] else {
        panic!("unexpected {instructions:?}");
    };
    assert!(matches!(
        path.instructions(),
        [
            PathInstruction::MoveTo(Point { x: 3.0, y: 4.0 }),
            PathInstruction::LineTo(Point { x: 10.0, y: 20.0 }),
        ]
    ));
}

#[test]
fn opacity_is_the_alpha_of_fill_and_stroke() {
    let context = drawn(
        r#"<svg><rect width="9" height="9" fill="red" stroke="blue" fill-opacity="0.2" opacity="0.5"/></svg>"#,
    );
    let [fill, stroke] = [context.fill_style(), context.stroke_style().fill];
    assert_eq!([fill.alpha, stroke.alpha], [0.5, 0.5]);
}

fn points_of(data: &str) -> Vec<[f32; 2]> {
    let path = GraphicsPath::from_svg(data).unwrap();
    let points = path
        .instructions()
        .iter()
        .map(|instruction| match instruction {
            PathInstruction::LineTo(point) => [point.x, point.y],
            // Tells them apart from lines
            PathInstruction::MoveTo(point) => [-point.x, -point.y],
            _ => [f32::MAX; 2],
        });
    points.collect()
}

#[test]
fn more_points_after_a_move_are_lines() {
    let expected = [[-1.0, -2.0], [11.0, 2.0], [11.0, 12.0]];
    assert_eq!(points_of("M1 2 11 2 11 12"), expected);
    assert_eq!(points_of("m1 2 10 0 0 10"), expected);
}

#[test]
fn closed_paths_go_on_from_their_start() {
    let points = points_of("M10 10H20V20zl5 5");
    assert_eq!(points.last(), Some(&[15.0, 15.0]));
}

#[test]
fn entities_are_replaced() {
    let id = |id: &str| {
        let definitions = format!(r#"<linearGradient id="{id}"/>"#);
        let document = SvgDocument::parse(&format!("<svg><defs>{definitions}</defs></svg>"));
        let document = document.unwrap();
        let gradients = gradients(&document).unwrap();
        gradients.into_keys().next().unwrap().to_owned()
    };
    assert_eq!(id("&lt;&#65;&#x42;&amp;&quot;&apos;&gt;"), "<AB&\"'>");
    // These stay as they are.
    let long = format!("&#{}65;", "0".repeat(40));
    for text in ["&ns_svg;", "a & b;", "&", "&é;", "&#xffffffff;", &long] {
        assert_eq!(id(text), text);
    }
}

/// With a quadratic search, this would take minutes.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn many_signs_that_start_no_entity_are_read_quickly() {
    let start = std::time::Instant::now();
    let text = "&".repeat(1 << 21);
    drawn(&format!(r#"<svg><g id="{text}"/></svg>"#));
    assert!(start.elapsed().as_secs() < 10);
}

#[test]
fn small_documents_cannot_have_any_number_of_points() {
    // Each path has 100 circles of about 1000 points.
    let circle = "a2e4 2e4 0 1 1 1 0z";
    let path = format!(r#"<path d="M0 0{}"/>"#, circle.repeat(100));
    let context = drawn(&format!("<svg>{}</svg>", path.repeat(1000)));
    let instructions = context.instructions();
    assert!((2..1000).contains(&instructions.len()));
}

#[test]
fn many_radial_gradients_have_small_textures() {
    let gradient = "<radialGradient/>".repeat(1024);
    let document = |id| {
        format!(
            r#"<svg><defs><radialGradient id="{id}"/>{gradient}<radialGradient id="last"/></defs></svg>"#
        )
    };
    let text = document("first");
    let document = SvgDocument::parse(&text).unwrap();
    let gradients = gradients(&document).unwrap();
    let sizes = ["first", "last"].map(|id| gradients[id].options().texture_size);
    assert_eq!(sizes, [256, 32]);
}

#[test]
fn curves_and_arcs_in_path_data_keep_all_their_numbers() {
    let instructions = |data: &str| {
        let path = GraphicsPath::from_svg(data).unwrap();
        let numbers = path
            .instructions()
            .iter()
            .map(|instruction| match instruction {
                PathInstruction::MoveTo(point) => vec![point.x, point.y],
                PathInstruction::BezierCurveTo {
                    control1: a,
                    control2: b,
                    end,
                    ..
                } => vec![a.x, a.y, b.x, b.y, end.x, end.y],
                PathInstruction::QuadraticCurveTo { control, end, .. } => {
                    vec![control.x, control.y, end.x, end.y]
                }
                other => panic!("unexpected {other:?}"),
            });
        numbers.collect::<Vec<_>>()
    };
    assert_eq!(
        instructions("M10 20C1 2 3 4 5 6c1 2 3 4 5 6"),
        [
            vec![10.0, 20.0],
            vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            vec![6.0, 8.0, 8.0, 10.0, 10.0, 12.0],
        ]
    );
    // The first control point mirrors the last one.
    assert_eq!(
        instructions("M10 20C1 2 3 4 5 6s1 2 3 4S7 8 9 10")[2..],
        [
            vec![7.0, 8.0, 6.0, 8.0, 8.0, 10.0],
            vec![10.0, 12.0, 7.0, 8.0, 9.0, 10.0],
        ]
    );
    assert_eq!(
        instructions("M10 20Q1 2 3 4q1 2 3 5")[1..],
        [vec![1.0, 2.0, 3.0, 4.0], vec![4.0, 6.0, 6.0, 9.0]]
    );

    for (flags, expected) in [
        ("0 0", [false, false]),
        ("0 1", [false, true]),
        ("1 0", [true, false]),
        ("1 1", [true, true]),
    ] {
        let path = GraphicsPath::from_svg(&format!("M10 20a1 2 3 {flags} 4 5")).unwrap();
        let PathInstruction::ArcToSvg {
            radii,
            rotation,
            large_arc,
            sweep,
            end,
        } = &path.instructions()[1]
        else {
            panic!("{:?}", path.instructions());
        };
        let numbers = [radii.x, radii.y, *rotation, end.x, end.y];
        assert_eq!(numbers, [1.0, 2.0, 3.0, 14.0, 25.0]);
        assert_eq!([*large_arc, *sweep], expected);
    }
}

#[test]
fn rectangles_can_have_round_corners() {
    let radius = |attributes: &str| {
        let context = drawn(&format!(
            r#"<svg><rect x="1" y="2" width="30" height="40" {attributes}/></svg>"#
        ));
        let instructions = context.instructions();
        let GraphicsInstruction::Fill { path, .. } = &instructions[0] else {
            panic!("{instructions:?}");
        };
        let (rect, radius) = match &path.instructions()[0] {
            PathInstruction::Rect { rect, .. } => (*rect, None),
            PathInstruction::RoundRect { rect, .. } => (rect.bounds(), Some(rect.radius)),
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(rect, Rectangle::new(1.0, 2.0, 30.0, 40.0));
        radius
    };
    assert_eq!(radius(""), None);
    assert_eq!(radius(r#"rx="5""#), Some(5.0));
    assert_eq!(radius(r#"ry="6""#), Some(6.0));
    assert_eq!(radius(r#"rx="5" ry="6""#), Some(5.0));
    assert_eq!(radius(r#"rx="0" ry="6""#), Some(6.0));
}

#[test]
fn nothing_is_painted_with_none() {
    let kinds = |attributes: &str| {
        let context = drawn(&format!(
            r#"<svg><rect width="9" height="9" {attributes}/></svg>"#
        ));
        let instructions = context.instructions();
        let kinds = instructions.iter().map(|instruction| match instruction {
            GraphicsInstruction::Fill { .. } => "fill",
            GraphicsInstruction::Stroke { .. } => "stroke",
            GraphicsInstruction::Texture(_) => "texture",
        });
        kinds.collect::<Vec<_>>()
    };
    assert_eq!(kinds(r#"fill="none" stroke="red""#), ["stroke"]);
    assert_eq!(kinds(r#"fill="red" stroke="none""#), ["fill"]);
    assert_eq!(kinds(r#"fill="red" stroke="blue""#), ["fill", "stroke"]);
}

/// The last one replaces the others, as upstream.
#[test]
fn the_last_gradient_with_an_id_is_used() {
    let gradient =
        |color| format!(r#"<linearGradient id="a"><stop stop-color="{color}"/></linearGradient>"#);
    let gradients = ["red", "lime", "blue"].map(gradient);
    for (text, expected) in [
        (gradients.concat(), [0.0, 0.0, 1.0, 1.0]),
        (
            format!("{}</defs><defs>{}", gradients[2], gradients[1]),
            [0.0, 1.0, 0.0, 1.0],
        ),
    ] {
        let gradient = definition("a", &text);
        assert_eq!(gradient.stops()[0].color, expected);
    }
}

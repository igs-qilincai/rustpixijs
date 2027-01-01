// Ported from PixiJS v8.24.0 src/scene/graphics/shared/__tests__/SVGExporter.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::PI;
use std::rc::Rc;

use super::*;
use crate::graphics::{Graphics, GraphicsPath};
use crate::interface::{ColorStop, GradientOptions};
use crate::math::Point;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

// The exporter writes double-quoted attributes. Keep the order of tags,
// ignore attribute order and normalize generated gradient numbers.
fn normalize(svg: &str) -> Vec<(String, Vec<String>)> {
    let mut tags = Vec::new();
    for tag in svg.split('<').skip(1) {
        let (tag, t) = tag.split_once('>').unwrap();
        assert!(t.trim().is_empty());
        let (name, mut rest) = tag
            .trim_end_matches('/')
            .split_once(' ')
            .unwrap_or((tag, ""));
        let mut attrs = Vec::new();
        while !rest.is_empty() {
            let (key, value) = rest.split_once("=\"").unwrap();
            let (value, tail) = value.split_once('"').unwrap();
            rest = tail.trim_start();
            let attr = if value.starts_with("pixi-grad-") {
                "gradient"
            } else if value.starts_with("url(#pixi-grad-") {
                "url(#gradient)"
            } else {
                value
            };
            attrs.push(format!("{key}={attr}"));
        }
        attrs.sort();
        tags.push((name.into(), attrs));
    }
    tags
}

fn check(context: &GraphicsContext, view: &str, path: &str, attrs: &str) {
    let mut values = view.split_whitespace().skip(2);
    let (w, h) = (values.next().unwrap(), values.next().unwrap());
    let expected = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{view}"><path d="{path}" {attrs}/></svg>"#
    );
    assert_eq!(normalize(&context.to_svg().unwrap()), normalize(&expected));
}

#[test]
fn solid_shapes() {
    check(
        GraphicsContext::new()
            .rect(10., 20., 100., 50.)
            .fill(0xff0000),
        "10 20 100 50",
        "M10 20L110 20L110 70L10 70Z",
        r##"fill="#ff0000""##,
    );
    check(
        GraphicsContext::new().circle(50., 50., 30.).fill(0x00ff00),
        "20 20 60 60",
        "M20 50A30 30 0 1 1 80 50A30 30 0 1 1 20 50Z",
        r##"fill="#00ff00""##,
    );
    check(
        GraphicsContext::new()
            .rect(0., 0., 50., 50.)
            .fill([1., 1., 1., 0.5]),
        "0 0 50 50",
        "M0 0L50 0L50 50L0 50Z",
        r##"fill="#ffffff" fill-opacity="0.5""##,
    );
    check(
        GraphicsContext::new().ellipse(50., 50., 40., 20.).fill(0),
        "10 30 80 40",
        "M10 50A40 20 0 1 1 90 50A40 20 0 1 1 10 50Z",
        r##"fill="#000000""##,
    );
    check(
        GraphicsContext::new()
            .round_rect(0., 0., 100., 50., 10.)
            .fill(0),
        "0 0 100 50",
        concat!(
            "M10 0L90 0A10 10 0 0 1 100 10L100 40A10 10 0 0 1 90 50",
            "L10 50A10 10 0 0 1 0 40L0 10A10 10 0 0 1 10 0Z"
        ),
        r##"fill="#000000""##,
    );
    check(
        GraphicsContext::new()
            .poly([0., 0., 50., 100., 100., 0.], true)
            .fill(0),
        "0 0 100 100",
        "M0 0L50 100L100 0Z",
        r##"fill="#000000""##,
    );
}

#[test]
fn curves_keep_their_control_points() {
    check(
        GraphicsContext::new()
            .move_to(0., 0.)
            .bezier_curve_to(10., 20., 30., 40., 50., 60., None)
            .fill(0),
        "0 0 50 60",
        "M0 0C10 20 30 40 50 60",
        r##"fill="#000000""##,
    );
    check(
        GraphicsContext::new()
            .move_to(0., 0.)
            .quadratic_curve_to(25., 50., 50., 0., None)
            .fill(0),
        "0 0 50 24.9",
        "M0 0Q25 50 50 0",
        r##"fill="#000000""##,
    );
}

#[test]
fn implicit_path_starts_are_explicit_in_svg() {
    let g = GraphicsContext::new();
    g.line_to(50., 0.)
        .line_to(50., 50.)
        .line_to(0., 50.)
        .fill(0);
    let svg = g.to_svg().unwrap();
    assert!(svg.contains(r#"d="M0 0L50 0L50 50L0 50""#), "{svg}");
    let copy = GraphicsContext::new();
    copy.svg(&svg).unwrap();
    assert!(copy.contains_point(Point::splat(25.)));
    g.clear()
        .quadratic_curve_to(25., 50., 50., 0., None)
        .stroke(0);
    assert!(g.to_svg().unwrap().contains(r#"d="M0 0Q25 50 50 0"#));
    g.clear()
        .bezier_curve_to(10., 20., 30., 40., 50., 60., None)
        .stroke(0);
    assert!(g.to_svg().unwrap().contains(r#"d="M0 0C10 20 30 40 50 60"#));
    g.clear()
        .arc_to_svg(10., 10., 0., true, false, 20., 0.)
        .stroke(0);
    assert!(g.to_svg().unwrap().contains(r#"d="M0 0A10 10 0 1 0 20 0"#));
    g.clear()
        .close_path()
        .move_to(3., 4.)
        .line_to(5., 6.)
        .stroke(0);
    assert!(g.to_svg().unwrap().contains(r#"d="M3 4L5 6"#));
}

#[test]
fn continuation_after_shape_uses_its_position() {
    let g = GraphicsContext::new();
    g.circle(20., 30., 5.).line_to(40., 45.).stroke(0);
    let svg = g.to_svg().unwrap();
    assert!(svg.contains("ZM20 30L40 45"), "{svg}");
    g.clear()
        .translate(3., 5.)
        .round_rect(5., 6., 20., 20., 4.)
        .line_to(40., 45.)
        .stroke(0);
    let svg = g.to_svg().unwrap();
    assert!(svg.contains("ZM8 11L43 50"), "{svg}");
    let mut line = GraphicsPath::new();
    line.line_to(40., 45.);
    g.clear()
        .reset_transform()
        .circle(20., 30., 5.)
        .path(&line)
        .stroke(0);
    let svg = g.to_svg().unwrap();
    assert!(svg.contains("ZM20 30L40 45"), "{svg}");
}

#[test]
fn non_finite_curves_cannot_become_valid_round_shapes() {
    let g = GraphicsContext::new();
    for n in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        g.clear().round_rect(5., 5., 20., 20., n).fill(0);
        assert_eq!(g.to_svg(), Err(SvgError::Export));
        g.clear().arc(10., 10., 5., 0., n, false).stroke(0);
        assert_eq!(g.to_svg(), Err(SvgError::Export));
        let mut nested = GraphicsPath::new();
        nested.round_rect(0., 0., 20., 20., n);
        g.clear()
            .path(&nested)
            .regular_poly(50., 50., 20., 5, 0., None)
            .fill(0);
        assert_eq!(g.to_svg(), Err(SvgError::Export));
    }
}

fn black(width: f32) -> StrokeStyle {
    StrokeStyle {
        width,
        fill: FillStyle {
            color: [0.; 3],
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn stroke_bounds_and_attributes() {
    let mut blue = black(3.);
    blue.fill.color = [0., 0., 1.];
    check(
        GraphicsContext::new()
            .move_to(0., 0.)
            .line_to(100., 100.)
            .stroke(blue),
        "-1.5 -1.5 103 103",
        "M0 0L100 100",
        r##"fill="none" stroke="#0000ff" stroke-width="3""##,
    );
    let style = StrokeStyle {
        cap: LineCap::Round,
        join: LineJoin::Bevel,
        ..black(2.)
    };
    check(
        GraphicsContext::new()
            .move_to(0., 0.)
            .line_to(100., 0.)
            .stroke(style),
        "-1 -1 102 2",
        "M0 0L100 0",
        r##"stroke-width="2" fill="none" stroke="#000000" stroke-linecap="round" stroke-linejoin="bevel""##,
    );
    let g = Graphics::new();
    g.rect(10., 10., 80., 80.).stroke(black(4.));
    check(
        &g,
        "8 8 84 84",
        "M10 10L90 10L90 90L10 90Z",
        r##"fill="none" stroke="#000000" stroke-width="4""##,
    );
    let bounds = g.bounds();
    assert!(g.to_svg().unwrap().contains(&format!(
        r#"viewBox="{} {} {} {}""#,
        bounds.min_x,
        bounds.min_y,
        bounds.max_x - bounds.min_x,
        bounds.max_y - bounds.min_y
    )));
}

#[test]
fn holes_are_evenodd_and_round_trip() {
    let g = GraphicsContext::new();
    g.rect(0., 0., 100., 100.)
        .fill(0)
        .rect(25., 25., 50., 50.)
        .cut();
    check(
        &g,
        "0 0 100 100",
        "M0 0L100 0L100 100L0 100ZM0 0M25 25L75 25L75 75L25 75Z",
        r##"fill="#000000" fill-rule="evenodd""##,
    );
    for curved in [false, true] {
        if curved {
            g.clear();
            g.rect(0., 0., 100., 100.)
                .fill(0)
                .circle(50., 50., 25.)
                .cut();
        }
        let svg = g.to_svg().unwrap();
        assert!(!svg.contains('A'));
        let copy = GraphicsContext::new();
        copy.svg(&svg).unwrap();
        assert!(copy.contains_point(Point::splat(5.)));
        assert!(!copy.contains_point(Point::splat(50.)));
    }
}

fn stops() -> Vec<ColorStop> {
    vec![
        ColorStop {
            offset: 0.,
            color: [1., 0., 0., 1.],
        },
        ColorStop {
            offset: 1.,
            color: [0., 0., 1., 0.5],
        },
    ]
}

#[test]
fn linear_and_radial_gradients_are_referenced_by_their_paths() {
    let g = GraphicsContext::new();
    let linear = Gradient::new(
        GradientKind::Linear {
            start: Point::ZERO,
            end: Point::new(1., 0.),
        },
        stops(),
        GradientOptions::default(),
    );
    g.rect(0., 0., 100., 100.).fill(linear);
    let expected = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100"><defs>"#,
        r#"<linearGradient id="pixi-grad-9" gradientUnits="objectBoundingBox" x1="0" y1="0" x2="1" y2="0">"#,
        r##"<stop offset="0" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff"/></linearGradient></defs>"##,
        r#"<path d="M0 0L100 0L100 100L0 100Z" fill="url(#pixi-grad-9)"/></svg>"#
    );
    assert_eq!(normalize(&g.to_svg().unwrap()), normalize(expected));
    let radial = Gradient::new(
        GradientKind::Radial {
            center: Point::new(15., 20.),
            outer_center: Point::new(20., 30.),
            outer_radius: 25.,
            inner_radius: 0.,
            scale: 1.,
            rotation: 0.,
        },
        stops(),
        GradientOptions {
            space: TextureSpace::Global,
            ..Default::default()
        },
    );
    g.stroke(StrokeStyle {
        fill: FillStyle {
            paint: Paint::Gradient(Rc::new(radial)),
            alpha: 0.8,
            ..Default::default()
        },
        width: 2.,
        miter_limit: 4.,
        ..Default::default()
    });
    let svg = g.to_svg().unwrap();
    for attr in [
        r#"id="pixi-grad-0""#,
        r#"fill="url(#pixi-grad-0)""#,
        r#"<radialGradient id="pixi-grad-1" gradientUnits="userSpaceOnUse" cx="20" cy="30" r="25" fx="15" fy="20">"#,
        r#"stroke="url(#pixi-grad-1)""#,
        r#"stroke-opacity="0.8""#,
        r#"stroke-miterlimit="4""#,
    ] {
        assert!(svg.contains(attr), "{svg}");
    }
    let copy = GraphicsContext::new();
    copy.svg(&svg).unwrap();
    assert_eq!(copy.instructions().len(), 2);
}

#[test]
fn complex_shapes_are_only_written_once() {
    let g = GraphicsContext::new();
    g.rect(0., 0., 10., 10.)
        .regular_poly(50., 50., 20., 6, 0., None)
        .fill(0);
    let svg = g.to_svg().unwrap();
    assert_eq!(svg.matches("M0 0").count(), 1);
    g.clear()
        .regular_poly(20., 20., 10., 5, 0., None)
        .regular_poly(80., 80., 10., 5, 0., None)
        .fill(0);
    assert_eq!(g.to_svg().unwrap().matches('M').count(), 2);
}

#[test]
fn transforms_and_arcs_after_a_closed_shape() {
    let g = GraphicsContext::new();
    g.arc(50., 50., 25., 0., PI, false).fill(0);
    assert!(g.to_svg().unwrap().contains(r#"d="M75 50"#));
    g.clear()
        .translate(100., 200.)
        .rect(0., 0., 10., 10.)
        .fill(0);
    let svg = g.to_svg().unwrap();
    assert!(svg.contains("M100 200L110 200L110 210L100 210Z"));
    g.clear()
        .reset_transform()
        .rect(0., 0., 10., 10.)
        .arc(50., 50., 10., 0., PI, false)
        .fill(0);
    assert!(g.to_svg().unwrap().contains("ZM60 50A"));
}

#[test]
fn precision_ties_negative_zero_and_limits() {
    let g = GraphicsContext::new();
    g.move_to(-0.0, -0.001).line_to(1.125, -1.125).stroke(0);
    let svg = g.to_svg().unwrap();
    assert_eq!(svg, g.to_svg_with_precision(2).unwrap());
    assert!(svg.contains("M0 0L1.13 -1.13"));
    assert!(
        g.to_svg_with_precision(3)
            .unwrap()
            .contains("M0 -0.001L1.125 -1.125")
    );
    assert!(g.to_svg_with_precision(0).unwrap().contains("M0 0L1 -1"));
    assert!(g.to_svg_with_precision(100).is_ok());
    assert_eq!(g.to_svg_with_precision(101), Err(SvgError::Precision));
    for n in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        g.clear().move_to(0., 0.).line_to(n, 1.).stroke(0);
        assert_eq!(g.to_svg(), Err(SvgError::Export));
    }
}

#[test]
fn nested_shared_paths_obey_the_output_limit() {
    let mut path = GraphicsPath::new();
    path.rect(0., 0., 2., 2.);
    for _ in 0..6 {
        let mut parent = GraphicsPath::new();
        parent.add_path(&path, None).add_path(&path, None);
        path = parent;
    }
    let g = GraphicsContext::new();
    g.path(&path).fill(0);
    let svg = g.to_svg().unwrap();
    assert_eq!(svg.matches('M').count(), 64);
    let mut doc = Document {
        text: String::new(),
        precision: 2,
        limit: svg.len() - 1,
    };
    assert!(doc.draw(&g).is_err());
    assert!(doc.text.len() < svg.len());
    assert_eq!(g.to_svg().unwrap(), svg);
    g.clear().translate(3., 5.).path(&path).fill(0);
    let svg = g.to_svg().unwrap();
    assert_eq!(svg.matches("M3 5L5 5L5 7L3 7Z").count(), 64);
}

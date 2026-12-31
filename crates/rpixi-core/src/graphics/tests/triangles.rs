//! Small shapes with triangles that are known. The numbers were worked out by hand or computed with PixiJS v8.24.0, and
//! have three decimal places.

use super::new_texture;
use crate::graphics::build::{Batch, GraphicsGeometry, Run};
use crate::graphics::{GraphicsContext, GraphicsPath, build_geometry_from_path};
use crate::interface::{
    Counters, FillStyle, LineCap, LineJoin, Paint, StrokeStyle, Texture, TextureDescriptor,
    TextureFrame, TextureLibrary, TextureSpace, Topology, WrapMode,
};
use crate::math::{GroupD8, Matrix};
use crate::shapes::Rectangle;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// What one shape is divided into. Indices start at its first vertex.
struct Part {
    topology: Topology,
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    /// For smooth graphics
    extras: Vec<Vec<f32>>,
}

impl Part {
    fn new(geometry: &GraphicsGeometry, run: &Run, batch: &Batch) -> Self {
        let first = batch.vertices.start - run.vertices.start;
        let extras = geometry.extras(run);
        let extra_count = extras.len() / run.vertices.len().max(1);
        let extras = extras.chunks(extra_count.max(1)).map(<[f32]>::to_vec);
        Self {
            topology: run.topology,
            positions: geometry.positions(&batch.vertices).to_vec(),
            uvs: geometry.uvs(&batch.vertices).to_vec(),
            indices: {
                let indices = geometry.indices(&batch.indices).iter();
                indices.map(|index| index - first).collect()
            },
            extras: {
                let extras = extras.skip(first as usize);
                extras.take(batch.vertices.len()).collect()
            },
        }
    }

    /// The sum over all triangles
    fn area(&self) -> f32 {
        let (triangles, _) = self.indices.as_chunks::<3>();
        let areas = triangles.iter().map(|triangle| {
            let [a, b, c] = triangle.map(|index| self.positions[index as usize]);
            (((b[0] - a[0]) * (c[1] - a[1])) - ((b[1] - a[1]) * (c[0] - a[0]))).abs() / 2.0
        });
        areas.sum()
    }
}

fn parts_in(context: &GraphicsContext, is_smooth: bool, library: &mut TextureLibrary) -> Vec<Part> {
    let geometry = context.geometry(is_smooth, library, &mut Counters::default());
    let runs = geometry.runs().iter();
    let parts = runs.flat_map(|run| {
        let batches = geometry.run_batches(run).iter();
        batches.map(|batch| Part::new(&geometry, run, batch))
    });
    parts.collect()
}

fn parts(context: &GraphicsContext) -> Vec<Part> {
    parts_in(context, false, &mut TextureLibrary::default())
}

fn smooth(draw: impl FnOnce(&GraphicsContext)) -> Part {
    let context = GraphicsContext::new();
    draw(&context);
    let mut parts = parts_in(&context, true, &mut TextureLibrary::default());
    assert_eq!(parts.len(), 1);
    parts.remove(0)
}

fn part(draw: impl FnOnce(&GraphicsContext)) -> Part {
    let context = GraphicsContext::new();
    draw(&context);
    let mut parts = parts(&context);
    assert_eq!(parts.len(), 1);
    parts.remove(0)
}

fn line(points: &[[f32; 2]], style: &StrokeStyle) -> Part {
    part(|context| {
        for (index, [x, y]) in points.iter().enumerate() {
            if index == 0 {
                context.move_to(*x, *y);
            } else {
                context.line_to(*x, *y);
            }
        }
        context.stroke(style);
    })
}

fn joined(width: f32, join: LineJoin) -> StrokeStyle {
    StrokeStyle {
        join,
        ..StrokeStyle::new(width, "red")
    }
}

fn assert_near<const N: usize>(actual: &[[f32; N]], expected: &[[f32; N]]) {
    let is_near = |(a, b): (&f32, &f32)| (a - b).abs() < 1.0e-3;
    let numbers = actual.as_flattened().iter().zip(expected.as_flattened());
    assert!(
        actual.len() == expected.len() && { numbers }.all(is_near),
        "{actual:?} instead of {expected:?}"
    );
}

/// The indices of a strip without the triangles that start at `missing`, because they have no area.
fn strip(count: u32, missing: &[u32]) -> Vec<u32> {
    let triangles = (0..count - 2).filter(|index| !missing.contains(index));
    triangles
        .flat_map(|index| [index, index + 1, index + 2])
        .collect()
}

const RIGHT_TURN: [[f32; 2]; 3] = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
const LEFT_TURN: [[f32; 2]; 3] = [[0.0, 0.0], [10.0, 0.0], [10.0, -10.0]];

#[test]
fn miter_joins_meet_in_a_corner() {
    let right = line(&RIGHT_TURN, &joined(4.0, LineJoin::Miter));
    assert_near(
        &right.positions,
        &[
            [0.0, 2.0],
            [0.0, -2.0],
            [8.0, 2.0],
            [12.0, -2.0],
            [8.0, 10.0],
            [12.0, 10.0],
        ],
    );
    assert_eq!(right.indices, strip(6, &[]));
    let left = line(&LEFT_TURN, &joined(4.0, LineJoin::Miter));
    assert_near(
        &left.positions,
        &[
            [0.0, 2.0],
            [0.0, -2.0],
            [12.0, 2.0],
            [8.0, -2.0],
            [12.0, -10.0],
            [8.0, -10.0],
        ],
    );
    assert_eq!(left.indices, strip(6, &[]));
}

#[test]
fn bevel_joins_cut_the_corner_off() {
    // A miter of 1.41 is longer than this limit.
    let limited = StrokeStyle {
        miter_limit: 1.0,
        ..joined(4.0, LineJoin::Miter)
    };
    for style in [joined(4.0, LineJoin::Bevel), limited] {
        let right = line(&RIGHT_TURN, &style);
        assert_near(
            &right.positions,
            &[
                [0.0, 2.0],
                [0.0, -2.0],
                [8.0, 2.0],
                [10.0, -2.0],
                [8.0, 2.0],
                [12.0, 0.0],
                [8.0, 10.0],
                [12.0, 10.0],
            ],
        );
        assert_eq!(right.indices, strip(8, &[2]));
        let left = line(&LEFT_TURN, &style);
        assert_near(
            &left.positions,
            &[
                [0.0, 2.0],
                [0.0, -2.0],
                [10.0, 2.0],
                [8.0, -2.0],
                [12.0, 0.0],
                [8.0, -2.0],
                [12.0, -10.0],
                [8.0, -10.0],
            ],
        );
        assert_eq!(left.indices, strip(8, &[3]));
    }
}

#[test]
fn round_joins_go_around_the_corner() {
    let right = line(&RIGHT_TURN, &joined(0.5, LineJoin::Round));
    let around = |points: [[f32; 2]; 5]| points.map(|[x, y]| [10.0 + x, y]);
    let [a, b, c, d, e] = around([
        [0.0, -0.25],
        [0.096, -0.231],
        [0.177, -0.177],
        [0.231, -0.096],
        [0.25, 0.0],
    ]);
    let (inner, center) = ([9.75, 0.25], [10.0, 0.0]);
    let start = [[0.0, 0.25], [0.0, -0.25]];
    let arc = [center, a, center, b, center, c, center, d, center, e];
    let end = [[9.75, 10.0], [10.25, 10.0]];
    let expected = [&start[..], &[inner, a], &arc, &[inner, e], &end].concat();
    assert_near(&right.positions, &expected);
    assert_eq!(right.indices, strip(18, &[3, 4, 6, 8, 10, 13]));

    let left = line(&LEFT_TURN, &joined(0.5, LineJoin::Round));
    let mirrored = |points: &[[f32; 2]]| -> Vec<_> {
        let pairs = points.as_chunks::<2>().0.iter();
        pairs
            .flat_map(|[a, b]| [[b[0], -b[1]], [a[0], -a[1]]])
            .collect()
    };
    assert_near(&left.positions, &mirrored(&expected));
}

/// The angles of round joins and caps depend on the quadrant, but not the triangles.
#[test]
fn lines_look_the_same_in_every_direction() {
    let turned = |[x, y]: [f32; 2], turns: usize| match turns {
        0 => [x, y],
        1 => [-y, x],
        2 => [-x, -y],
        _ => [y, -x],
    };
    for points in [
        &RIGHT_TURN[..],
        &LEFT_TURN,
        &[[0.0, 0.0], [10.0, 0.0], [0.0, 3.0]],
        &[[0.0, 0.0], [10.0, 0.0], [0.0, -3.0]],
        &[[0.0, 0.0], [10.0, 0.0], [0.0, 0.0]],
    ] {
        for join in [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel] {
            for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
                let style = StrokeStyle {
                    cap,
                    ..joined(3.0, join)
                };
                let expected = line(points, &style);
                for turns in 1..4 {
                    let turned_points: Vec<_> =
                        points.iter().map(|point| turned(*point, turns)).collect();
                    let actual = line(&turned_points, &style);
                    let expected_positions = expected.positions.iter();
                    let expected_positions: Vec<_> = expected_positions
                        .map(|point| turned(*point, turns))
                        .collect();
                    assert_near(&actual.positions, &expected_positions);
                    assert!((actual.area() - expected.area()).abs() < 1.0e-3);
                }
            }
        }
    }
}

#[test]
fn miter_joins_of_sharp_corners_are_a_spike_up_to_the_limit() {
    let long = StrokeStyle {
        miter_limit: 20.0,
        ..joined(4.0, LineJoin::Miter)
    };
    let points = [[0.0, 0.0], [10.0, 0.0], [0.0, 2.0]];
    let start = [[0.0, 2.0], [0.0, -2.0], [10.0, 2.0], [10.0, -2.0]];
    let end = [
        [9.608, -1.961],
        [10.392, 1.961],
        [-0.392, 0.039],
        [0.392, 3.961],
    ];
    let spike = line(&points, &long);
    assert_near(
        &spike.positions,
        &[&start[..], &[[30.198, -2.0]; 2], &end].concat(),
    );
    assert_eq!(spike.indices, strip(10, &[3, 4]));
    let short = line(&points, &joined(4.0, LineJoin::Miter));
    assert_near(&short.positions, &[&start[..], &end].concat());
    assert_eq!(short.indices, strip(8, &[]));

    let other_side = line(&[[0.0, 0.0], [10.0, 0.0], [0.0, -2.0]], &long);
    assert_near(&other_side.positions[4..6], &[[30.198, 2.0]; 2]);
}

/// The inner corner is used as long as it is not further away than the end of the shorter segment, plus the width.
#[test]
fn short_segments_have_no_inner_corner() {
    let points = |length| [[0.0, 0.0], [length, 0.0], [length, 10.0]];
    let with_corner = line(&points(2.5), &joined(4.0, LineJoin::Miter));
    assert_near(
        &with_corner.positions,
        &[
            [0.0, 2.0],
            [0.0, -2.0],
            [0.5, 2.0],
            [4.5, -2.0],
            [0.5, 10.0],
            [4.5, 10.0],
        ],
    );
    let style = StrokeStyle {
        alignment: 0.25,
        ..joined(4.0, LineJoin::Miter)
    };
    let without = line(&points(2.0), &style);
    assert_near(
        &without.positions,
        &[
            [0.0, 1.0],
            [0.0, -3.0],
            [2.0, 1.0],
            [2.0, -3.0],
            [5.0, -3.0],
            [5.0, -3.0],
            [1.0, 0.0],
            [5.0, 0.0],
            [1.0, 10.0],
            [5.0, 10.0],
        ],
    );
}

#[test]
fn slight_turns_have_a_join_and_straight_lines_have_none() {
    let turned = line(
        &[[0.0, 0.0], [100.0, 0.0], [200.0, 5.0]],
        &joined(10.0, LineJoin::Miter),
    );
    assert_near(&turned.positions[2..4], &[[99.875, 5.0], [100.125, -5.0]]);
    let straight = line(
        &[[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]],
        &joined(10.0, LineJoin::Round),
    );
    assert_near(&straight.positions[2..4], &[[100.0, 5.0], [100.0, -5.0]]);
    assert_eq!(straight.positions.len(), 6);
}

#[test]
fn round_joins_go_around_the_end_where_a_line_turns_back() {
    let points = [[0.0, 0.0], [10.0, 0.0], [0.0, 0.0]];
    let round = line(&points, &joined(0.5, LineJoin::Round));
    let center = [10.0, 0.0];
    let arc = [
        [10.0, 0.25],
        [10.096, 0.231],
        [10.177, 0.177],
        [10.231, 0.096],
        [10.25, 0.0],
        [10.231, -0.096],
        [10.177, -0.177],
        [10.096, -0.231],
        [10.0, -0.25],
    ];
    let start = [[0.0, 0.25], [0.0, -0.25], [10.0, 0.25], [10.0, -0.25]];
    let arc: Vec<_> = arc.iter().flat_map(|point| [*point, center]).collect();
    let end = [[10.0, -0.25], [10.0, 0.25], [0.0, -0.25], [0.0, 0.25]];
    assert_near(&round.positions, &[&start[..], &arc, &end].concat());
    let miter = line(&points, &joined(0.5, LineJoin::Miter));
    assert_near(&miter.positions, &[&start[..], &end].concat());
}

#[test]
fn square_caps_are_longer_by_half_the_width() {
    let style = StrokeStyle {
        cap: LineCap::Square,
        alignment: 0.25,
        ..StrokeStyle::new(4.0, "red")
    };
    let part = line(&[[0.0, 0.0], [10.0, 0.0]], &style);
    let expected = [-2.0, 0.0, 10.0, 12.0].map(|x| [[x, 3.0], [x, -1.0]]);
    assert_near(&part.positions, expected.as_flattened());
    assert_eq!(part.indices, strip(8, &[]));
}

#[test]
fn thin_lines_have_triangles() {
    let part = line(&[[0.0, 0.0], [1.0, 0.0]], &StrokeStyle::new(0.1, "red"));
    assert_eq!(part.indices, strip(4, &[]));
    assert!((part.area() - 0.1).abs() < 1.0e-6);
}

/// The direction of the points must not decide which side is the outside.
#[test]
fn aligned_strokes_are_on_the_same_side_for_both_directions() {
    let clockwise = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0];
    let others = [0.0, 0.0, 0.0, 10.0, 10.0, 10.0, 10.0, 0.0];
    let outline = |points: [f32; 8], alignment| {
        part(|context| {
            context.poly(points, true).stroke(StrokeStyle {
                alignment,
                ..StrokeStyle::new(2.0, "red")
            });
        })
    };
    let square = |low: f32, high: f32| [[low, low], [high, low], [high, high], [low, high]];
    for (alignment, low, high) in [(0.0, -2.0, 0.0), (0.25, -1.5, 0.5), (1.0, 0.0, 2.0)] {
        let [outer, inner] = [low, high].map(|low| square(low, 10.0 - low));
        // The line starts and ends in the middle of the last edge.
        let start = [[high, 5.0], [low, 5.0]];
        let corners: Vec<_> = inner.iter().zip(outer).flat_map(|(a, b)| [*a, b]).collect();
        let part = outline(clockwise, alignment);
        assert_near(&part.positions, &[&start[..], &corners, &start].concat());
        assert_eq!(part.indices, strip(12, &[]));

        let [outer, inner] = [outer, inner].map(|[a, b, c, d]| [a, d, c, b]);
        let start = [[5.0, low], [5.0, high]];
        let corners: Vec<_> = outer.iter().zip(inner).flat_map(|(a, b)| [*a, b]).collect();
        let part = outline(others, alignment);
        assert_near(&part.positions, &[&start[..], &corners, &start].concat());
    }
}

#[test]
fn a_point_that_closes_a_line_again_changes_nothing() {
    let stroked = |points: &[f32]| {
        part(|context| {
            context
                .poly(points, true)
                .stroke(StrokeStyle::new(2.0, "red"));
        })
    };
    let expected = [
        [5.707, 4.293],
        [4.293, 5.707],
        [2.414, 1.0],
        [-2.414, -1.0],
        [9.0, 1.0],
        [11.0, -1.0],
        [9.0, 7.586],
        [11.0, 12.414],
        [5.707, 4.293],
        [4.293, 5.707],
    ];
    let points = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 0.0];
    for points in [&points[..6], &points] {
        assert_near(&stroked(points).positions, &expected);
    }
}

#[test]
fn pixel_lines_are_closed_if_their_ends_meet() {
    let style = StrokeStyle {
        pixel_line: true,
        ..StrokeStyle::default()
    };
    let open = line(&RIGHT_TURN, &style);
    assert_eq!(open.topology, Topology::LineList);
    assert_eq!(open.positions, RIGHT_TURN);
    assert_eq!(open.indices, [0, 1, 1, 2]);
    let near = [&RIGHT_TURN[..], &[[0.0, 0.000_05]]].concat();
    assert_eq!(line(&near, &style).indices, [0, 1, 1, 2, 2, 3, 3, 0]);
    let closed = part(|context| {
        context.poly(RIGHT_TURN.as_flattened(), true).stroke(style);
    });
    assert_eq!(closed.indices, [0, 1, 1, 2, 2, 0]);
}

#[test]
fn curved_shapes_are_fans_that_cover_them() {
    let circle = |radius| {
        part(|context| {
            context.circle(0.0, 0.0, radius).fill("red");
        })
    };
    let small = circle(0.5);
    // A center and 12 points, whose polygon has the area 3 * radius²
    assert_eq!(small.positions.len(), 13);
    assert_eq!(small.indices.len(), 36);
    assert!((small.area() - 0.75).abs() < 1.0e-6);
    assert_eq!(circle(2.0).positions.len(), 21);

    let rect = part(|context| {
        context.round_rect(0.0, 0.0, 10.0, 6.0, 1.0).fill("red");
    });
    assert_eq!(rect.positions.len(), 21);
    // The corners are quarters of a polygon with 16 corners.
    let corners = 8.0 * std::f32::consts::FRAC_PI_8.sin();
    assert!((rect.area() - (60.0 - 4.0 + corners)).abs() < 1.0e-4);
}

#[test]
fn only_the_last_shape_of_a_fill_gets_a_hole() {
    let context = GraphicsContext::new();
    for x in [0.0, 20.0, 40.0] {
        context.rect(x, 0.0, 10.0, 10.0);
    }
    context.fill("red").rect(42.0, 2.0, 2.0, 2.0).cut();
    let parts = parts(&context);
    let counts: Vec<_> = parts.iter().map(|part| part.positions.len()).collect();
    assert_eq!(counts, [4, 4, 8]);
    let areas = [0, 1, 2].map(|index: usize| parts[index].area());
    assert_near(&[areas], &[[100.0, 100.0, 96.0]]);
}

/// As upstream
#[test]
fn a_hole_of_a_stroke_is_drawn_as_a_line_of_its_own() {
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).stroke("red");
    context.rect(20.0, 20.0, 2.0, 2.0).cut();
    let parts = parts(&context);
    assert_eq!(parts.len(), 2);
    assert_near(&parts[0].positions[..2], &[[20.5, 21.0], [19.5, 21.0]]);
    assert_near(&parts[1].positions[..2], &[[0.5, 5.0], [-0.5, 5.0]]);
}

/// As upstream
#[test]
fn a_transform_also_changes_the_texture_of_the_shapes_after_it() {
    let mut path = GraphicsPath::new();
    path.rect(0.0, 0.0, 10.0, 10.0);
    path.transform(&Matrix::new(2.0, 0.0, 0.0, 2.0, 4.0, 6.0));
    path.rect(0.0, 0.0, 10.0, 10.0);
    let matrix = Matrix::new(0.1, 0.0, 0.0, 0.1, 0.0, 0.0);
    let mesh = build_geometry_from_path(&path, Some(&matrix));
    let [first, second] = [[4.0, 6.0, 24.0, 26.0], [0.0, 0.0, 10.0, 10.0]].map(corners);
    assert_near(&mesh.positions, &[first, second].concat());
    let [first, second] = [[0.0, 0.0, 1.0, 1.0], [-0.2, -0.3, 0.3, 0.2]].map(corners);
    assert_near(&mesh.uvs, &[first, second].concat());
    assert_eq!(mesh.indices, [0, 1, 2, 1, 3, 2, 4, 5, 6, 5, 7, 6]);
}

/// Of a rectangle, in the order of its vertices
fn corners([left, top, right, bottom]: [f32; 4]) -> [[f32; 2]; 4] {
    [[left, top], [right, top], [left, bottom], [right, bottom]]
}

#[test]
fn textures_can_be_a_rotated_part_of_their_source() {
    let mut library = TextureLibrary::default();
    let pixels = vec![0; 128 * 64 * 4];
    let source = library
        .create(TextureDescriptor::new(128, 64), pixels)
        .unwrap();
    let mut uvs = |frame: TextureFrame, space| {
        let context = GraphicsContext::new();
        let paint = Paint::Texture {
            texture: Texture::new(source, frame),
            matrix: None,
            space,
        };
        context.rect(0.0, 0.0, 48.0, 20.0).fill(FillStyle {
            paint,
            ..FillStyle::default()
        });
        parts_in(&context, false, &mut library).remove(0).uvs
    };
    let straight = TextureFrame {
        frame: Some(Rectangle::new(8.0, 4.0, 20.0, 40.0)),
        ..TextureFrame::default()
    };
    let rotated = TextureFrame {
        frame: Some(Rectangle::new(8.0, 4.0, 20.0, 48.0)),
        orig: Some(Rectangle::new(0.0, 0.0, 48.0, 20.0)),
        rotate: GroupD8::from_index(2).unwrap(),
        ..TextureFrame::default()
    };
    assert_near(
        &uvs(straight, TextureSpace::Global),
        &corners([8.0 / 128.0, 4.0 / 64.0, 56.0 / 128.0, 24.0 / 64.0]),
    );
    // To the right in the texture is down in the source.
    let [left, right, top, bottom] = [8.0 / 128.0, 28.0 / 128.0, 4.0 / 64.0, 52.0 / 64.0];
    assert_near(
        &uvs(rotated, TextureSpace::Global),
        &[[right, top], [right, bottom], [left, top], [left, bottom]],
    );
    assert_near(
        &uvs(rotated, TextureSpace::Local),
        &corners([0.0, 0.0, 1.0, 1.0]),
    );
}

#[test]
fn textures_that_fill_shapes_repeat_unless_they_are_mirrored() {
    let mut library = TextureLibrary::default();
    for (wrap, expected) in [
        (WrapMode::ClampToEdge, WrapMode::Repeat),
        (WrapMode::MirrorRepeat, WrapMode::MirrorRepeat),
    ] {
        let texture = new_texture(&mut library, 4, 4);
        let get_style = |library: &TextureLibrary| {
            let source = library.get(texture.source()).unwrap();
            source.descriptor().style
        };
        let mut style = get_style(&library);
        style.wrap = [wrap; 3];
        library.set_style(texture.source(), style).unwrap();
        let context = GraphicsContext::new();
        context.rect(0.0, 0.0, 4.0, 4.0).fill(&texture);
        parts_in(&context, false, &mut library);
        assert_eq!(get_style(&library).wrap, [expected; 3]);
    }
}

/// They start a run of their own, which is removed again.
#[test]
fn shapes_without_triangles_do_not_change_the_next_ones() {
    let mut library = TextureLibrary::default();
    let texture = new_texture(&mut library, 4, 4);
    let context = GraphicsContext::new();
    context.rect(0.0, 0.0, 10.0, 10.0).fill("red");
    context.move_to(0.0, 0.0).line_to(5.0, 5.0).fill(&texture);
    context.rect(20.0, 0.0, 10.0, 10.0).fill("red");
    for is_smooth in [false, true] {
        let parts = parts_in(&context, is_smooth, &mut library);
        let last = parts.last().unwrap();
        assert!((last.area() - 100.0).abs() < 1.0e-3 || is_smooth);
        assert!(last.positions.iter().all(|[x, _]| *x >= 20.0));
        let largest = last.indices.iter().max().copied();
        assert_eq!(largest, Some(last.positions.len() as u32 - 1));
        assert_eq!(last.indices.iter().min(), Some(&0));
    }
}

/// Position, extra numbers up to the joint
type SmoothVertex = [f32; 10];

fn smooth_vertices(part: &Part) -> Vec<SmoothVertex> {
    let vertices = part.positions.iter().zip(&part.extras);
    let vertices = vertices.map(|([x, y], extras)| {
        let mut vertex = [*x, *y, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        vertex[2..].copy_from_slice(&extras[..8]);
        vertex
    });
    vertices.collect()
}

/// The three vertices of a triangle in a smooth fill. `first` is the number of its first corner.
fn smooth_triangle(
    [previous, position, end]: [[f32; 2]; 3],
    directions: [[f32; 2]; 3],
    joints: [f32; 3],
) -> [SmoothVertex; 3] {
    [0, 1, 2].map(|index| {
        let points = [position, previous, end, directions[index]];
        let mut vertex = [0.0; 10];
        vertex[..8].copy_from_slice(points.as_flattened());
        vertex[9] = joints[index];
        vertex
    })
}

/// The strip along an edge, which begins at the second point and has these directions at its ends
fn smooth_edge(points: [[f32; 2]; 3], [start, end]: [[f32; 2]; 2]) -> [SmoothVertex; 6] {
    let [outer_start, outer_end] = [start, end].map(|[x, y]| [-x, -y]);
    let first = [start, end, outer_end];
    let second = [start, outer_end, outer_start];
    let first = smooth_triangle(points, first, [417.0, 418.0, 418.0]);
    let second = smooth_triangle(points, second, [417.0, 418.0, 417.0]);
    [
        first[0], first[1], first[2], second[0], second[1], second[2],
    ]
}

#[test]
fn smooth_fills_have_a_strip_along_every_edge() {
    const INNER: [f32; 3] = [384.0, 385.0, 386.0];
    let (a, b, c, d) = ([0.0, 0.0], [10.0, 0.0], [2.0, 2.0], [0.0, 10.0]);
    // Where each corner goes when the edges move inside by one pixel, but no further than three pixels
    let to_inside = |point| {
        if point == a {
            [1.0, 1.0]
        } else if point == b {
            [-2.978, 0.367]
        } else if point == c {
            [-0.825, -0.825]
        } else {
            [0.367, -2.978]
        }
    };
    let edge = |other, start, end| {
        let directions = [to_inside(start), to_inside(end)];
        smooth_edge([other, start, end], directions).to_vec()
    };
    let inner = |corners: [_; 3]| smooth_triangle(corners, corners.map(to_inside), INNER);
    let expected = [
        inner([c, d, a]).to_vec(),
        inner([a, b, c]).to_vec(),
        edge(c, a, b),
        edge(a, b, c),
        edge(a, c, d),
        edge(c, d, a),
    ]
    .concat();
    for points in [[a, b, c, d], [d, c, b, a]] {
        let part = smooth(|context| {
            context.poly(points.as_flattened(), true).fill("red");
        });
        assert_near(&smooth_vertices(&part), &expected);
        assert_eq!(part.indices, (0..30).collect::<Vec<_>>());
    }
}

/// Fills for which the first triangle covers what is outside of some edges
#[test]
fn smooth_fills_can_cross_themselves() {
    // Points, the corners of the only triangle with their directions, and which of them the two outer edges connect.
    let cases = [
        (
            [0.0, 0.0, 10.0, 10.0, 10.0, 0.0, 0.0, 14.0],
            [[10.0, 0.0], [0.0, 14.0], [0.0, 0.0]],
            [[-0.814, -0.581], [0.916, -2.857], [1.0, 0.0]],
            [[2, 0, 1], [0, 1, 2]],
        ),
        (
            [5.0, 2.0, 3.0, 3.0, 3.0, 0.0, 0.0, 0.0],
            [[0.0, 0.0], [5.0, 2.0], [3.0, 3.0]],
            [[-0.371, 0.928], [-2.439, 0.101], [-0.447, -0.894]],
            [[0, 2, 1], [2, 1, 0]],
        ),
    ];
    for (points, corners, directions, edges) in cases {
        let part = smooth(|context| {
            context.poly(points, true).fill("red");
        });
        let mut expected = smooth_triangle(corners, directions, [384.0, 385.0, 386.0]).to_vec();
        for edge in edges {
            let [_, start, end] = edge.map(|index| directions[index]);
            expected.extend(smooth_edge(edge.map(|index| corners[index]), [start, end]));
        }
        assert_near(&smooth_vertices(&part), &expected);
    }
}

/// Only here, holes follow their transform. As upstream, they do not in [`Graphics`](crate::graphics::Graphics).
#[test]
fn holes_of_smooth_fills_are_transformed() {
    let draw = |context: &GraphicsContext| {
        context.rect(0.0, 0.0, 30.0, 30.0).fill("red");
        context.translate(10.0, 12.0);
        context.rect(0.0, 0.0, 10.0, 10.0).cut();
    };
    let part = smooth(draw);
    assert_eq!(part.positions.len(), 72);
    let hole = [[10.0, 12.0], [20.0, 12.0], [20.0, 22.0], [10.0, 22.0]];
    let square = [[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]];
    let mut is_known = part.positions.iter();
    assert!(is_known.all(|point| hole.contains(point) || square.contains(point)));
    assert!(hole.iter().all(|point| part.positions.contains(point)));
    // The strip along the lower edge of the hole leads into the hole and away from it.
    let along_hole = |vertex: &&SmoothVertex| vertex[..6] == [20.0, 22.0, 30.0, 30.0, 10.0, 22.0];
    let vertices = smooth_vertices(&part);
    let found: Vec<_> = vertices.iter().filter(along_hole).collect();
    assert!(
        found
            .iter()
            .all(|vertex| vertex[6].abs() == 1.0 && vertex[7].abs() == 1.0)
    );

    let positions = self::part(draw).positions;
    assert_near(
        &positions[4..],
        &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
    );
}

#[test]
fn smooth_lines_have_several_vertices_at_every_point() {
    let points = [[0.0, 0.0], [10.0, 0.0], [10.0, 20.0]];
    let stroked = |style: StrokeStyle| {
        smooth(|context| {
            context.move_to(0.0, 0.0).line_to(10.0, 0.0);
            context.line_to(10.0, 20.0).stroke(style);
        })
    };
    let [a, b, c] = points;
    // Position, position before, end, position after, distance from the start
    let vertices = |count: usize, points: [[f32; 2]; 4], travel: f32, joint: f32| -> Vec<_> {
        let vertex = |corner: usize| {
            let mut vertex = [0.0; 10];
            vertex[..8].copy_from_slice(points.as_flattened());
            vertex[8..].copy_from_slice(&[travel, joint + corner as f32]);
            vertex
        };
        (0..count).map(vertex).collect()
    };
    let round = stroked(StrokeStyle {
        cap: LineCap::Round,
        ..StrokeStyle::new(4.0, "red")
    });
    let expected = [
        vertices(4, [b, a, a, b], -10.0, 1536.0),
        vertices(9, [a, b, b, c], 0.0, 128.0),
        vertices(9, [b, a, c, b], 10.0, 320.0),
    ];
    assert_near(&smooth_vertices(&round), &expected.concat());

    let butt = stroked(StrokeStyle::new(4.0, "red"));
    let expected = [
        vertices(9, [a, b, b, c], 0.0, 640.0),
        vertices(4, [b, a, c, b], 10.0, 256.0),
    ];
    assert_near(&smooth_vertices(&butt), &expected.concat());
    let quad = [0, 1, 2, 0, 2, 3];
    let fan = [4, 5, 6, 4, 6, 7, 4, 7, 8];
    let last = quad.map(|index| index + 9);
    assert_eq!(butt.indices, [&quad[..], &fan, &last].concat());

    // Width, and 1 if it scales plus the alignment
    let is_like = |part: &Part, expected: [f32; 2]| {
        let mut extras = part.extras.iter();
        extras.all(|extras| extras[8..10] == expected)
    };
    assert!(is_like(&butt, [4.0, 1.5]));
    let pixel_line = stroked(StrokeStyle {
        pixel_line: true,
        ..StrokeStyle::new(4.0, "red")
    });
    assert!(is_like(&pixel_line, [4.0, 0.5]));
}

// Ported from PixiJS v8.24.0 src/scene/graphics/shared/__tests__/GraphicsContextSystem.test.ts (MIT, see
// THIRD_PARTY_NOTICES.md).

/// The number of batches and vertices
fn batch_counts(context: &GraphicsContext) -> [usize; 2] {
    let parts = parts(context);
    [
        parts.len(),
        parts.iter().map(|part| part.positions.len()).sum(),
    ]
}

#[test]
fn shapes_are_divided_into_batches() {
    let context = GraphicsContext::new();
    assert_eq!(batch_counts(&context), [0, 0]);
    context
        .rect(0.0, 0.0, 50.0, 50.0)
        .rect(70.0, 70.0, 10.0, 10.0);
    context.fill("white");
    assert_eq!(batch_counts(&context), [2, 8]);
    context.clear();
    assert_eq!(batch_counts(&context), [0, 0]);

    let batches = |context: &GraphicsContext| batch_counts(context.fill("white"))[0];
    assert_eq!(batches(context.circle(30.0, 30.0, 3.0)), 1);
    assert_eq!(batches(context.round_rect(0.0, 0.0, 30.0, 30.0, 5.0)), 2);
    assert_eq!(batches(context.round_rect(0.0, 0.0, 30.0, 30.0, 0.0)), 3);
    assert_eq!(
        batches(context.round_rect(50.0, 10.0, 30.0, 30.0, -100.0)),
        4
    );
    assert_eq!(batches(context.ellipse(90.0, 90.0, 12.0, 15.0)), 5);
}

#[test]
fn shapes_without_a_size_are_skipped() {
    let context = GraphicsContext::new();
    context
        .rect(0.0, 0.0, 50.0, 50.0)
        .rect(100.0, 20.0, 0.0, 15.0);
    context
        .rect(4.0, 4.0, 10.0, -2.0)
        .rect(70.0, 70.0, 10.0, 10.0);
    let counts = |context: &GraphicsContext| batch_counts(context.fill("white"));
    assert_eq!(counts(&context), [2, 8]);
    assert_eq!(counts(context.circle(30.0, 30.0, 0.0)), [2, 8]);
    assert_eq!(counts(context.circle(130.0, 130.0, -2.0)), [2, 8]);
    assert_eq!(counts(context.ellipse(90.0, 90.0, 0.0, 15.0)), [2, 8]);
    assert_eq!(counts(context.ellipse(90.0, 90.0, 12.0, -15.0)), [2, 8]);
}

//! Refuses documents that would end the whole application, which resvg does not prevent: for large patterns
//! there may not be enough memory, and shapes that are much larger than the picture can make tiny-skia panic
//! while it cleans up after a panic.

use std::f32::consts::SQRT_2;

use resvg::tiny_skia::{PathSegment, Point, Rect, Transform};
use resvg::usvg::filtra_types::Primitive;
use resvg::usvg::{Group, ImageKind, LineCap, LineJoin, Node, Paint, Path, Pattern, Tree};

use crate::assets::{AssetError, AssetLimits};

/// How far straight lines may be from the picture. From 2^29 pixels on they do not fit into the numbers of
/// tiny-skia.
const MAX_LINE: f32 = 1e8;
/// How far curves may be from the picture if they reach into it. Where tiny-skia cuts them off it loses
/// precision, which was seen to go wrong from about 30,000 pixels on.
const MAX_CURVE: f32 = 2e4;

/// `width` and `height` are those of the picture that `tree` is drawn to with `transform`.
pub fn check(
    tree: &Tree,
    transform: Transform,
    (width, height): (u32, u32),
    limits: AssetLimits,
) -> Result<(), AssetError> {
    match View::new(transform, width as f32, height as f32) {
        Some(view) => check_group(tree.root(), view, limits),
        None => Ok(()),
    }
}

/// Where something is drawn.
#[derive(Clone, Copy)]
struct View {
    transform: Transform,
    visible: Rect,
}

impl View {
    /// resvg also draws what is up to twice the size around the picture, because filters may move it.
    fn new(transform: Transform, width: f32, height: f32) -> Option<Self> {
        Some(Self {
            transform,
            visible: Rect::from_xywh(-2.0 * width, -2.0 * height, 5.0 * width, 5.0 * height)?,
        })
    }

    fn moved(self, transform: Transform) -> Self {
        Self {
            transform: self.transform.pre_concat(transform),
            ..self
        }
    }

    /// Filters are drawn without rotation, see `render_group` of resvg. It draws nothing for `None`.
    fn upright(self) -> Option<Self> {
        let Transform { sx, ky, kx, sy, .. } = self.transform;
        let (x, y) = (sx.hypot(ky), kx.hypot(sy));
        let rotation = Transform::from_row(sx / x, ky / x, kx / y, sy / y, 0.0, 0.0);
        let back = rotation.invert()?;
        Some(Self {
            transform: back.pre_concat(self.transform),
            visible: self.visible.transform(back)?,
        })
    }

    fn map(self, mut point: Point) -> Point {
        self.transform.map_point(&mut point);
        point
    }

    fn check_line(self, end: Point, radius: f32) -> Result<(), AssetError> {
        // Also refuses what is not a number.
        if end.x.abs().max(end.y.abs()) + radius <= MAX_LINE {
            Ok(())
        } else {
            Err(too_large())
        }
    }

    fn check_corners(self, bounds: Rect) -> Result<(), AssetError> {
        for x in [bounds.left(), bounds.right()] {
            for y in [bounds.top(), bounds.bottom()] {
                self.check_line(self.map(Point::from_xy(x, y)), 0.0)?;
            }
        }
        Ok(())
    }

    fn check_curve(self, points: &[Point], radius: f32) -> Result<(), AssetError> {
        let bounds = Rect::from_points(points)
            .and_then(|bounds| bounds.outset(radius, radius))
            .ok_or_else(too_large)?;
        let edges = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()];
        let is_near = edges.iter().all(|edge| edge.abs() <= MAX_CURVE);
        if is_near || bounds.intersect(&self.visible).is_none() {
            Ok(())
        } else {
            Err(too_large())
        }
    }
}

fn too_large() -> AssetError {
    AssetError::invalid("SVG file", "a shape is much larger than the picture")
}

fn check_group(group: &Group, view: View, limits: AssetLimits) -> Result<(), AssetError> {
    for node in group.children() {
        match node {
            Node::Group(group) => {
                let mut view = view.moved(group.transform());
                if !group.filters().is_empty() {
                    let Some(upright) = view.upright() else {
                        continue;
                    };
                    view = upright;
                    check_layer(group, view, limits)?;
                }
                check_effects(group, view, limits)?;
                check_group(group, view, limits)?;
            }
            Node::Path(path) if path.is_visible() => {
                check_path(path, view)?;
                for pattern in patterns(path) {
                    check_pattern(pattern, view.transform, limits)?;
                }
            }
            Node::Path(_) => {}
            Node::Text(text) => check_group(text.flattened(), view, limits)?,
            Node::Image(image) => {
                view.check_corners(image.bounding_box())?;
                if let ImageKind::SVG(tree) = image.kind() {
                    check_group(tree.root(), view, limits)?;
                }
            }
        }
    }
    Ok(())
}

/// Filters need images for all that they change, also around the picture.
fn check_layer(group: &Group, view: View, limits: AssetLimits) -> Result<(), AssetError> {
    let bounds = group.layer_bounding_box();
    let bounds = bounds.and_then(|bounds| bounds.transform(view.transform));
    let bounds = bounds.and_then(|bounds| bounds.to_rect().intersect(&view.visible));
    match bounds {
        Some(bounds) => {
            limits.check_image(bounds.width().ceil() as u32, bounds.height().ceil() as u32)
        }
        None => Ok(()),
    }
}

/// What a group is cut out with, and the pictures in its filters.
fn check_effects(group: &Group, view: View, limits: AssetLimits) -> Result<(), AssetError> {
    let mut clip_path = group.clip_path();
    while let Some(next) = clip_path {
        check_group(next.root(), view.moved(next.transform()), limits)?;
        clip_path = next.clip_path();
    }
    let mut mask = group.mask();
    while let Some(next) = mask {
        view.check_corners(next.rect().to_rect())?;
        check_group(next.root(), view, limits)?;
        mask = next.mask();
    }
    for filter in group.filters() {
        for (node, region) in filter.nodes().iter().zip(filter.subregions()) {
            if let Primitive::Image(image) = &node.primitive {
                let offset = Transform::from_translate(region.x, region.y);
                check_group(image, view.moved(offset), limits)?;
            }
        }
    }
    Ok(())
}

fn check_path(path: &Path, view: View) -> Result<(), AssetError> {
    let (mut radius, mut corner, mut is_round) = (0.0, 0.0, false);
    if let Some(stroke) = path.stroke() {
        let (x, y) = view.transform.get_scale();
        radius = stroke.width().get() / 2.0 * x.hypot(y);
        let tip = match stroke.linejoin() {
            LineJoin::Miter => stroke.miterlimit().get(),
            // tiny-skia divides by the sine of an angle, which can be as small as 1 / 4096.
            LineJoin::MiterClip => (stroke.miterlimit().get() + 1.0) * 4096.0,
            LineJoin::Round | LineJoin::Bevel => 1.0,
        };
        corner = radius * tip.max(SQRT_2);
        is_round = stroke.linejoin() == LineJoin::Round || stroke.linecap() == LineCap::Round;
    }
    let mut start = Point::zero();
    for segment in path.data().segments() {
        let (points, is_curve) = match segment {
            PathSegment::MoveTo(end) | PathSegment::LineTo(end) => ([end; 3], false),
            PathSegment::QuadTo(control, end) => ([control, end, end], true),
            PathSegment::CubicTo(first, second, end) => ([first, second, end], true),
            PathSegment::Close => continue,
        };
        let [first, second, end] = points.map(|point| view.map(point));
        for point in [first, second, end] {
            view.check_line(point, corner)?;
        }
        if is_curve {
            view.check_curve(&[start, first, second, end], radius)?;
        }
        if is_round {
            view.check_curve(&[end], radius)?;
        }
        start = end;
    }
    Ok(())
}

fn patterns(path: &Path) -> impl Iterator<Item = &Pattern> {
    let fill = path.fill().map(|fill| fill.paint());
    let stroke = path.stroke().map(|stroke| stroke.paint());
    fill.into_iter()
        .chain(stroke)
        .filter_map(|paint| match paint {
            Paint::Pattern(pattern) => Some(&**pattern),
            _ => None,
        })
}

/// resvg draws a pattern into an image first, however little of it is seen.
fn check_pattern(
    pattern: &Pattern,
    transform: Transform,
    limits: AssetLimits,
) -> Result<(), AssetError> {
    // As in `render_pattern_pixmap` of resvg.
    let (x, y) = transform.pre_concat(pattern.transform()).get_scale();
    let (width, height) = (pattern.rect().width() * x, pattern.rect().height() * y);
    limits.check_image(
        width.round().max(1.0) as u32,
        height.round().max(1.0) as u32,
    )?;
    match View::new(Transform::from_scale(x, y), width, height) {
        Some(view) => check_group(pattern.root(), view, limits),
        None => Ok(()),
    }
}

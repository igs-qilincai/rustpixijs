//! Smooth coverage for a circle drawn into its own texture. At small sizes, sampling
//! the cubic approximation can leave visible steps, especially in a stroked edge.

use resvg::tiny_skia::{Pixmap, Point, Transform};
use resvg::usvg::roxmltree::Document;
use resvg::usvg::{Node, Paint, PaintOrder, Tree};

/// usvg converts a circle to a path. Check its identity before using the bounds as
/// a diameter. Geometry, colors and transforms all come from the resolved tree.
pub(super) fn is_single_circle(document: &Document<'_>) -> bool {
    let mut element = document.root_element();
    while let Some(child) = element.first_element_child() {
        if child.next_sibling_element().is_some() {
            return false;
        }
        match child.tag_name().name() {
            "circle" => return child.first_element_child().is_none(),
            "g" => element = child,
            _ => return false,
        }
    }
    false
}

#[derive(Default)]
struct Ink {
    rgb: [f32; 3],
    opacity: f32,
}

impl Ink {
    fn solid(paint: &Paint, opacity: f32) -> Option<Self> {
        let Paint::Color(color) = paint else {
            return None;
        };
        Some(Self {
            rgb: [color.red, color.green, color.blue].map(f32::from),
            opacity,
        })
    }
}

pub(super) struct Circle {
    center: Point,
    radius: f32,
    half_width: f32,
    fill: Ink,
    stroke: Ink,
    order: PaintOrder,
}

impl Circle {
    /// Only handle a single shape with plain source-over blending. Leave the
    /// entire picture to resvg if it needs any other operation.
    pub(super) fn from_tree(tree: &Tree, scale: Transform) -> Option<Self> {
        let mut group = tree.root();
        let path = loop {
            if group.should_isolate() {
                return None;
            }
            match group.children() {
                [Node::Group(inner)] => group = inner,
                [Node::Path(path)] => break path,
                _ => return None,
            }
        };
        if !path.is_visible() || !path.rendering_mode().use_shape_antialiasing() {
            return None;
        }
        let transform = scale.pre_concat(path.abs_transform());
        let Transform { sx, sy, kx, ky, .. } = transform;
        // Uniform scaling and a rotation, possibly reflected.
        if !transform.is_valid() || !((sx == sy && kx == -ky) || (sx == -sy && kx == ky)) {
            return None;
        }
        let size = sx.hypot(ky);
        let bounds = path.bounding_box()?;
        let mut center = Point::from_xy(
            bounds.x() + bounds.width() * 0.5,
            bounds.y() + bounds.height() * 0.5,
        );
        let offset = center.x.abs().max(center.y.abs()) * size;
        transform.map_point(&mut center);
        let radius = bounds.width() * 0.5 * size;
        let fill = match path.fill() {
            Some(f) => Ink::solid(f.paint(), f.opacity().get())?,
            None => Ink::default(),
        };
        let (stroke, half_width) = match path.stroke() {
            Some(s) if s.dasharray().is_none() => (
                Ink::solid(s.paint(), s.opacity().get())?,
                s.width().get() * 0.5 * size,
            ),
            Some(_) => return None,
            None => (Ink::default(), 0.0),
        };
        // Keep subpixel disks and holes on the area sampler. At the other
        // extreme, one rounding step must stay below one alpha level.
        let extent = offset.max(center.x.abs()).max(center.y.abs()) + radius + half_width;
        if !center.is_finite()
            || radius - half_width < 1.0
            || !extent.is_finite()
            || extent * f32::EPSILON > 1.0 / 255.0
        {
            return None;
        }
        Some(Self {
            center,
            radius,
            half_width,
            fill,
            stroke,
            order: path.paint_order(),
        })
    }

    /// One pixel of transition about each edge. Blend in premultiplied sRGB
    /// before the usual conversion to straight RGBA for the texture loader.
    fn sample(&self, distance: f32) -> [u8; 4] {
        let edge = self.radius - distance + 0.5;
        let coverage = |v: f32| v.clamp(0.0, 1.0);
        let mut fill = self.fill.opacity * coverage(edge);
        let mut stroke = self.stroke.opacity
            * (coverage(edge + self.half_width) - coverage(edge - self.half_width));
        match self.order {
            PaintOrder::FillAndStroke => fill *= 1.0 - stroke,
            PaintOrder::StrokeAndFill => stroke *= 1.0 - fill,
        }
        let alpha = ((fill + stroke) * 255.0).round() as u8;
        let channel = |i: usize| {
            let value = self.fill.rgb[i] * fill + self.stroke.rgb[i] * stroke;
            (value.round() as u8).min(alpha)
        };
        [channel(0), channel(1), channel(2), alpha]
    }

    pub(super) fn draw(&self, pixels: &mut Pixmap) {
        let outer = self.radius + self.half_width;
        // Only the stroke and the one-pixel transition need per-pixel colors.
        let inside = self.sample(0.0);
        let inner_squared = (self.radius - self.half_width - 0.5).powi(2);
        let outer_squared = (outer + 0.5).powi(2);
        let range = |center: f32, side: u32| {
            (center - outer).floor() as u32..((center + outer).ceil() as u32).min(side)
        };
        let xs = range(self.center.x, pixels.width());
        let ys = range(self.center.y, pixels.height());
        let width = pixels.width() as usize;
        let data = pixels.data_mut();
        for y in ys {
            let dy = y as f32 + 0.5 - self.center.y;
            for x in xs.clone() {
                let dx = x as f32 + 0.5 - self.center.x;
                let squared = dx * dx + dy * dy;
                if squared >= outer_squared {
                    continue;
                }
                let color = if squared <= inner_squared {
                    inside
                } else {
                    self.sample(squared.sqrt())
                };
                let at = (y as usize * width + x as usize) * 4;
                data[at..at + 4].copy_from_slice(&color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::svg::{SvgOptions, renderer};
    use resvg::usvg::{Options, Resolvers};

    fn source(content: &str) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80">{content}</svg>"#)
    }

    fn draw(source: &str, resolution: f64) -> Vec<u8> {
        let options = SvgOptions {
            width: None,
            height: None,
            resolution,
            limits: Default::default(),
        };
        renderer::draw(source, &options).unwrap().pixels
    }

    fn pixel(bytes: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let offset = (y * width + x) * 4;
        bytes[offset..offset + 4].try_into().unwrap()
    }

    #[test]
    fn both_edges_of_a_stroke_are_smooth_at_integer_and_fractional_scales() {
        let svg = source(
            r#"<circle cx="40" cy="40" r="39" fill="white" stroke="red" stroke-width="2"/>"#,
        );
        let image = draw(&svg, 1.0);
        // At the outer edge, the alpha is about 190. PixiJS on Chrome draws
        // (207, 17, 17) here over gray (68, 68, 68). Inside it draws (255, 187, 187).
        let [r, g, b, alpha] = pixel(&image, 80, 35, 0);
        assert_eq!([r, g, b], [255, 0, 0]);
        assert!(alpha.abs_diff(190) <= 2);
        let [r, g, b, alpha] = pixel(&image, 80, 35, 2);
        assert_eq!([r, alpha], [255, 255]);
        assert!(g.abs_diff(187) <= 2 && b.abs_diff(187) <= 2);
        let image = draw(&svg, 1.0125);
        assert_eq!(image.len(), 81 * 81 * 4);
        for (x, y) in [(0, 40), (40, 0), (80, 40), (40, 80)] {
            assert_eq!(pixel(&image, 81, x, y), [255, 0, 0, 255]);
        }
        assert_eq!(pixel(&image, 81, 40, 2), [255, 249, 249, 255]);
    }

    #[test]
    fn nested_transforms_move_the_center_to_a_fractional_position() {
        let svg = source(
            r#"<g transform="translate(14.25 6.5)" fill="blue">
            <g transform="rotate(90)"><circle cx="2" cy="3" r="4"/></g>
        </g>"#,
        );
        let image = draw(&svg, 1.0);
        // Center at (11.25, 8.5), extending across a quarter of pixel (15, 8).
        assert_eq!(pixel(&image, 80, 14, 8), [0, 0, 255, 255]);
        assert_eq!(pixel(&image, 80, 15, 8), [0, 0, 255, 64]);
        assert_eq!(pixel(&image, 80, 16, 8), [0; 4]);
    }

    #[test]
    fn reflection_and_scale_preserve_the_hole_in_an_unfilled_ring() {
        let svg = source(
            r#"<circle transform="translate(7 3) scale(-2 2)" cx="2" cy="1" r="3"
                fill="none" stroke="red" stroke-width="1"/>"#,
        );
        // Center (3, 5). The left and top of the ring are outside the image.
        let image = draw(&svg, 1.0);
        assert_eq!(pixel(&image, 80, 3, 5), [0; 4]);
        assert_eq!(pixel(&image, 80, 6, 5), [0; 4]);
        assert_eq!(pixel(&image, 80, 8, 5), [255, 0, 0, 255]);
        assert_eq!(pixel(&image, 80, 10, 5), [0; 4]);
    }

    #[test]
    fn translucent_fill_and_stroke_follow_paint_order() {
        for (order, overlap) in [
            ("fill stroke", [85, 0, 171, 191]),
            ("stroke fill", [171, 0, 85, 191]),
        ] {
            let svg = source(&format!(
                r#"<circle cx="12.5" cy="8.5" r="6" fill="red"
                fill-opacity=".5" stroke="blue" stroke-opacity=".5" stroke-width="4"
                paint-order="{order}"/>"#
            ));
            let image = draw(&svg, 1.0);
            assert_eq!(pixel(&image, 80, 12, 8), [255, 0, 0, 128]);
            assert_eq!(pixel(&image, 80, 17, 8), overlap);
            assert_eq!(pixel(&image, 80, 19, 8), [0, 0, 255, 128]);
        }
    }

    #[test]
    fn other_documents_use_resvg_for_the_whole_picture() {
        for content in [
            r#"<path d="M0 12L12 0L24 12L12 24Z"/>"#,
            r#"<circle r="15"/><rect width="8" height="9" fill="red"/>"#,
            r#"<circle r="15"/><circle r="8" fill="red"/>"#,
            r#"<g transform="scale(2 1)"><circle r="15"/></g>"#,
            r#"<circle r="15" transform="skewX(22)"/>"#,
            r#"<circle r="15" visibility="hidden"/>"#,
            r#"<circle r="15" stroke="red" stroke-dasharray="5 4"/>"#,
            r#"<circle r="15" shape-rendering="crispEdges"/>"#,
            r#"<circle r=".35"/>"#,
            r#"<circle r="4" stroke="blue" stroke-width="9"/>"#,
            r#"<g opacity=".3"><circle r="15"/></g>"#,
            r#"<clipPath id="c"><circle r="8"/></clipPath><circle r="15" clip-path="url(#c)"/>"#,
            r#"<linearGradient id="g"><stop stop-color="blue"/><stop offset="1" stop-color="red"/></linearGradient>
                <circle r="15" fill="url(#g)"/>"#,
        ] {
            let svg = source(content);
            let xml = Document::parse(&svg).unwrap();
            let tree =
                Tree::from_xmltree(&xml, &Options::default(), &Resolvers::default()).unwrap();
            let scale = Transform::identity();
            assert!(
                !is_single_circle(&xml) || Circle::from_tree(&tree, scale).is_none(),
                "{content}"
            );
            let mut expected = Pixmap::new(80, 80).unwrap();
            resvg::render(&tree, scale, &mut expected.as_mut());
            assert!(draw(&svg, 1.0) == expected.take_demultiplied(), "{content}");
        }
    }
}

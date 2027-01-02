//! Underlines and strike-through lines for the HTML subset.

use rpixi_core::shapes::Rectangle;

use crate::layout::TextLayout;
use crate::picture::{Target, over, premultiplied};
use crate::style::{FillStyle, letter_size};

/// The ends are rounded once, to the same pixel at a boundary of two
/// styles. The baseline is shared by all the spans of a line.
fn rules(layout: &TextLayout, resolution: f32, mut emit: impl FnMut(Rectangle, &FillStyle)) {
    let Some(decorations) = &layout.decorations else {
        return;
    };
    for line in &layout.lines {
        let spans = &layout.spans[line.spans.clone()];
        for (index, span) in spans.iter().enumerate() {
            let deco = decorations[span.style];
            if !(deco.underline || deco.strike) {
                continue;
            }
            let Some(style) = layout.style(span) else {
                continue;
            };
            if style.fill.alpha <= 0. {
                continue;
            }
            let size = letter_size(style.font_size) * resolution;
            let thickness = (size / 16.).round().max(1.);
            let left = (span.x * resolution).round();
            let end = spans
                .get(index + 1)
                .map_or(span.x + span.width, |next| next.x);
            let width = (end * resolution).round() - left;
            if width <= 0. {
                continue;
            }
            let mut draw = |offset: f32| {
                let y = (line.baseline * resolution + size * offset).round();
                emit(Rectangle::new(left, y, width, thickness), &style.fill);
            };
            if deco.underline {
                draw(0.08);
            }
            if deco.strike {
                draw(-0.32);
            }
        }
    }
}

pub(crate) fn bounds(
    layout: &TextLayout,
    resolution: f32,
    mut ink: Option<Rectangle>,
) -> Option<Rectangle> {
    rules(layout, resolution, |rule, _| {
        let area = Rectangle::new(
            rule.x / resolution,
            rule.y / resolution,
            rule.width / resolution,
            rule.height / resolution,
        );
        ink.get_or_insert(area).enlarge(&area);
    });
    ink
}

pub(crate) fn paint(layout: &TextLayout, resolution: f32, target: &mut Target<'_>) {
    rules(layout, resolution, |rule, fill| {
        let x = |v: f32| ((v - target.left as f32) as usize).min(target.width);
        let y = |v: f32| ((v - target.top as f32) as usize).min(target.height);
        let cols = x(rule.left())..x(rule.right());
        let color = premultiplied(fill.color, fill.alpha);
        for row in y(rule.top())..y(rule.bottom()) {
            let start = row * target.width;
            let pixels =
                &mut target.pixels.as_chunks_mut::<4>().0[start + cols.start..start + cols.end];
            for pixel in pixels {
                over(pixel, color);
            }
        }
    });
}

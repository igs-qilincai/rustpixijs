//! How much of the picture a filter needs, and how sharp.
//!
//! Ported from PixiJS v8.24.0 src/filters/FilterSystem.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{Filter, FilterAntialias, FilterResolution};
use rpixi_core::shapes::Rectangle;

/// What the filters of a section have in common.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    /// What the input covers, in the coordinates of the target.
    pub rect: Rectangle,
    /// Pixels per logical unit of the input.
    pub resolution: f32,
    pub antialias: bool,
    /// Whether one of them reads what is behind the content.
    pub backdrop: bool,
}

/// What is around the section.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Surroundings {
    /// The visible part of the frame, or what a cached group covers.
    pub viewport: Rectangle,
    /// Of the target below.
    pub resolution: f32,
    /// Of the target below.
    pub antialias: bool,
    /// The largest side of a texture in pixels.
    pub max_size: u32,
}

/// The pixels that an interval covers. Lengths with 32 bits cannot say exactly where a pixel ends, so a little more than
/// that does not count.
fn outward(min: f64, max: f64) -> (f64, f64) {
    let slack = |value: f64| (value.abs() * 2e-7).max(1e-4);
    ((min + slack(min)).floor(), (max - slack(max)).ceil())
}

/// `None` if there is no filter or nothing to filter. `filters` come with their padding.
pub(crate) fn measure<'a>(
    filters: impl Iterator<Item = (&'a Filter, f32)>,
    bounds: &Bounds,
    around: &Surroundings,
) -> Option<Area> {
    let mut resolution = f32::INFINITY;
    let mut padding = 0.0;
    let (mut antialias, mut backdrop, mut clip, mut any) = (true, false, true, false);
    for (filter, own_padding) in filters {
        any = true;
        resolution = resolution.min(match filter.resolution {
            FilterResolution::Fixed(own) if own.is_finite() && own > 0.0 => own,
            FilterResolution::Fixed(_) => 1.0,
            FilterResolution::Inherit => around.resolution,
        });
        padding += own_padding;
        antialias &= match filter.antialias {
            FilterAntialias::Off => false,
            FilterAntialias::On => true,
            FilterAntialias::Inherit => around.antialias,
        };
        backdrop |= filter.blend_required;
        clip &= filter.clip_to_viewport;
    }
    if !any {
        return None;
    }
    let Rectangle {
        x,
        y,
        width,
        height,
    } = around.viewport;
    let scale = f64::from(resolution);
    // Cut off like upstream, which has whole numbers there.
    let padding = f64::from(if padding.is_finite() { padding } else { 0.0 }.trunc());
    let side = |(min, max): (f32, f32), (start, length): (f32, f32)| {
        let (min, max) = if clip {
            (min.max(start), max.min(start + length))
        } else {
            (min, max)
        };
        // Whole pixels first, counted from where the target begins. The padding comes after the clipping, so that filters
        // see what is right outside.
        let start = f64::from(start);
        let pixels = |value: f32| (f64::from(value) - start) * scale;
        let (min, max) = outward(pixels(min), pixels(max));
        let (min, max) = (start + min / scale, start + max / scale);
        (min - padding, max + padding)
    };
    // Also false for numbers that are none.
    let is_valid = bounds.min_x <= bounds.max_x && bounds.min_y <= bounds.max_y;
    let (left, right) = side((bounds.min_x, bounds.max_x), (x, width));
    let (top, bottom) = side((bounds.min_y, bounds.max_y), (y, height));
    let (width, height) = (right - left, bottom - top);
    let is_positive = width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite();
    if !is_valid || !is_positive {
        return None;
    }
    // Rather less sharp than an error for the whole frame.
    let largest = f64::from(around.max_size) / width.max(height);
    Some(Area {
        rect: Rectangle::new(left as f32, top as f32, width as f32, height as f32),
        resolution: resolution.min(largest as f32),
        antialias,
        backdrop,
    })
}

#[cfg(test)]
mod tests {
    use rpixi_core::interface::{FilterProgram, Shader, ShaderSource};

    use super::*;

    const AROUND: Surroundings = Surroundings {
        viewport: Rectangle::new(0.0, 0.0, 100.0, 50.0),
        resolution: 2.0,
        antialias: true,
        max_size: 1024,
    };

    fn filter() -> Filter {
        Filter::new(FilterProgram::Shader(Shader::new(ShaderSource::new(
            "", "",
        ))))
    }

    fn area(filters: &[Filter], bounds: [f32; 4], around: &Surroundings) -> Option<Area> {
        let [left, top, right, bottom] = bounds;
        let bounds = Bounds::new(left, top, right, bottom);
        let filters = filters.iter().map(|filter| (filter, filter.padding));
        measure(filters, &bounds, around)
    }

    fn rect(filters: &[Filter], bounds: [f32; 4]) -> [f32; 4] {
        let Rectangle {
            x,
            y,
            width,
            height,
        } = area(filters, bounds, &AROUND).unwrap().rect;
        [x, y, width, height]
    }

    #[test]
    fn pixels_are_counted_from_the_start_of_the_target() {
        let around = Surroundings {
            viewport: Rectangle::new(-9.0, 3.0, 40.0, 40.0),
            resolution: 0.5,
            ..AROUND
        };
        let coarse = Filter {
            resolution: FilterResolution::Inherit,
            ..filter()
        };
        let area = area(&[coarse], [2.5, 6.0, 8.0, 9.0], &around).unwrap();
        assert_eq!(area.rect, Rectangle::new(1.0, 5.0, 8.0, 4.0));
    }

    #[test]
    fn padding_is_added_to_what_is_visible() {
        let padded = Filter {
            padding: 10.9,
            ..filter()
        };
        let bounds = [-500.0, 10.0, 90.5, 500.0];
        assert_eq!(rect(&[filter()], bounds), [0.0, 10.0, 91.0, 40.0]);
        // Without its fraction.
        let one = [-10.0, 0.0, 111.0, 60.0];
        assert_eq!(rect(std::slice::from_ref(&padded), bounds), one);
        let two = [-21.0, -11.0, 133.0, 82.0];
        assert_eq!(rect(&[padded.clone(), padded.clone()], bounds), two);
        let everywhere = Filter {
            clip_to_viewport: false,
            ..filter()
        };
        let everything = [-500.0, 10.0, 591.0, 490.0];
        assert_eq!(rect(&[filter(), everywhere.clone()], bounds), everything);

        // Nothing is visible, but something would be with the padding.
        for bounds in [
            [-50.0, 0.0, -5.0, 10.0],
            [0.0, 60.0, 10.0, 70.0],
            [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, 5.0],
            [f32::NAN, 0.0, f32::NAN, 5.0],
        ] {
            assert_eq!(area(&[filter()], bounds, &AROUND), None, "{bounds:?}");
        }
        // Something that is just outside can be moved or blurred into the picture.
        assert_eq!(
            rect(&[padded], [-50.0, 0.0, -5.0, 10.0])[..3],
            [-10.0, -10.0, 15.0]
        );
        assert_eq!(area(&[], [0.0, 0.0, 5.0, 5.0], &AROUND), None);
        let infinite = [f32::NEG_INFINITY, 0.0, f32::INFINITY, 5.0];
        assert_eq!(area(&[everywhere], infinite, &AROUND), None);
        assert_eq!(rect(&[filter()], infinite), [0.0, 0.0, 100.0, 5.0]);
    }

    #[test]
    fn the_lowest_resolution_counts() {
        let with = |resolution| Filter {
            resolution,
            ..filter()
        };
        let inherit = with(FilterResolution::Inherit);
        let fixed = |resolution| with(FilterResolution::Fixed(resolution));
        let resolution = |filters: &[Filter]| {
            let area = area(filters, [0.0, 0.0, 9.3, 9.3], &AROUND).unwrap();
            (area.resolution, area.rect.width)
        };
        assert_eq!(resolution(&[fixed(1.0)]), (1.0, 10.0));
        assert_eq!(resolution(std::slice::from_ref(&inherit)), (2.0, 9.5));
        assert_eq!(resolution(&[fixed(4.0), inherit]), (2.0, 9.5));
        assert_eq!(resolution(&[fixed(0.5), fixed(1.0)]), (0.5, 10.0));
        for nonsense in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(resolution(&[fixed(nonsense)]), (1.0, 10.0));
        }
        // The texture has to be possible.
        let (sharp, _) = resolution(&[fixed(1000.0)]);
        assert!((sharp * 9.3 - 1024.0).abs() < 0.1);
    }

    #[test]
    fn every_filter_has_to_agree_on_antialiasing() {
        let with = |antialias| Filter {
            antialias,
            ..filter()
        };
        let is_antialiased = |filters: &[FilterAntialias], antialias| {
            let filters: Vec<_> = filters.iter().map(|mode| with(*mode)).collect();
            let around = Surroundings {
                antialias,
                ..AROUND
            };
            let area = area(&filters, [0.0, 0.0, 9.0, 9.0], &around);
            area.unwrap().antialias
        };
        use FilterAntialias::{Inherit, Off, On};
        for around in [true, false] {
            assert!(!is_antialiased(&[On, Off], around));
            assert!(!is_antialiased(&[Off], around));
            assert!(is_antialiased(&[On, On], around));
            assert_eq!(is_antialiased(&[On, Inherit], around), around);
        }
    }

    #[test]
    fn inexact_edges_do_not_add_a_pixel() {
        // 28.8 and 131.2 times 1.25 are not exactly 36 and 164.
        let around = Surroundings {
            resolution: 1.25,
            viewport: Rectangle::new(0.0, 0.0, 200.0, 200.0),
            ..AROUND
        };
        let inherit = Filter {
            resolution: FilterResolution::Inherit,
            ..filter()
        };
        let area = area(&[inherit], [28.8, 28.8, 131.2, 131.2], &around).unwrap();
        assert_eq!((area.rect.width * 1.25).round(), 128.0);
        assert!((area.rect.x - 28.8).abs() < 1e-5);
    }
}

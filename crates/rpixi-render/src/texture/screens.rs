//! The sizes of screens, which decide how large intermediate textures are.
//!
//! Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/utils/ScreenSizeRegistry.ts (MIT, see
//! THIRD_PARTY_NOTICES.md).

#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    owner: u64,
    size: [u32; 2],
    resolution: f32,
}

/// Screens for which full-size textures are made.
#[derive(Clone, Debug, Default)]
pub struct ScreenSizes(Vec<Screen>);

/// Whole pixels that cover a length, except for errors that come from dividing by the resolution before.
pub(super) fn covering(length: f32, resolution: f32) -> u32 {
    let pixels = f64::from(length) * f64::from(resolution);
    (pixels - (pixels * 1e-7).max(1e-6)).ceil() as u32
}

impl ScreenSizes {
    /// Sets the size of a screen in pixels, and its pixels per logical unit. Returns whether that is new.
    pub fn set(&mut self, owner: u64, width: u32, height: u32, resolution: f32) -> bool {
        let screen = Screen {
            owner,
            size: [width, height],
            resolution,
        };
        match self.0.iter_mut().find(|other| other.owner == owner) {
            Some(current) if *current == screen => false,
            Some(current) => {
                *current = screen;
                true
            }
            None => {
                self.0.push(screen);
                true
            }
        }
    }

    /// Returns whether the screen was there.
    pub fn remove(&mut self, owner: u64) -> bool {
        let count = self.0.len();
        self.0.retain(|screen| screen.owner != owner);
        self.0.len() < count
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn fitting(&self, axis: usize, pixels: u32, resolution: f32) -> Option<u32> {
        let physical = self.0.iter().map(|screen| screen.size[axis]);
        // The screen as it would be with the resolution of the request.
        let scaled = self.0.iter().map(|screen| {
            let length = f64::from(screen.size[axis]) / f64::from(screen.resolution);
            (length * f64::from(resolution) - 1e-6).ceil() as u32
        });
        physical.chain(scaled).filter(|size| *size >= pixels).min()
    }

    /// The width of the smallest screen in which `pixels` fit. Screens also count with the size that they have at
    /// `resolution`.
    pub fn fitting_width(&self, pixels: u32, resolution: f32) -> Option<u32> {
        self.fitting(0, pixels, resolution)
    }

    /// Like [`ScreenSizes::fitting_width`].
    pub fn fitting_height(&self, pixels: u32, resolution: f32) -> Option<u32> {
        self.fitting(1, pixels, resolution)
    }

    pub fn has_width(&self, pixels: u32) -> bool {
        self.0.iter().any(|screen| screen.size[0] == pixels)
    }

    pub fn has_height(&self, pixels: u32) -> bool {
        self.0.iter().any(|screen| screen.size[1] == pixels)
    }

    /// The size of a texture in which so many pixels fit: a power of two, or the size of a screen if that is less. There
    /// are few different ones, so textures can be used again for contents of another size.
    pub fn optimal_size(&self, width: u32, height: u32, resolution: f32) -> (u32, u32) {
        let power = |pixels: u32| pixels.max(1).checked_next_power_of_two().unwrap_or(pixels);
        let fit =
            |power: u32, screen: Option<u32>| screen.map_or(power, |screen| screen.min(power));
        (
            fit(power(width), self.fitting_width(width, resolution)),
            fit(power(height), self.fitting_height(height, resolution)),
        )
    }

    /// Whether [`ScreenSizes::optimal_size`] can still return a size.
    pub fn is_usual(&self, width: u32, height: u32) -> bool {
        (width.is_power_of_two() || self.has_width(width))
            && (height.is_power_of_two() || self.has_height(height))
    }
}

/// Ported from PixiJS v8.24.0 src/rendering/renderers/shared/texture/utils/__tests__/ScreenSizeRegistry.test.ts.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_and_removing_report_changes() {
        let mut screens = ScreenSizes::default();
        assert!(screens.is_empty());
        assert!(screens.set(1, 1280, 720, 1.0));
        assert!(!screens.set(1, 1280, 720, 1.0));
        assert!(screens.set(1, 1280, 800, 1.0));
        assert!(screens.set(2, 1280, 800, 1.0));
        // The resolution alone is a change too.
        assert!(screens.set(1, 1280, 800, 2.0));
        assert!(!screens.set(1, 1280, 800, 2.0));
        assert_eq!(screens.len(), 2);
        assert!(screens.remove(1));
        assert!(!screens.remove(1));
        assert!(!screens.remove(3));
        assert!(screens.remove(2));
        assert_eq!(screens.len(), 0);
    }

    #[test]
    fn requests_get_a_screen_they_fit_in() {
        let mut screens = ScreenSizes::default();
        assert_eq!(screens.fitting_width(1280, 1.0), None);
        assert_eq!(screens.fitting_height(300, 1.0), None);
        screens.set(1, 1280, 720, 1.0);
        assert_eq!(screens.fitting_width(1280, 1.0), Some(1280));
        assert_eq!(screens.fitting_height(300, 1.0), Some(720));
        assert_eq!(screens.fitting_height(720, 1.0), Some(720));
        assert_eq!(screens.fitting_width(1281, 1.0), None);
        assert_eq!(screens.fitting_height(721, 1.0), None);
        screens.set(2, 800, 600, 1.0);
        screens.set(3, 2560, 1440, 1.0);
        for (pixels, expected) in [
            (700, Some(800)),
            (801, Some(1280)),
            (1281, Some(2560)),
            (2561, None),
        ] {
            assert_eq!(screens.fitting_width(pixels, 1.0), expected);
        }
        screens.remove(1);
        assert_eq!(screens.fitting_width(1280, 1.0), Some(2560));
    }

    #[test]
    fn screens_count_at_the_resolution_of_the_request() {
        let mut screens = ScreenSizes::default();
        screens.set(1, 1179, 2556, 3.0);
        assert_eq!(screens.fitting_width(393, 1.0), Some(393));
        assert_eq!(screens.fitting_height(852, 1.0), Some(852));
        assert_eq!(screens.fitting_width(300, 1.0), Some(393));
        assert_eq!(screens.fitting_width(786, 2.0), Some(786));
        assert_eq!(screens.fitting_width(1179, 3.0), Some(1179));
        // Beyond that, the real size is left.
        assert_eq!(screens.fitting_width(394, 1.0), Some(1179));
        assert_eq!(screens.fitting_width(1180, 1.0), None);

        screens.set(1, 1000, 500, 3.0);
        assert_eq!(screens.fitting_width(334, 1.0), Some(334));
        assert_eq!(screens.fitting_height(167, 1.0), Some(167));
        assert_eq!(screens.fitting_width(1000, 3.0), Some(1000));
    }

    #[test]
    fn sizes_belong_to_their_axis() {
        let mut screens = ScreenSizes::default();
        assert!(!screens.has_width(1280) && !screens.has_height(720));
        screens.set(1, 1280, 720, 1.0);
        assert!(screens.has_width(1280) && screens.has_height(720));
        assert!(!screens.has_width(720) && !screens.has_height(1280));
        screens.set(2, 1280, 600, 1.0);
        screens.remove(1);
        assert!(screens.has_width(1280) && screens.has_height(600));
        assert!(!screens.has_height(720));
    }
}

// Ported from PixiJS v8.24.0 src/assets/detections (MIT, see THIRD_PARTY_NOTICES.md).

use super::image::ImageFormat;
use super::{LocalFuture, Platform};

/// Finds out whether the platform can read some formats, so that assets with several files use the best one.
pub trait FormatDetection {
    /// Those with a higher priority come first and add their formats in front of the others.
    fn priority(&self) -> i32 {
        -1
    }

    fn test(&self, platform: &dyn Platform) -> LocalFuture<bool>;

    /// Adds the formats to those that are preferred already.
    fn add(&self, formats: Vec<String>) -> Vec<String>;

    /// Called instead of [`FormatDetection::add`] if the formats are not supported.
    fn remove(&self, formats: Vec<String>) -> Vec<String> {
        formats
    }
}

pub(super) struct DetectImage {
    pub format: ImageFormat,
    pub names: &'static [&'static str],
    pub priority: i32,
}

impl FormatDetection for DetectImage {
    fn priority(&self) -> i32 {
        self.priority
    }

    fn test(&self, platform: &dyn Platform) -> LocalFuture<bool> {
        platform.supports(self.format)
    }

    fn add(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.extend(self.names.iter().map(|name| (*name).to_owned()));
        formats
    }

    fn remove(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.retain(|format| !self.names.contains(&format.as_str()));
        formats
    }
}

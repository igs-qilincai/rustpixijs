// Ported from PixiJS v8.24.0 src/assets/detections (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

use rpixi_core::interface::TextureCompression;

use super::compressed::format_names;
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

/// The compressed textures that the renderer can show. `None` as long as nobody has told. Clones are the same ones.
#[derive(Clone, Default)]
pub(super) struct SupportedCompressions(Rc<RefCell<Option<Vec<TextureCompression>>>>);

impl SupportedCompressions {
    /// Returns whether that is new.
    pub fn set(&self, supported: &[TextureCompression]) -> bool {
        let is_new = self.0.borrow().as_deref() != Some(supported);
        if is_new {
            self.0.replace(Some(supported.to_vec()));
        }
        is_new
    }

    /// What nobody knows may work.
    pub fn allow(&self, compression: TextureCompression) -> bool {
        let supported = self.0.borrow();
        supported
            .as_ref()
            .is_none_or(|supported| supported.contains(&compression))
    }
}

// Ported from src/compressed-textures/shared/detectCompressed.ts

/// Prefers compressed textures to images, without asking the platform.
pub(super) struct DetectCompressed(pub SupportedCompressions);

impl FormatDetection for DetectCompressed {
    fn priority(&self) -> i32 {
        2
    }

    fn test(&self, _: &dyn Platform) -> LocalFuture<bool> {
        Box::pin(std::future::ready(true))
    }

    fn add(&self, formats: Vec<String>) -> Vec<String> {
        let supported = self.0.0.borrow();
        let names = format_names(supported.as_deref().unwrap_or_default());
        names.map(str::to_owned).chain(formats).collect()
    }
}

// Ported from PixiJS v8.24.0 src/compressed-textures/basis/detectBasis.ts (MIT, see THIRD_PARTY_NOTICES.md).
// Basis can always fall back to uncompressed RGBA.
#[cfg(feature = "basis")]
pub(super) struct DetectBasis;

#[cfg(feature = "basis")]
impl FormatDetection for DetectBasis {
    fn priority(&self) -> i32 {
        3
    }

    fn test(&self, _: &dyn Platform) -> LocalFuture<bool> {
        Box::pin(std::future::ready(true))
    }

    fn add(&self, mut formats: Vec<String>) -> Vec<String> {
        formats.push("basis".into());
        formats
    }
}

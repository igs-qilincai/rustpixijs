use std::sync::Arc;
use std::time::Duration;

use rpixi_core::interface::TextureError;

/// Why something could not be loaded.
///
/// Errors can be cloned, because everyone who waits for the same file gets the same one.
#[derive(Clone, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AssetError {
    /// What [`Assets::load`](super::Assets::load) returns, with the cause.
    #[error("failed to load {url}: {source}")]
    Load {
        url: String,
        source: Arc<AssetError>,
    },
    #[error("the server answered with {status} {text}")]
    Status { status: u16, text: String },
    #[error("there is no file {0}")]
    NotFound(String),
    /// The file or server cannot be reached.
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Unsupported(String),
    /// The content is damaged or not what it should be.
    #[error("invalid {kind}: {message}")]
    Invalid { kind: &'static str, message: String },
    #[error("this takes longer than {} seconds", .0.as_secs())]
    Timeout(Duration),
    /// Refused because of [`AssetLimits`](super::AssetLimits), before memory was allocated.
    #[error("{what} is larger than the limit of {limit}")]
    TooLarge { what: String, limit: u64 },
    #[error("nothing is known about {0}, or it was not loaded")]
    Missing(String),
    #[error("this is no {expected} but a {actual}")]
    WrongType {
        expected: &'static str,
        actual: &'static str,
    },
    /// The file needs itself, possibly through other files.
    #[error("{0} refers to itself")]
    Cycle(String),
    #[error("an asset without a src must use registered aliases")]
    NoSource,
    #[error("the bundle identifiers do not lead back to the names of the assets")]
    BundleIdentifier,
    /// The [`Assets`](super::Assets) were dropped.
    #[error("loading was cancelled")]
    Cancelled,
    #[error(transparent)]
    Texture(#[from] TextureError),
    /// For parsers of the application.
    #[error("{0}")]
    Other(String),
}

impl AssetError {
    pub(super) fn invalid(kind: &'static str, message: impl ToString) -> Self {
        Self::Invalid {
            kind,
            message: message.to_string(),
        }
    }

    /// The error below any [`AssetError::Load`].
    pub fn cause(&self) -> &Self {
        let mut error = self;
        while let Self::Load { source, .. } = error {
            error = source;
        }
        error
    }
}

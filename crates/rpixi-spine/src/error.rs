use thiserror::Error;

/// Why a Spine asset could not be loaded or a request could not be carried out.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum SpineError {
    /// The skeleton was exported by another Spine version. Exports only load in the runtime of the same
    /// `major.minor` version, so it has to be exported again.
    #[error("skeleton was exported with Spine {}, but Spine {expected} is needed: export it again with the Spine {expected} editor", if found.is_empty() { "of unknown version" } else { found })]
    UnsupportedVersion {
        /// As written in the file, empty when the file does not say.
        found: String,
        expected: &'static str,
    },
    #[error("invalid skeleton: {0}")]
    InvalidSkeleton(String),
    #[error("invalid atlas: {0}")]
    InvalidAtlas(String),
    #[error("attachment {attachment:?} needs the region {region:?}, which the atlas does not have")]
    MissingRegion { attachment: String, region: String },
    #[error("unknown animation {0:?}")]
    UnknownAnimation(String),
    #[error("unknown skin {0:?}")]
    UnknownSkin(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}

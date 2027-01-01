/// Everything that can go wrong with fonts and text supplied by the application.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TextError {
    /// The bytes are not a TrueType, OpenType or font collection file.
    #[error("not a usable TrueType or OpenType font")]
    InvalidFont,
    /// WOFF and WOFF2 are recognized only to give a useful message.
    #[error("{0} fonts are not supported, convert the file to TTF or OTF")]
    CompressedFont(&'static str),
    /// Text cannot be laid out before at least one font has been added.
    #[error("no font has been loaded")]
    NoFonts,
    /// A bitmap font file is malformed.
    #[error("invalid bitmap font: {0}")]
    InvalidBitmapFont(String),
    /// Neither an installed bitmap font has this name, nor can one be made from a vector font.
    #[error("there is no bitmap font with the name {0:?}")]
    UnknownBitmapFont(String),
    /// The list of characters for a new bitmap font is empty or has a wrong range.
    #[error("invalid characters for a bitmap font: {0}")]
    InvalidCharacters(String),
}

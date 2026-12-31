/// How an element is combined with what is already drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BlendMode {
    /// The blend mode of the parent. An instruction set never contains it, the core resolves it.
    #[default]
    Inherit,
    Normal,
    Add,
    Multiply,
    Screen,
    Erase,
    /// Replaces the target without blending.
    None,
    Min,
    Max,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    LinearBurn,
    LinearDodge,
    LinearLight,
    HardLight,
    SoftLight,
    PinLight,
    Difference,
    Exclusion,
    Overlay,
    Saturation,
    Color,
    Luminosity,
    Subtract,
    Divide,
    VividLight,
    HardMix,
    Negation,
}

impl BlendMode {
    /// Whether the GPU cannot blend this way by itself, so that the shader has to read the backdrop.
    pub const fn needs_backdrop(self) -> bool {
        !matches!(
            self,
            Self::Inherit
                | Self::Normal
                | Self::Add
                | Self::Multiply
                | Self::Screen
                | Self::Erase
                | Self::None
                | Self::Min
                | Self::Max
        )
    }

    /// `self`, or `parent` if this is [`BlendMode::Inherit`].
    pub const fn or(self, parent: Self) -> Self {
        match self {
            Self::Inherit => parent,
            own => own,
        }
    }
}

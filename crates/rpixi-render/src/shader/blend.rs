//! Blend modes as the GPU knows them.
//!
//! The equations are ported from PixiJS v8.24.0 src/rendering/renderers/gpu/state/GpuBlendModesToPixi.ts and
//! src/rendering/renderers/shared/state/getAdjustedBlendModeBlend.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi_core::interface::BlendMode;

/// A blend mode after the kind of alpha is taken into account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Blend {
    /// Replaces what is there.
    None,
    Normal,
    Add,
    Multiply,
    Screen,
    Erase,
    Min,
    Max,
    NormalStraight,
    AddStraight,
    ScreenStraight,
}

impl Blend {
    /// `straight` says that colors are not multiplied by alpha. Modes that need a shader with the backdrop are
    /// drawn like in PixiJS without its advanced blend modes.
    pub const fn new(mode: BlendMode, straight: bool) -> Self {
        match (mode, straight) {
            (BlendMode::None, _) => Self::None,
            (BlendMode::Multiply, _) => Self::Multiply,
            (BlendMode::Erase, _) => Self::Erase,
            (BlendMode::Min, _) => Self::Min,
            (BlendMode::Max, _) => Self::Max,
            (BlendMode::Add, false) => Self::Add,
            (BlendMode::Add, true) => Self::AddStraight,
            (BlendMode::Screen, true) => Self::ScreenStraight,
            (BlendMode::Screen, false) | (BlendMode::Overlay, _) => Self::Screen,
            (_, true) => Self::NormalStraight,
            (_, false) => Self::Normal,
        }
    }

    pub const fn state(self) -> Option<wgpu::BlendState> {
        use wgpu::BlendFactor::{
            Dst, One, OneMinusSrc, OneMinusSrcAlpha as OneMinusAlpha, SrcAlpha, Zero,
        };

        let over = component(One, OneMinusAlpha);
        let (color, alpha) = match self {
            Self::None => return None,
            Self::Normal => (over, over),
            Self::Add => (component(One, One), component(One, One)),
            Self::Multiply => (component(Dst, OneMinusAlpha), over),
            Self::Screen => (component(One, OneMinusSrc), over),
            Self::Erase => (
                component(Zero, OneMinusAlpha),
                component(Zero, OneMinusAlpha),
            ),
            Self::Min => (
                extreme(wgpu::BlendOperation::Min),
                extreme(wgpu::BlendOperation::Min),
            ),
            Self::Max => (
                extreme(wgpu::BlendOperation::Max),
                extreme(wgpu::BlendOperation::Max),
            ),
            Self::NormalStraight => (component(SrcAlpha, OneMinusAlpha), over),
            Self::AddStraight => (component(SrcAlpha, One), component(One, One)),
            Self::ScreenStraight => (component(SrcAlpha, OneMinusSrc), over),
        };
        Some(wgpu::BlendState { color, alpha })
    }
}

const fn component(src: wgpu::BlendFactor, dst: wgpu::BlendFactor) -> wgpu::BlendComponent {
    wgpu::BlendComponent {
        src_factor: src,
        dst_factor: dst,
        operation: wgpu::BlendOperation::Add,
    }
}

const fn extreme(operation: wgpu::BlendOperation) -> wgpu::BlendComponent {
    wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_alpha_needs_other_equations() {
        assert_eq!(Blend::new(BlendMode::Normal, true), Blend::NormalStraight);
        assert_eq!(Blend::new(BlendMode::Add, true), Blend::AddStraight);
        assert_eq!(Blend::new(BlendMode::Screen, true), Blend::ScreenStraight);
        assert_eq!(Blend::new(BlendMode::Multiply, true), Blend::Multiply);
        assert_eq!(Blend::new(BlendMode::Normal, false), Blend::Normal);
        // Like PixiJS without its advanced blend modes.
        assert_eq!(Blend::new(BlendMode::HardLight, false), Blend::Normal);
        assert_eq!(Blend::None.state(), None);
        assert_eq!(
            Blend::Normal.state(),
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)
        );
    }
}

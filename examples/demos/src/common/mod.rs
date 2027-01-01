//! What several demos share: easing functions, timelines, the drop shadow, and the scenery of the demos
//! that use `shared/setup.ts` upstream.

mod ease;
pub mod random;
mod timing;

pub use ease::{Ease, Keyframes};
pub use timing::{Position, Repeat, Stagger, Timing};

mod timeline;
pub use timeline::{At, Sample, Timeline, Tween};

mod motion;
pub use motion::{Inertia, Physics2D, PixiProperties, QuickTo};

mod shadow;
pub use shadow::DropShadowFilter;

#[cfg(all(test, not(target_arch = "wasm32")))]
fn check_filter_shader(fragment: &str) {
    use rpixi_render::filter::FILTER_WGSL;
    use rpixi_render::wgpu::naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let source = [fragment, "\n", FILTER_WGSL].concat();
    let module = wgsl::parse_str(&source).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
}

mod dust;
mod setup;
pub use dust::{DustMotesFilter, DustMotesOptions};
pub use setup::{ASSET_BASE, DESIGN_H, DESIGN_W, STANDARD_SETUP, get_asset_url, setup};

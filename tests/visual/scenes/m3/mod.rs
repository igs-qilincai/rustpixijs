//! M3: masks, filters, advanced blending and cached textures.

use std::rc::Rc;

use rpixi_core::interface::{Effects, Filter, NodeId};

use crate::engine::SceneError;
use crate::scene::Scene;

mod alpha_masks;
mod blend_modes;
mod containers;
mod custom_filters;
mod displacement;
mod filters;
mod masked;
mod reopened_targets;
mod sprite;
mod stencil_masks;

pub const SCENES: &[Scene] = &[
    alpha_masks::CHANNEL,
    alpha_masks::INVERSE,
    alpha_masks::OUT_OF_VIEWPORT,
    alpha_masks::TRIMMED,
    alpha_masks::WHITE,
    blend_modes::RENDER_TEXTURE,
    blend_modes::SKIPPED_PARENT_FILTER,
    blend_modes::GROUPS,
    blend_modes::CACHED,
    blend_modes::NESTED,
    containers::CACHE_SCALE_MODE,
    containers::FILTER_LAYER,
    containers::NESTED,
    containers::SKIP_FILTER,
    custom_filters::CLIPPED,
    custom_filters::NOT_CLIPPED,
    displacement::DISPLACEMENT,
    filters::ALPHA,
    filters::ANTIALIAS,
    filters::AREA,
    filters::BLUR,
    filters::BLUR_LEGACY,
    filters::DISABLED,
    filters::NESTED,
    filters::NESTED_2,
    filters::RENDER_TEXTURE,
    filters::SCREEN_EDGE,
    masked::CACHED,
    masked::RENDER_GROUP,
    reopened_targets::FILTER,
    reopened_targets::STENCIL_FILTER,
    sprite::SCENE,
    stencil_masks::CIRCLE,
    stencil_masks::INVERSE,
    stencil_masks::LAYERS,
    stencil_masks::NESTED,
    stencil_masks::SEVERAL,
    stencil_masks::STAR,
    stencil_masks::STROKE,
];

/// Like `container.filters = filters`.
fn set_filters(
    scene: &mut rpixi_core::scene::Scene,
    node: NodeId,
    filters: impl Into<Rc<[Filter]>>,
) -> Result<(), SceneError> {
    let effects = Effects {
        filters: Some(filters.into()),
        ..scene.effects(node).cloned().unwrap_or_default()
    };
    Ok(scene.set_effects(node, effects)?)
}

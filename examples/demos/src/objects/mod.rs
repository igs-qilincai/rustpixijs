//! Demos of sprites, containers, graphics and animation: group `objects`.

use crate::demo::Demo;

mod animated_sprite_animation;
mod animated_sprite_particles;
mod animated_sprite_spritesheet;
mod container_alpha_channel_mask;
mod container_blend_modes_comparison;
mod container_cache_as_texture_optimization;
mod container_inverse_mask;
mod container_mask_filters_blur;
mod container_tinting;
mod container_transform_origin;
mod container_transform_pivot_basic;
mod graphics_basic_shapes;
mod graphics_curves_arcs_holes_textures;
mod graphics_dynamic;
mod graphics_fill_stroke_gradient;
mod graphics_mask_animation;
pub(crate) mod graphics_pixel_line_antialiasing;
mod graphics_smooth_comparison;
mod graphics_smooth_dash_line;
mod graphics_smooth_pixel_line;
mod graphics_svg_export;
mod graphics_svg_file;
mod graphics_svg_string_parsing;
mod graphics_texture_fill;
mod gsap_animation_basic;
mod gsap_animation_confetti;
mod gsap_animation_keyframe;
mod gsap_animation_physics_particles;
mod gsap_animation_timeline;
mod gsap_interaction_inertia;
mod gsap_interaction_move_to;
mod gsap_physics;
mod sprite_mask_animation;
mod sprite_svg;
mod sprite_svg_custom_data;
mod sprite_texture_swap;
mod sprite_transform_rotation;

pub const DEMOS: &[Demo] = &[
    animated_sprite_animation::DEMO,
    animated_sprite_particles::DEMO,
    animated_sprite_spritesheet::DEMO,
    container_alpha_channel_mask::DEMO,
    container_blend_modes_comparison::DEMO,
    container_cache_as_texture_optimization::DEMO,
    container_inverse_mask::DEMO,
    container_mask_filters_blur::DEMO,
    container_tinting::DEMO,
    container_transform_origin::DEMO,
    container_transform_pivot_basic::DEMO,
    graphics_basic_shapes::DEMO,
    graphics_curves_arcs_holes_textures::DEMO,
    graphics_dynamic::DEMO,
    graphics_fill_stroke_gradient::DEMO,
    graphics_mask_animation::DEMO,
    graphics_pixel_line_antialiasing::DEMO,
    graphics_smooth_comparison::DEMO,
    graphics_smooth_dash_line::DEMO,
    graphics_smooth_pixel_line::DEMO,
    graphics_svg_export::DEMO,
    graphics_svg_file::DEMO,
    graphics_svg_string_parsing::DEMO,
    graphics_texture_fill::DEMO,
    gsap_animation_basic::DEMO,
    gsap_animation_confetti::DEMO,
    gsap_animation_keyframe::DEMO,
    gsap_animation_physics_particles::DEMO,
    gsap_animation_timeline::DEMO,
    gsap_interaction_inertia::DEMO,
    gsap_interaction_move_to::DEMO,
    gsap_physics::DEMO,
    sprite_mask_animation::DEMO,
    sprite_svg::DEMO,
    sprite_svg_custom_data::DEMO,
    sprite_texture_swap::DEMO,
    sprite_transform_rotation::DEMO,
];

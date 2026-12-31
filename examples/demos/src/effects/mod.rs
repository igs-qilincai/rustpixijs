//! Demos of meshes, filters and rendering, and all that need M9: group `effects`.

use crate::demo::Demo;

mod dom_container_html_text_area;
mod filters_blur;
mod filters_color_matrix;
mod filters_custom_interactive_blending;
mod filters_custom_shader_glsl;
mod filters_displacement;
mod filters_displacement_interactive;
mod html_source_interactive_form;
mod mesh_custom_color_attributes;
mod mesh_custom_instanced_geometry;
mod mesh_custom_shader_geometry;
mod mesh_custom_texture_uv;
mod mesh_mouse_trail;
mod mesh_multipass_shader_effects;
mod mesh_perspective_3d;
mod mesh_plane;
mod mesh_rope_texture_vertices;
mod mesh_rope_textured;
mod mesh_shader_toy;
mod mesh_shared_geometry;
mod mesh_shared_shader;
mod misc_physics_aabb;
mod misc_screen_shot;
mod misc_slots;
mod misc_spinners;
mod misc_star_warp;
mod nine_slice_sprite_basic;
mod nine_slice_sprite_transform_anchor;
mod rendering_canvas_renderer;
mod rendering_render_group;
mod rendering_render_layer;
mod rendering_render_texture_basic;
mod rendering_render_texture_buffer;
mod rendering_render_texture_scratch_card;
mod rendering_texture_rotation;
mod sprite_gif_animation_loading;
mod sprite_video_texture;
mod three_basic_integration;
mod tiling_sprite_transform_animation;

pub const DEMOS: &[Demo] = &[
    dom_container_html_text_area::DEMO,
    filters_blur::DEMO,
    filters_color_matrix::DEMO,
    filters_custom_shader_glsl::DEMO,
    filters_custom_interactive_blending::DEMO,
    filters_displacement::DEMO,
    filters_displacement_interactive::DEMO,
    html_source_interactive_form::DEMO,
    mesh_custom_color_attributes::DEMO,
    mesh_custom_instanced_geometry::DEMO,
    mesh_custom_shader_geometry::DEMO,
    mesh_custom_texture_uv::DEMO,
    mesh_mouse_trail::DEMO,
    mesh_multipass_shader_effects::DEMO,
    mesh_perspective_3d::DEMO,
    mesh_plane::DEMO,
    mesh_rope_texture_vertices::DEMO,
    mesh_rope_textured::DEMO,
    mesh_shader_toy::DEMO,
    mesh_shared_geometry::DEMO,
    mesh_shared_shader::DEMO,
    misc_physics_aabb::DEMO,
    misc_screen_shot::DEMO,
    misc_slots::DEMO,
    misc_spinners::DEMO,
    misc_star_warp::DEMO,
    nine_slice_sprite_basic::DEMO,
    nine_slice_sprite_transform_anchor::DEMO,
    rendering_canvas_renderer::DEMO,
    rendering_render_group::DEMO,
    rendering_render_layer::DEMO,
    rendering_render_texture_basic::DEMO,
    rendering_render_texture_buffer::DEMO,
    rendering_render_texture_scratch_card::DEMO,
    rendering_texture_rotation::DEMO,
    sprite_gif_animation_loading::DEMO,
    sprite_video_texture::DEMO,
    three_basic_integration::DEMO,
    tiling_sprite_transform_animation::DEMO,
];

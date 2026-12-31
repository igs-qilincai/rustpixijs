//! Demos of text, events and assets, those in the documentation, and those of the website repository: group
//! `content`. The last ones have no license, so they are written anew after the picture and the behavior.

use crate::demo::Demo;

mod app_transparent_background;
mod assets_async;
mod assets_background_loading;
mod assets_manifest_bundles;
mod assets_multi_loading;
mod assets_promises;
mod events_buttons;
mod events_click;
mod events_custom_hitarea;
mod events_custom_pointer;
mod events_dragging;
mod events_move;
mod events_order;
mod events_slider;
mod events_visible_changed;
mod filters_blur_legacy;
mod graphics_fill_pattern_space;
mod graphics_svg_export;
mod offscreen_canvas;
mod particle_container_basic;
mod particle_container_blend_mode;
mod pixel_line;
mod scene_graph_order;
mod scene_graph_parent;
mod smooth_graphics;
mod sprite_mask_channel;
mod text_alignment;
mod text_bitmap_split_text;
mod text_bitmap_web_font_loading;
mod text_bitmap_word_wrap_break_words;
mod text_bitmap_xml;
mod text_fill_gradient;
mod text_filters_cartoon;
mod text_split_text;
mod text_split_text_tags;
mod text_tagged_text;
mod text_texture_style_scale_mode;
mod text_trim_bounds;
mod text_web_font_google;

pub const DEMOS: &[Demo] = &[
    app_transparent_background::DEMO,
    assets_async::DEMO,
    assets_background_loading::DEMO,
    assets_manifest_bundles::DEMO,
    assets_multi_loading::DEMO,
    assets_promises::DEMO,
    events_buttons::DEMO,
    events_click::DEMO,
    events_custom_hitarea::DEMO,
    events_custom_pointer::DEMO,
    events_dragging::DEMO,
    events_move::DEMO,
    events_order::DEMO,
    events_slider::DEMO,
    offscreen_canvas::DEMO,
    particle_container_basic::DEMO,
    text_bitmap_split_text::DEMO,
    text_bitmap_web_font_loading::DEMO,
    text_bitmap_word_wrap_break_words::DEMO,
    text_bitmap_xml::DEMO,
    text_fill_gradient::DEMO,
    text_filters_cartoon::DEMO,
    text_split_text::DEMO,
    text_tagged_text::DEMO,
    text_texture_style_scale_mode::DEMO,
    text_trim_bounds::DEMO,
    text_web_font_google::DEMO,
    pixel_line::DEMO,
    scene_graph_order::DEMO,
    scene_graph_parent::DEMO,
    smooth_graphics::DEMO,
    events_visible_changed::DEMO,
    filters_blur_legacy::DEMO,
    graphics_fill_pattern_space::DEMO,
    graphics_svg_export::DEMO,
    particle_container_blend_mode::DEMO,
    sprite_mask_channel::DEMO,
    text_alignment::DEMO,
    text_split_text_tags::DEMO,
];

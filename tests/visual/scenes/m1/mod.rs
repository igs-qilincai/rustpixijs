//! M1: scene graph, sprites, render textures and basic blending.

use crate::scene::Scene;

mod container_swap;
mod container_visibility;
mod custom_render;
mod dynamic_texture;
mod embedded;
mod external_texture;
mod extract;
mod images;
mod root_visibility;
mod round_pixels;
mod sprite_reparent;
mod sprite_sizing;
mod transform;

pub const SCENES: &[Scene] = &[
    container_swap::SCENE,
    container_visibility::SCENE,
    custom_render::SCENE,
    dynamic_texture::SCENE,
    external_texture::SCENE,
    external_texture::UPDATE,
    extract::SCENE,
    images::IMAGE_SOURCE,
    images::MIPMAP,
    images::NON_PREMULTIPLIED,
    images::PREMULTIPLIED,
    root_visibility::SCENE,
    root_visibility::CONTROL,
    round_pixels::SCENE,
    sprite_reparent::SCENE,
    sprite_sizing::SCENE,
    transform::SCENE,
];

//! Half transparent sprites, each almost as large as the picture. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::{NodeId, Texture, TextureDescriptor};
use rpixi_core::scene::Sprite;

use crate::scene::{Content, Create, Error, Options, SIZE};

pub const CREATE: Option<Create> = Some(create);

struct Still;

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let descriptor = TextureDescriptor::new(1, 1);
    let texture = Texture::from(cx.scene.textures.create(descriptor, vec![255; 4])?);
    for index in 0..options.count {
        let sprite = cx.scene.create(Sprite::new(texture.clone()));
        cx.scene
            .set_scale(sprite, [SIZE[0] as f32 - 20.0, SIZE[1] as f32 - 20.0])?;
        cx.scene.set_position(sprite, [10.0, 10.0])?;
        cx.scene.set_alpha(sprite, 0.1)?;
        cx.scene.set_tint(sprite, [(index * 40) as u8, 128, 255])?;
        cx.scene.add_child(stage, sprite)?;
    }
    Ok(Box::new(Still))
}

impl Content for Still {
    fn change(&mut self, _cx: &mut Context<'_>, _step: u32) -> Result<(), Error> {
        Ok(())
    }
}

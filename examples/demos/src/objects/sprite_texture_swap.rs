// Ported from PixiJS v8.24.0 examples/sprite_texture-swap.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi::events::{Cursor, EventType, SceneEvents};
use rpixi_core::interface::{EventMode, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("sprite_texture-swap", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const FLOWER: &str = "https://pixijs.com/assets/flowerTop.png";
const EGG: &str = "https://pixijs.com/assets/eggHead.png";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let images = cx.app.assets.load_all([FLOWER, EGG], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| {
        let flower = images.get::<Texture>(FLOWER)?;
        let egg = images.get::<Texture>(EGG)?;
        add_character(cx, &app, flower, egg)
    });
    Ok(())
}

fn add_character(cx: &mut Context<'_>, app: &DemoApp, flower: Texture, egg: Texture) -> DemoResult {
    let mut character = Sprite::new(flower.clone());
    character.set_anchor(Point::splat(0.5));
    let character = cx.scene.create(character);
    let screen = app.screen();
    cx.scene
        .set_position(character, [screen.width / 2.0, screen.height / 2.0])?;
    cx.scene.add_child(app.stage(), character)?;
    cx.scene.set_event_mode(character, EventMode::Static)?;
    cx.scene.set_cursor(character, Cursor::Pointer)?;
    let mut is_flower = true;
    app.on_event(cx, character, EventType::PointerTap, move |cx, _| {
        is_flower = !is_flower;
        let texture = if is_flower { &flower } else { &egg };
        cx.scene
            .view_mut::<Sprite>(character)
            .ok_or("missing character")?
            .set_texture(texture.clone());
        Ok(())
    })?;
    let mut rotation = 0.0_f64;
    app.on_tick(cx, move |cx, _| {
        rotation += 0.02;
        cx.scene.set_rotation(character, rotation as f32)?;
        Ok(())
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::input::InputKind;
    use crate::player::tests::{event, open, step};
    use rpixi_core::interface::TextureDescriptor;

    #[test]
    fn only_a_tap_on_the_character_swaps_its_texture() {
        let start = |cx: &mut Context<'_>, demo: &DemoApp| {
            let image = TextureDescriptor::new(16, 16);
            let flower = cx
                .scene
                .textures
                .create(image.clone(), vec![255; 16 * 16 * 4])?;
            let egg = cx.scene.textures.create(image, vec![127; 16 * 16 * 4])?;
            add_character(cx, demo, flower.into(), egg.into())?;
            let character = cx.scene.children(demo.stage())[0];
            let mut expected = [flower, egg, egg, flower].into_iter();
            demo.on_tick(cx, move |cx, _| {
                let sprite = cx.scene.view::<Sprite>(character).unwrap();
                assert_eq!(sprite.texture().unwrap().source(), expected.next().unwrap());
                assert_eq!(sprite.anchor(), Point::splat(0.5));
                Ok(())
            });
            Ok(())
        };
        let tap = |step, position| event(step, InputKind::Tap, Some(position));
        let center = [400.0, 300.0];
        let mut player = open(
            start,
            1,
            vec![tap(2, center), tap(3, [0.0, 0.0]), tap(4, center)],
        );
        for number in 1..=4 {
            step(&mut player, number);
        }
    }
}

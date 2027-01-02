// Ported from PixiJS v8.24.0 examples/rendering_texture_rotation.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi_core::interface::{FillStyle, Texture, TextureFrame};
use rpixi_core::math::GroupD8;
use rpixi_core::scene::Sprite;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("rendering_texture_rotation", start);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let image = cx
        .app
        .assets
        .load("https://pixijs.com/assets/flowerTop.png");
    let app = demo.clone();
    demo.wait_for(cx, image, move |cx, flower: Texture| {
        let screen = app.screen();
        let frame = cx
            .scene
            .textures
            .layout(&flower)
            .ok_or("missing flower")?
            .frame;
        let style = TextStyle {
            font_size: 12.,
            font_family: vec!["Courier New".into()],
            fill: FillStyle::new(0xffffff, 1.),
            ..TextStyle::default()
        };
        for i in 0..16 {
            // The first two rows are the even rotations, the last two the odd ones.
            let index = (i % 8) * 2 + i / 8;
            let rotate = GroupD8::from_index(index).ok_or("invalid rotation")?;
            let texture = if index == 0 {
                flower.clone()
            } else {
                let mut crop = frame;
                if rotate.is_vertical() {
                    std::mem::swap(&mut crop.width, &mut crop.height);
                }
                Texture::new(
                    flower.source(),
                    TextureFrame {
                        frame: Some(frame),
                        orig: Some(crop),
                        trim: Some(crop),
                        rotate,
                    },
                )
            };
            let x = (screen.width / 16.).floor() + (screen.width / 4.).floor() * f32::from(i % 4);
            let y = (screen.height / 8.).floor() + (screen.height / 5.).floor() * f32::from(i / 4);
            let node = cx.scene.create(Sprite::new(texture));
            cx.scene.set_scale(node, [0.5; 2])?;
            cx.scene.set_position(node, [x, y])?;
            cx.scene.add_child(app.stage(), node)?;
            let label = cx
                .scene
                .create_view(Text::new(format!("rotate = {index}"), style.clone()));
            cx.scene.set_position(label, [x, y - 20.])?;
            cx.scene.add_child(app.stage(), label)?;
        }
        Ok(())
    });
    Ok(())
}

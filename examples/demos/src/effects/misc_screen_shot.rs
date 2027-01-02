// Ported from PixiJS v8.24.0 examples/misc_screen-shot.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::{Context, ExtractedImage};
use rpixi::events::EventType;
#[cfg(not(target_arch = "wasm32"))]
use rpixi_core::interface::NodeId;
use rpixi_core::interface::{EventMode, FillStyle, HitArea, NodeKind, Texture};
use rpixi_core::scene::Sprite;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("misc_screen-shot", start).with_setup(Setup {
    background: "#111",
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let photo = cx.app.assets.load("https://pixijs.com/assets/bunny.png");
    let app = demo.clone();
    demo.wait_for(cx, photo, move |cx, texture| build(cx, &app, texture));
    Ok(())
}

fn build(cx: &mut Context<'_>, demo: &DemoApp, texture: Texture) -> DemoResult {
    let screen = demo.screen();
    let stage = demo.stage();
    let frame = cx.scene.create(NodeKind::Container);
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(frame, group)?;
    cx.scene.add_child(stage, frame)?;
    for i in 0..25 {
        let node = cx.scene.create(Sprite::new(texture.clone()));
        cx.scene
            .set_position(node, [(i % 5) as f32 * 40., (i / 5) as f32 * 40.])?;
        cx.scene.add_child(group, node)?;
    }
    let size = cx.scene.size(group)?;
    cx.scene.set_pivot(group, [size.x / 2., size.y / 2.])?;
    cx.scene
        .set_position(frame, [screen.width / 2., screen.height / 2.])?;
    let mut rotation = 0.;
    demo.on_tick(cx, move |cx, tick| {
        rotation -= 0.01 * tick.delta_time;
        cx.scene.set_rotation(group, rotation as f32)?;
        Ok(())
    });

    let style = TextStyle {
        font_family: vec!["Roboto".into()],
        fill: FillStyle::new("#999", 1.),
        ..TextStyle::default()
    };
    let text = cx
        .scene
        .create_view(Text::new("Click To Take Screenshot", style));
    let size = cx.scene.size(text)?;
    cx.scene.set_position(
        text,
        [
            ((screen.width - size.x) / 2.).round(),
            (size.y / 2.).round(),
        ],
    )?;
    cx.scene.add_child(stage, text)?;

    #[cfg(not(target_arch = "wasm32"))]
    let preview = {
        let node = cx.scene.create(Sprite::default());
        cx.scene.add_child(stage, node)?;
        demo.set_page_overlay(node);
        node
    };
    cx.scene.set_event_mode(stage, EventMode::Static)?;
    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(screen)))?;
    let app = demo.clone();
    demo.on_event(cx, stage, EventType::PointerDown, move |cx, _| {
        #[cfg(target_arch = "wasm32")]
        if let Some(link) = app.document()?.get_element_by_id("screenshot") {
            link.remove();
        }
        cx.app.ticker.stop();
        // Only the rotating grid is part of the picture. Keep the prompt
        // and the previous preview out of the captured subtree.
        let picture = cx.extract_image(frame, &Default::default());
        #[cfg(target_arch = "wasm32")]
        let document = app.document()?;
        app.wait_for(cx, picture, move |cx, image| {
            #[cfg(target_arch = "wasm32")]
            show(&document, screen.width, image)?;
            #[cfg(not(target_arch = "wasm32"))]
            show(cx, preview, screen.width, image)?;
            cx.app.ticker.start();
            Ok(())
        });
        Ok(())
    })?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn show(document: &web_sys::Document, width: f32, image: ExtractedImage) -> DemoResult {
    let fail = |e| format!("could not display the screenshot: {e:?}");
    let link = document.create_element("a").map_err(fail)?;
    link.set_id("screenshot");
    link.set_attribute("style", "position:fixed;top:20px;right:20px")
        .map_err(fail)?;
    link.set_attribute("download", "screenshot").map_err(fail)?;
    link.set_attribute("href", &image.src()).map_err(fail)?;
    image.set_width((width / 5.) as u32);
    link.append_child(&image).map_err(fail)?;
    document
        .body()
        .ok_or("missing page body")?
        .append_child(&link)
        .map_err(fail)?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn show(cx: &mut Context<'_>, node: NodeId, width: f32, image: ExtractedImage) -> DemoResult {
    use rpixi_core::interface::{TextureDescriptor, TextureFrame};
    use rpixi_core::shapes::Rectangle;
    use rpixi_render::GenerateTextureOptions;

    let old = cx
        .scene
        .view::<Sprite>(node)
        .ok_or("missing screenshot preview")?
        .texture()
        .map(Texture::source);
    let rgba = image::load_from_memory_with_format(&image, image::ImageFormat::Png)?.into_rgba8();
    let (w, h) = rgba.dimensions();
    // An HTML image with an integer width is rasterized at its natural aspect
    // ratio. Only its final placement on the page snaps to physical pixels.
    let preview_width = (width / 5.).floor().max(1.);
    let preview_height = preview_width * h as f32 / w as f32;
    let frame = Rectangle::new(0., 0., preview_width, preview_height);
    let decoded = cx
        .scene
        .textures
        .create(TextureDescriptor::new(w, h), rgba.into_raw())?;
    let container = cx.scene.create(NodeKind::Container);
    let source = cx.scene.create(Sprite::new(decoded));
    cx.scene.add_child(container, source)?;
    cx.scene.set_size(source, [frame.width, frame.height])?;
    let options = GenerateTextureOptions {
        resolution: Some(1.),
        ..GenerateTextureOptions::new(Rectangle {
            height: frame.height.ceil(),
            ..frame
        })
    };
    let rasterized = cx.generate_texture(container, &options);
    cx.scene.destroy(container)?;
    cx.scene.textures.destroy(decoded);
    let texture = Texture::new(
        rasterized?,
        TextureFrame {
            frame: Some(frame),
            ..Default::default()
        },
    );
    let sprite = cx
        .scene
        .view_mut::<Sprite>(node)
        .ok_or("missing screenshot preview")?;
    sprite.set_texture(texture);
    if let Some(id) = old {
        cx.scene.textures.destroy(id);
    }
    cx.scene
        .set_position(node, [width - 20. - preview_width, 20.])?;
    cx.scene
        .set_size(node, [preview_width, preview_height.round().max(1.)])?;
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn preview_rasterizes_before_rounding_and_keeps_just_one_texture() {
    use crate::player::tests::open;
    use std::io::Cursor;

    let mut player = open(|_, _| Ok(()), 1, Vec::new());
    let mut cx = player.app().context();
    let preview = cx.scene.create(Sprite::default());
    let initial = cx.scene.textures.len();
    for (w, h, natural, allocated, display) in [
        (220, 140, 1120. / 11., 102, 102.),
        (320, 240, 120., 120, 120.),
        (340, 300, 2400. / 17., 142, 141.),
    ] {
        let mut png = Cursor::new(Vec::new());
        image::RgbaImage::new(w, h)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        show(&mut cx, preview, 804., png.into_inner()).unwrap();
        let texture = cx.scene.view::<Sprite>(preview).unwrap().texture().unwrap();
        let frame = texture.frame().frame.unwrap();
        assert_eq!((frame.width, frame.height), (160., natural));
        let descriptor = cx
            .scene
            .textures
            .get(texture.source())
            .unwrap()
            .descriptor();
        assert_eq!((descriptor.width, descriptor.height), (160, allocated));
        assert_eq!(cx.scene.textures.len(), initial + 1);
        let size = cx.scene.size(preview).unwrap();
        assert_eq!(size.x, 160.);
        assert!((size.y - display).abs() <= f32::EPSILON * display);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn each_tap_pauses_one_step_and_replaces_the_previous_preview() {
    use crate::player::input::InputKind;
    use crate::player::tests::{event, open, step};
    use rpixi_core::interface::TextureDescriptor;
    use rpixi_core::math::Point;
    let start = |cx: &mut Context<'_>, demo: &DemoApp| {
        let texture = cx
            .scene
            .textures
            .create(TextureDescriptor::new(3, 3), vec![255; 36])?;
        build(cx, demo, texture.into())?;
        let stage = demo.stage();
        let mut expected = [false, true, true].into_iter();
        let mut previous = None;
        demo.on_tick(cx, move |cx, _| {
            let preview = cx.scene.children(stage)[2];
            let image = cx
                .scene
                .view::<Sprite>(preview)
                .unwrap()
                .texture()
                .map(Texture::source);
            assert_eq!(image.is_some(), expected.next().unwrap());
            if let Some(old) = previous {
                assert!(cx.scene.textures.get(old).is_none());
            }
            if image.is_some() {
                assert_eq!(cx.scene.position(preview), Point::new(620., 20.));
                assert_eq!(cx.scene.size(preview)?, Point::splat(160.));
            }
            previous = image;
            Ok(())
        });
        Ok(())
    };
    let tap = |n| event(n, InputKind::Tap, Some([400., 300.]));
    let mut player = open(start, 1, vec![tap(2), tap(4)]);
    for n in 1..=5 {
        step(&mut player, n);
        assert_eq!(player.has_drawn(), n % 2 == 1);
    }
}

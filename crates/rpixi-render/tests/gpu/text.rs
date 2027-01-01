//! Texts from `rpixi-text`, and the material for distance fields.
//!
//! Ported from PixiJS v8.24.0 src/scene/text-bitmap/__tests__/BitmapText.test.ts, the case about the shader of distance
//! fields.

use rpixi_core::interface::{
    AlphaMode, CapturedImage, ElementDesc, MaterialId, NodeId, TextureDescriptor,
};
use rpixi_core::math::Matrix;
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};
use rpixi_text::bitmap_font::BitmapFontData;
use rpixi_text::bitmap_library::BitmapFontLibrary;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::style::{DropShadow, FillStyle, StrokeStyle, TextStyle};

use crate::graphics::Play;
use crate::harness::*;
use crate::loss::Device;
#[cfg(target_arch = "wasm32")]
use crate::loss::restore;
use crate::random::Random;

/// The fonts are those of the tests of `rpixi-text`.
fn add_fonts(play: &mut Play) {
    let mut fonts = FontLibrary::new();
    let files: [&[u8]; 2] = [
        include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestSans.ttf"),
        include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestEmoji.ttf"),
    ];
    for file in files {
        fonts
            .add(file.to_vec(), &FontDescriptor::default())
            .unwrap();
    }
    play.scene.resources.insert(fonts);
    play.scene.resources.insert(BitmapFontLibrary::new());
}

fn style(font_size: f32) -> TextStyle {
    TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned()],
        font_size,
        ..BitmapText::default_style()
    }
}

fn outlined() -> TextStyle {
    TextStyle {
        fill: FillStyle {
            color: [1.0, 0.8, 0.0],
            ..FillStyle::default()
        },
        stroke: Some(StrokeStyle {
            width: 4.0,
            fill: FillStyle {
                color: [0.0, 0.0, 1.0],
                ..FillStyle::default()
            },
            ..StrokeStyle::default()
        }),
        drop_shadow: Some(DropShadow {
            alpha: 0.5,
            blur: 4.0,
            ..DropShadow::default()
        }),
        // Where the shadow of a letter covers the next one, both are drawn, as in PixiJS.
        letter_spacing: 14.0,
        ..style(30.0)
    }
}

/// Captured images have straight colors.
fn premultiplied(pixel: [u8; 4]) -> [f32; 4] {
    let [red, green, blue, alpha] = pixel.map(f32::from);
    [red, green, blue, 255.0].map(|channel| channel * alpha / 255.0)
}

/// What the shader should do with a value of a distance field. `range` is the distance between 0 and 1 in pixels.
fn covered(texel: [u8; 4], range: f32, color: [f32; 4]) -> [f32; 4] {
    let [red, green, blue, alpha] = texel.map(|channel| f32::from(channel) / 255.0);
    let mut channels = [red, green, blue];
    channels.sort_by(f32::total_cmp);
    let median = channels[1].min(alpha);
    let coverage = match median {
        ..0.01 => 0.0,
        0.99.. => 1.0,
        _ => (range * (median - 0.5) + 0.5).clamp(0.0, 1.0),
    };
    let [red, green, blue, alpha] = color;
    let premultiplied = [red * alpha, green * alpha, blue * alpha, alpha];
    let luma = premultiplied[0] * 0.299 + premultiplied[1] * 0.587 + premultiplied[2] * 0.114;
    let coverage = (alpha * coverage).powf(1.0 + luma * (1.0 / 2.2 - 1.0));
    premultiplied.map(|channel| channel * coverage * 255.0)
}

async fn distance_fields_become_edges(backend: Backends) {
    let mut stage = Stage::new(backend).await;
    let texels = [
        [0, 0, 0, 255],
        [100, 100, 100, 255],
        [130, 130, 130, 255],
        [150, 150, 150, 255],
        [255, 255, 255, 255],
        // Of different channels, the one in the middle counts.
        [255, 0, 140, 255],
        [110, 250, 10, 255],
        // And alpha, if it is smaller.
        [200, 200, 200, 120],
    ];
    let descriptor = TextureDescriptor {
        style: NEAREST,
        alpha_mode: AlphaMode::Premultiplied,
        ..TextureDescriptor::new(8, 1)
    };
    let pixels = texels.as_flattened().to_vec();
    let field = stage.builder.textures.create(descriptor, pixels).unwrap();
    for (color, scale) in [
        ([1.0, 1.0, 1.0, 1.0], 1.0),
        ([0.0, 0.0, 0.0, 1.0], 1.0),
        ([1.0, 0.0, 0.0, 0.6], 1.0),
        ([0.2, 0.8, 1.0, 1.0], 2.0),
    ] {
        let mut node = stage.builder.node();
        node.transform = Matrix::new(scale, 0.0, 0.0, scale, 0.0, 0.0);
        let range = 3.0;
        let extras = [range; 4].map(f32::to_ne_bytes);
        let element = ElementDesc {
            material: MaterialId::DISTANCE_FIELD,
            extras: extras.as_flattened(),
            color: rpixi_core::interface::ElementColor::Uniform(color),
            ..sprite(0, [0.0, 0.0, 8.0 / scale, 1.0 / scale], field)
        };
        stage.write(|writer| draw(writer, node, &[element]));
        let image = stage.capture(8, 1).await;
        for (x, texel) in (0..).zip(texels) {
            let expected = covered(texel, range * scale, color);
            let found = premultiplied(pixel(&image, x, 0));
            let is_near = |(a, b): (f32, f32)| (a - b).abs() < 1.5;
            assert!(
                found.into_iter().zip(expected).all(is_near),
                "{found:?}, {expected:?}"
            );
        }
    }
}

const FONT: &str = "info face=\"Fields\" size=10
common lineHeight=12 base=10
page id=0 file=\"fields.png\"
distanceField fieldType=msdf distanceRange=4
";

/// A font in which the letters from A to F are squares.
fn add_fields(play: &mut Play) {
    let mut pixels = vec![0; 64 * 16 * 4];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((index % 64) as f32 + 0.5, (index / 64) as f32 + 0.5);
        let distance = |at: f32| 4.0 - (at - 8.0).abs();
        let value = distance(x % 16.0).min(distance(y)) / 4.0 + 0.5;
        let value = (value.clamp(0.0, 1.0) * 255.0) as u8;
        *pixel = [value, value, value, 255];
    }
    let mut file = FONT.to_owned();
    for (index, letter) in ('A'..='F').enumerate() {
        let (id, x) = (u32::from(letter), index % 4 * 16);
        file +=
            &format!("char id={id} x={x} y=0 width=16 height=16 xoffset=0 yoffset=0 xadvance=12\n");
    }
    let textures = &mut play.scene.textures;
    let page = textures
        .create(TextureDescriptor::new(64, 16), pixels)
        .unwrap();
    let data = BitmapFontData::parse(&file).unwrap();
    let mut library = play.scene.resources.get_mut::<BitmapFontLibrary>().unwrap();
    library.add(["Fields"], &data, vec![page.into()], textures);
}

async fn texts_with_distance_fields_keep_their_resources(backend: Backends) {
    let mut play = Play::new(backend).await;
    play.scene.resources.insert(BitmapFontLibrary::new());
    add_fields(&mut play);
    let style = TextStyle {
        font_family: vec!["Fields".to_owned()],
        font_size: 40.0,
        ..BitmapText::default_style()
    };
    let node = play.add(BitmapText::new("A", style));
    let image = play.capture().await;
    // The square is 8 units wide, which is 32 pixels. The base line moves it by 2 units.
    let row = |x: u32| pixel(&image, x, 40)[3];
    assert_eq!([10, 20, 44, 54].map(row), [0, 255, 255, 0]);
    let edge: f32 = (0..64).map(|x| f32::from(row(x)) / 255.0).sum();
    assert!((edge - 32.0).abs() < 1.5, "{edge} pixels");

    let live = |play: &Play| {
        let stats = play.renderer.stats();
        (stats.live_textures, stats.live_buffers)
    };
    let before = live(&play);
    for text in ["B", "CA", "DEF"] {
        play.scene
            .view_mut::<BitmapText>(node)
            .unwrap()
            .set_text(text);
        let stats = play.stats().await;
        assert_eq!(stats.draw_calls, 1);
        assert_eq!(live(&play), before);
    }
    play.scene.destroy(node).unwrap();
    assert_eq!(play.stats().await.draw_calls, 0);
    assert!(live(&play) <= before);
}

/// Bitmap texts with and without colors of their own.
fn add_texts(play: &mut Play) -> Vec<NodeId> {
    let texts = [("Hamburg", style(20.0)), ("Ag😀", outlined())];
    let nodes: Vec<_> = texts
        .into_iter()
        .map(|(text, style)| play.add(BitmapText::new(text, style)))
        .collect();
    play.scene.set_position(nodes[1], [4.0, 40.0]).unwrap();
    nodes
}

async fn texts_fade_evenly(backend: Backends) {
    let mut play = Play::new(backend).await;
    add_fonts(&mut play);
    let nodes = add_texts(&mut play);
    let whole = play.capture().await;
    let ink = whole
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 0);
    assert!(ink.count() > 500);
    for node in nodes {
        play.scene.set_alpha(node, 0.5).unwrap();
    }
    let half = play.capture().await;
    let pixels = |image: &CapturedImage| image.pixels.as_chunks::<4>().0.to_vec();
    for (whole, half) in pixels(&whole).into_iter().zip(pixels(&half)) {
        let channels = premultiplied(whole).into_iter().zip(premultiplied(half));
        for (whole, half) in channels {
            // Half a unit is lost when the image is read.
            assert!((half - whole / 2.0).abs() <= 1.5, "{whole} and {half}");
        }
    }
}

fn different(a: &CapturedImage, b: &CapturedImage) -> usize {
    let pairs = a.pixels.iter().zip(&b.pixels);
    pairs.filter(|(a, b)| a.abs_diff(**b) > 1).count()
}

async fn texts_come_back_with_a_new_device(backend: Backends) {
    let device = Device::new();
    let options = RendererOptions {
        screen: device.screen(),
        width: 4.0,
        height: 4.0,
        ..options(backend)
    };
    let mut play = Play::with(WgpuRenderer::new(options).await.unwrap());
    add_fonts(&mut play);
    let nodes = add_texts(&mut play);
    let mut before = play.capture().await;

    for new_text in [None, Some("new x😀")] {
        #[cfg(not(target_arch = "wasm32"))]
        device.lose(&play.renderer);
        #[cfg(target_arch = "wasm32")]
        let extension = device.lose(&play.renderer).await;
        // Meanwhile, letters are added to the font.
        if let Some(text) = new_text {
            for node in &nodes {
                play.scene
                    .view_mut::<BitmapText>(*node)
                    .unwrap()
                    .set_text(text);
            }
            play.update();
            let mut frame = play.scene.render_frame().unwrap();
            assert!(
                rpixi_core::interface::Renderer::upload(&mut play.renderer, &mut frame).is_err()
            );
        }
        #[cfg(target_arch = "wasm32")]
        restore(extension).await;
        play.renderer.reopen(device.screen()).await.unwrap();
        let after = play.capture().await;
        if new_text.is_some() {
            assert!(different(&before, &after) > 100);
            let mut other = Play::new(backend).await;
            add_fonts(&mut other);
            let nodes = add_texts(&mut other);
            // Glyphs are at the same place in the font then, which makes a difference for its mipmaps.
            other.update();
            for node in nodes {
                let view = other.scene.view_mut::<BitmapText>(node).unwrap();
                view.set_text(new_text.unwrap_or_default());
            }
            before = other.capture().await;
        }
        assert_eq!(different(&before, &after), 0);
    }
}

fn change_text(random: &mut Random, text: &mut BitmapText) {
    match random.below(6) {
        0 => text.set_text(random.pick(&["", "Hamburg", "new 123", "Ag😀"])),
        1 => text.style_mut().font_size = random.pick(&[12.0, 20.0, 30.0]),
        2 => text.style_mut().fill.color = random.pick(&[[1.0; 3], [1.0, 0.0, 0.5]]),
        3 => text.style_mut().letter_spacing = random.pick(&[0.0, 4.0]),
        4 => text.set_style(outlined()),
        _ => text.set_style(style(24.0)),
    }
}

/// Two scenes with the same changes, one of which loses its device all the time.
async fn changed_texts_survive_losses(backend: Backends) {
    for seed in 0..4 {
        let device = Device::new();
        let options = RendererOptions {
            screen: device.screen(),
            width: 4.0,
            height: 4.0,
            ..options(backend)
        };
        let mut play = Play::with(WgpuRenderer::new(options).await.unwrap());
        let mut other = Play::new(backend).await;
        add_fonts(&mut play);
        add_fonts(&mut other);
        let nodes = [add_texts(&mut play), add_texts(&mut other)];
        let (mut random, mut same) = (Random::new(seed), Random::new(seed));
        for step in 0..8 {
            if step % 3 == seed as usize % 3 {
                #[cfg(not(target_arch = "wasm32"))]
                device.lose(&play.renderer);
                #[cfg(target_arch = "wasm32")]
                restore(device.lose(&play.renderer).await).await;
                play.renderer.reopen(device.screen()).await.unwrap();
            }
            let mut images = Vec::new();
            for (play, nodes, random) in [
                (&mut play, &nodes[0], &mut random),
                (&mut other, &nodes[1], &mut same),
            ] {
                let node = random.pick(nodes);
                change_text(random, play.scene.view_mut::<BitmapText>(node).unwrap());
                images.push(play.capture().await);
            }
            assert_eq!(different(&images[0], &images[1]), 0, "{seed}, {step}");
        }
    }
}

on_all_backends!(
    changed_texts_survive_losses,
    distance_fields_become_edges,
    texts_with_distance_fields_keep_their_resources,
    texts_fade_evenly,
    texts_come_back_with_a_new_device,
);

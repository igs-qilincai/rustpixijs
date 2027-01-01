//! Texts from `rpixi-text`, and the material for distance fields.
//!
//! Ported from PixiJS v8.24.0 src/scene/text-bitmap/__tests__/BitmapText.test.ts, the case about the shader of distance
//! fields.

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    AlphaMode, BlendMode, CapturedImage, Effects, ElementDesc, Mask, MaskChannel, MaskMethod,
    MaterialId, NodeId, NodeKind, TextureDescriptor,
};
use rpixi_core::math::Matrix;
use rpixi_render::filter::BlurFilter;
use rpixi_render::wgpu::Backends;
use rpixi_render::{RendererOptions, WgpuRenderer};
use rpixi_text::atlas::GlyphAtlas;
use rpixi_text::bitmap_font::BitmapFontData;
use rpixi_text::bitmap_library::BitmapFontLibrary;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::style::{DropShadow, FillStyle, StrokeStyle, TextStyle};
use rpixi_text::text::Text;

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
    play.scene.resources.insert(GlyphAtlas::new());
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
    for (color, [width, height], range) in [
        ([1.0, 1.0, 1.0, 1.0], [1.0, 1.0], 3.0),
        ([0.0, 0.0, 0.0, 1.0], [1.0, 1.0], 3.0),
        ([1.0, 0.0, 0.0, 0.6], [1.0, 1.0], 3.0),
        ([0.2, 0.8, 1.0, 1.0], [2.0, 2.0], 3.0),
        // So small that only what is not near an edge is empty or full.
        ([1.0, 1.0, 1.0, 1.0], [1.0, 1.0], 0.5),
        // The mean of both directions counts.
        ([1.0, 1.0, 1.0, 1.0], [3.0, 1.0], 1.5),
    ] {
        let mut node = stage.builder.node();
        node.transform = Matrix::new(width, 0.0, 0.0, height, 0.0, 0.0);
        let extras = [range; 4].map(f32::to_ne_bytes);
        let element = ElementDesc {
            material: MaterialId::DISTANCE_FIELD,
            extras: extras.as_flattened(),
            color: rpixi_core::interface::ElementColor::Uniform(color),
            ..sprite(0, [0.0, 0.0, 8.0 / width, 1.0 / height], field)
        };
        stage.write(|writer| draw(writer, node, &[element]));
        let image = stage.capture(8, 1).await;
        for (x, texel) in (0..).zip(texels) {
            let expected = covered(texel, range * (width + height) / 2.0, color);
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

async fn distance_fields_follow_their_node_and_group(backend: Backends) {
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
    play.scene.set_position(node, [0.4, -0.3]).unwrap();
    assert!(different(&play.capture().await, &image) > 0);
    play.scene.set_round_pixels(node, true).unwrap();
    assert_eq!(different(&play.capture().await, &image), 0);

    play.scene.set_alpha(node, 0.5).unwrap();
    let expected = covered([255; 4], 16.0, [1.0, 1.0, 1.0, 0.5])[3];
    for is_group in [false, true] {
        play.scene.set_render_group(node, is_group).unwrap();
        let alpha = f32::from(play.pixel(30, 40).await[3]);
        assert!((alpha - expected).abs() < 1.5, "{alpha}, {expected}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Bitmap,
    Text,
}

/// Texts with and without colors of their own.
fn add_texts(play: &mut Play, kind: Kind) -> Vec<NodeId> {
    let mut nodes = Vec::new();
    for (text, style, y) in [("Hamburg", style(20.0), 0.0), ("Ag😀", outlined(), 24.0)] {
        let node = match kind {
            Kind::Bitmap => play.add(BitmapText::new(text, style)),
            Kind::Text => play.add(Text::new(text, style)),
        };
        play.scene.set_position(node, [4.0, y]).unwrap();
        nodes.push(node);
    }
    nodes
}

fn change(play: &mut Play, node: NodeId, change: impl FnOnce(&mut String, &mut TextStyle)) {
    macro_rules! apply {
        ($view:expr) => {{
            let view = $view;
            let mut text = view.text().to_owned();
            change(&mut text, view.style_mut());
            view.set_text(text);
        }};
    }
    if play.scene.view::<Text>(node).is_some() {
        apply!(play.scene.view_mut::<Text>(node).unwrap());
    } else {
        apply!(play.scene.view_mut::<BitmapText>(node).unwrap());
    }
}

async fn texts_fade_evenly(backend: Backends) {
    for kind in [Kind::Bitmap, Kind::Text] {
        let mut play = Play::new(backend).await;
        add_fonts(&mut play);
        let nodes = add_texts(&mut play, kind);
        fade(&mut play, nodes).await;
    }
}

/// In the middle between two pixels, all letters go to the same side. PixiJS only has one rectangle for all of them.
async fn letters_are_rounded_together(backend: Backends) {
    let mut play = Play::new(backend).await;
    add_fonts(&mut play);
    let node = play.add(Text::new("Hamburg", style(18.0)));
    play.scene.set_round_pixels(node, true).unwrap();
    for step in 0..24 {
        let [x, y] = [step as f32, step as f32 * 3.0];
        play.scene.set_position(node, [x, y]).unwrap();
        let expected = play.capture().await;
        play.scene.set_position(node, [x - 0.5, y - 0.5]).unwrap();
        assert_eq!(different(&play.capture().await, &expected), 0, "{step}");
    }
}

/// Stroke, shadow and fill cover each other, and so do the letters.
async fn overlapping_texts_fade_evenly(backend: Backends) {
    for letter_spacing in [0.0, -4.0] {
        let mut play = Play::new(backend).await;
        add_fonts(&mut play);
        let style = TextStyle {
            drop_shadow: Some(DropShadow {
                color: [0.0, 0.6, 0.2],
                ..DropShadow::default()
            }),
            letter_spacing,
            ..outlined()
        };
        let node = play.add(Text::new("Ag😀", style));
        // Each letter is drawn on its own, until the text becomes transparent.
        let before = play.stats().await;
        fade(&mut play, vec![node]).await;
        let after = play.stats().await;
        assert_eq!((before.draw_calls, after.draw_calls), (1, 1));
    }
}

/// Neither pictures nor letters are made or uploaded again if only the alpha changes.
async fn fading_texts_only_upload_their_alpha(backend: Backends) {
    let mut play = Play::new(backend).await;
    add_fonts(&mut play);
    let plain = TextStyle {
        drop_shadow: Some(DropShadow::default()),
        ..style(20.0)
    };
    let nodes = [plain, outlined()].map(|style| play.add(Text::new("Ag😀", style)));
    play.stats().await;
    for (index, alpha) in [0.5, 0.25, 1.0, 0.0, 0.75, 1.0, 0.5]
        .into_iter()
        .enumerate()
    {
        for node in nodes {
            play.scene.set_alpha(node, alpha).unwrap();
        }
        let stats = play.stats().await;
        // The letters with a shadow become a picture when they become transparent.
        assert_eq!(stats.texture_uploads > 0, index == 0, "{alpha}");
        assert_eq!(stats.glyph_rasterizations > 0, index == 0, "{alpha}");
        assert!(index == 0 || stats.uploaded_bytes < 4096, "{stats:?}");
    }
}

async fn fade(play: &mut Play, nodes: Vec<NodeId>) {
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

async fn shadows_only_change_what_they_cover(backend: Backends) {
    let mut play = Play::new(backend).await;
    add_fonts(&mut play);
    let plain = TextStyle {
        fill: FillStyle {
            color: [0.2, 0.4, 1.0],
            ..FillStyle::default()
        },
        ..style(40.0)
    };
    let node = play.add(Text::new("Ag", plain));
    let without = play.capture().await;
    for (blur, alpha, reach) in [(0.0, 1.0, 0), (4.0, 1.0, 6), (0.0, 0.5, 0)] {
        let shadow = DropShadow {
            color: [1.0, 0.0, 0.0],
            alpha,
            blur,
            angle: 0.0,
            distance: 7.0,
        };
        change(&mut play, node, |_, style| style.drop_shadow = Some(shadow));
        let with = play.capture().await;
        let size = with.width as i32;
        let alpha_at = |x: i32, y: i32| {
            let inside = (0..size).contains(&x) && (0..size).contains(&y);
            if inside {
                pixel(&without, x as u32, y as u32)[3]
            } else {
                0
            }
        };
        let mut full = 0;
        for (x, y) in (0..size).flat_map(|y| (0..size).map(move |x| (x, y))) {
            let [before, after] = [&without, &with].map(|image| pixel(image, x as u32, y as u32));
            let around = (-reach..=reach)
                .flat_map(|dy| (-reach..=reach).map(move |dx| (x - 7 + dx, y + dy)))
                .map(|(x, y)| alpha_at(x, y));
            let (least, most) = around.fold((255, 0), |(least, most), alpha| {
                (least.min(alpha), most.max(alpha))
            });
            let is_same = before.iter().zip(after).all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(
                is_same || (most > 0 && before[3] < 255),
                "{x}, {y}: {before:?}, {after:?}"
            );
            if least == 255 && before[3] == 0 {
                full += 1;
                let expected = [255, 0, 0, (alpha * 255.0) as u8];
                let is_near = |(a, b): (u8, u8)| a.abs_diff(b) <= 1;
                assert!(after.into_iter().zip(expected).all(is_near), "{after:?}");
            }
        }
        assert!(reach > 0 || full > 100, "{full}");
    }
}

fn different(a: &CapturedImage, b: &CapturedImage) -> usize {
    let pairs = a.pixels.iter().zip(&b.pixels);
    pairs.filter(|(a, b)| a.abs_diff(**b) > 1).count()
}

async fn texts_come_back_with_a_new_device(backend: Backends) {
    for kind in [Kind::Bitmap, Kind::Text] {
        come_back(backend, kind).await;
    }
}

/// Also ported from src/scene/text/__tests__/Text.test.ts, the cases about a lost context and a lost device.
async fn come_back(backend: Backends, kind: Kind) {
    let device = Device::new();
    let options = RendererOptions {
        screen: device.screen(),
        width: 4.0,
        height: 4.0,
        ..options(backend)
    };
    let mut play = Play::with(WgpuRenderer::new(options).await.unwrap());
    add_fonts(&mut play);
    let nodes = add_texts(&mut play, kind);
    let mut before = play.capture().await;

    for new_text in [None, Some("new x😀")] {
        #[cfg(not(target_arch = "wasm32"))]
        device.lose(&play.renderer);
        #[cfg(target_arch = "wasm32")]
        let extension = device.lose(&play.renderer).await;
        // Meanwhile, letters are added to the font.
        if let Some(text) = new_text {
            for node in &nodes {
                change(&mut play, *node, |old, _| text.clone_into(old));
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
            let nodes = add_texts(&mut other, kind);
            // Glyphs are at the same place in the font then, which makes a difference for its mipmaps.
            other.update();
            for node in nodes {
                change(&mut other, node, |old, _| {
                    new_text.unwrap_or_default().clone_into(old);
                });
            }
            before = other.capture().await;
        }
        assert_eq!(different(&before, &after), 0);
    }
}

/// Everything that an image shows, but only where `is_shown` says so.
fn only(image: &CapturedImage, is_shown: impl Fn(u32, u32) -> bool) -> CapturedImage {
    let mut image = image.clone();
    let places = (0..image.height).flat_map(|y| (0..image.width).map(move |x| (x, y)));
    for (pixel, (x, y)) in image.pixels.as_chunks_mut::<4>().0.iter_mut().zip(places) {
        if !is_shown(x, y) {
            *pixel = [0; 4];
        }
    }
    image
}

async fn masks_hide_parts_of_texts(backend: Backends) {
    for kind in [Kind::Bitmap, Kind::Text] {
        for is_rectangle in [false, true] {
            let mut play = Play::new(backend).await;
            add_fonts(&mut play);
            let texts = add_texts(&mut play, kind);
            let node = play.scene.create(NodeKind::Container);
            play.scene.add_child(play.root, node).unwrap();
            for text in texts {
                play.scene.add_child(node, text).unwrap();
            }
            let alone = play.capture().await;
            let shape = Graphics::new();
            shape.rect(10.0, 8.0, 20.0, 40.0).fill(0xffffff);
            if !is_rectangle {
                shape.rect(40.0, 8.0, 20.0, 40.0).fill(0xffffff);
            }
            let shape = play.add(shape);
            play.scene.set_mask(node, Some(Mask::new(shape))).unwrap();
            let expected = only(&alone, |x, y| {
                let is_inside = (10..30).contains(&x) || !is_rectangle && (40..60).contains(&x);
                is_inside && (8..48).contains(&y)
            });
            assert!(different(&expected, &alone) > 100);
            let shown = play.capture().await;
            assert_eq!(different(&shown, &expected), 0, "{kind:?}, {is_rectangle}");
        }
    }
}

/// As with everything that is not a sprite, the boxes of the letters count, unless the mask is an alpha mask.
async fn texts_can_be_masks(backend: Backends) {
    for kind in 0..3 {
        let mut play = Play::new(backend).await;
        add_fonts(&mut play);
        let text = match kind {
            0 => play.add(BitmapText::new("Ag", style(40.0))),
            1 => play.add(Text::new("Ag", style(40.0))),
            _ => {
                add_fields(&mut play);
                let style = TextStyle {
                    font_family: vec!["Fields".to_owned()],
                    ..style(40.0)
                };
                play.add(BitmapText::new("AB", style))
            }
        };
        let alone = play.capture().await;
        let bounds = play.scene.local_bounds(text).unwrap();
        let within_bounds = only(&alone, |x, y| {
            (x as f32) < bounds.max_x && (y as f32) < bounds.max_y
        });
        let red = Graphics::new();
        red.rect(0.0, 0.0, 100.0, 100.0).fill(0xff0000);
        let red = play.add(red);
        for (method, inverse) in [
            (None, false),
            (None, true),
            (Some(MaskMethod::Alpha), false),
            (Some(MaskMethod::Alpha), true),
        ] {
            let mask = Mask {
                method,
                inverse,
                channel: MaskChannel::Alpha,
                ..Mask::new(text)
            };
            play.scene.set_mask(red, Some(mask)).unwrap();
            let shown = play.capture().await;
            let mut outside = 0;
            // An alpha mask ends where its bounds do, which some letters cross by a fraction of a pixel.
            let letters = if method.is_some() && !inverse {
                &within_bounds
            } else {
                &alone
            };
            let pairs = letters.pixels.iter().zip(&shown.pixels).skip(3).step_by(4);
            for (letter, shown) in pairs {
                let covered = if inverse { 255 - shown } else { *shown };
                if method.is_some() {
                    assert!(letter.abs_diff(covered) <= 1, "{letter}, {covered}");
                } else {
                    assert!(covered == 255 || *letter == 0 && covered == 0);
                    outside += usize::from(*letter == 0 && covered == 255);
                }
            }
            assert!(method.is_some() || outside > 100, "{outside}");
        }
    }
}

fn change_text(random: &mut Random, play: &mut Play, node: NodeId) {
    change(play, node, |text, style| match random.below(6) {
        0 => random
            .pick(&["", "Hamburg", "new 123", "Ag😀"])
            .clone_into(text),
        1 => style.font_size = random.pick(&[12.0, 20.0, 30.0]),
        2 => style.fill.color = random.pick(&[[1.0; 3], [1.0, 0.0, 0.5]]),
        3 => style.letter_spacing = random.pick(&[0.0, 4.0]),
        4 => *style = outlined(),
        _ => *style = self::style(24.0),
    });
    let alpha = random.pick(&[1.0, 1.0, 0.5]);
    play.scene.set_alpha(node, alpha).unwrap();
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
        let kind = [Kind::Bitmap, Kind::Text][seed as usize % 2];
        let nodes = [add_texts(&mut play, kind), add_texts(&mut other, kind)];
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
                change_text(random, play, node);
                images.push(play.capture().await);
            }
            assert_eq!(different(&images[0], &images[1]), 0, "{seed}, {step}");
        }
    }
}

/// Ported from PixiJS v8.24.0 src/scene/__tests__/secondRenderer.test.ts, the case about a text.
async fn another_renderer_draws_the_same_texts(backend: Backends) {
    for kind in [Kind::Bitmap, Kind::Text] {
        let mut play = Play::new(backend).await;
        add_fonts(&mut play);
        add_texts(&mut play, kind);
        let before = play.capture().await;
        assert!(before.pixels.iter().any(|channel| *channel > 0));
        play.renderer = Play::new(backend).await.renderer;
        assert_eq!(different(&before, &play.capture().await), 0);
    }
}

/// Ported from PixiJS v8.24.0 src/scene/__tests__/roundPixels.test.ts, the case about texts.
/// The letters of a `BitmapText` are rounded one by one, as there.
async fn texts_lie_on_whole_pixels_if_the_renderer_rounds(backend: Backends) {
    for round_pixels in [false, true] {
        let options = RendererOptions {
            round_pixels,
            ..options(backend)
        };
        let mut play = Play::with(WgpuRenderer::new(options).await.unwrap());
        add_fonts(&mut play);
        let node = play.add(Text::new("Hamburg", style(20.0)));
        let mut images = Vec::new();
        for position in [[4.0, 5.0], [4.3, 4.7]] {
            play.scene.set_position(node, position).unwrap();
            images.push(play.capture().await);
        }
        assert_eq!(different(&images[0], &images[1]) == 0, round_pixels);
    }
}

/// Filters and blend modes that read the backdrop see a text as a whole, whether it consists of letters or not.
async fn effects_apply_to_whole_texts(backend: Backends) {
    let blur = BlurFilter::new(2.0).filter();
    for (blend, filter) in [
        (BlendMode::Difference, None),
        (BlendMode::Overlay, None),
        (BlendMode::Normal, Some(blur.clone())),
        (BlendMode::ColorBurn, Some(blur)),
    ] {
        let mut images = Vec::new();
        for is_picture in [false, true] {
            // Part of the text has nothing behind it.
            let mut play = Play::new(backend).await;
            add_fonts(&mut play);
            let graphics = Graphics::new();
            graphics
                .rect(0.0, 0.0, 60.0, 64.0)
                .fill(0x3080c0)
                .rect(20.0, 10.0, 200.0, 12.0)
                .fill(0xe0a020);
            play.add(graphics);
            let colored = TextStyle {
                fill: FillStyle {
                    color: [0.8, 0.5, 0.2],
                    ..FillStyle::default()
                },
                ..style(24.0)
            };
            let mut text = Text::new("Hamburg", colored);
            if is_picture {
                text.set_texture_style(NEAREST);
            }
            let node = play.add(text);
            play.scene.set_blend(node, blend).unwrap();
            let effects = Effects {
                filters: filter.clone().map(|filter| [filter].into()),
                ..Effects::default()
            };
            play.scene.set_effects(node, effects).unwrap();
            let mut shown = play.capture().await;
            play.scene.set_visible(node, false).unwrap();
            assert!(different(&shown, &play.capture().await) > 100);
            // Where little can be seen, rounding changes the colors of a capture a lot.
            for pixel in shown.pixels.as_chunks_mut::<4>().0 {
                let alpha = f32::from(pixel[3]) / 255.0;
                for channel in &mut pixel[..3] {
                    *channel = (f32::from(*channel) * alpha).round() as u8;
                }
            }
            images.push(shown);
        }
        assert_eq!(different(&images[0], &images[1]), 0, "{blend:?}");
    }
}

on_all_backends!(
    another_renderer_draws_the_same_texts,
    changed_texts_survive_losses,
    distance_fields_become_edges,
    distance_fields_follow_their_node_and_group,
    effects_apply_to_whole_texts,
    fading_texts_only_upload_their_alpha,
    letters_are_rounded_together,
    masks_hide_parts_of_texts,
    overlapping_texts_fade_evenly,
    shadows_only_change_what_they_cover,
    texts_with_distance_fields_keep_their_resources,
    texts_can_be_masks,
    texts_fade_evenly,
    texts_come_back_with_a_new_device,
    texts_lie_on_whole_pixels_if_the_renderer_rounds,
);

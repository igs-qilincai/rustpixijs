//! Texts whose style has filters, which the application applies.

use std::rc::Rc;

use rpixi::app::Context;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    CapturedImage, Effects, Filter, FilterProgram, FilterResolution, NodeId, Shader,
};
use rpixi_render::filter::{AlphaFilter, BlurFilter, fragment_source};
use rpixi_render::wgpu::Backends;
use rpixi_text::font::FontDescriptor;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::device::Device;
use crate::drawing::on_all_backends;
use crate::support::Log;

const SIZE: (u32, u32) = (120, 60);

fn add_text(cx: &mut Context<'_>, text: &str) -> NodeId {
    const FONT: &[u8] = include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestSans.ttf");
    cx.with_fonts(|fonts| {
        if fonts.is_empty() {
            let descriptor = FontDescriptor::default();
            fonts.add(FONT.to_vec(), &descriptor).unwrap();
        }
    });
    let style = TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned()],
        font_size: 30.0,
        ..TextStyle::default()
    };
    let node = cx.scene.create_view(Text::new(text, style));
    cx.scene.add_child(cx.app.stage(), node).unwrap();
    cx.scene.set_position(node, (20.0, 10.0)).unwrap();
    node
}

fn change(cx: &mut Context<'_>, node: NodeId, change: impl FnOnce(&mut Text)) {
    change(cx.scene.view_mut(node).unwrap());
}

impl Device {
    async fn image(&mut self, node: NodeId) -> CapturedImage {
        self.picture(node, SIZE.0, SIZE.1).await.unwrap()
    }
}

fn alphas(image: &CapturedImage) -> Vec<u8> {
    image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3])
        .collect()
}

/// How many pixels are something else than half as opaque as in `plain`.
fn not_half(image: &CapturedImage, plain: &CapturedImage) -> usize {
    let (image, plain) = (alphas(image), alphas(plain));
    assert!(plain.iter().filter(|alpha| **alpha > 200).count() > 100);
    let pairs = image.into_iter().zip(plain);
    pairs
        .filter(|(alpha, plain)| (i32::from(*alpha) * 2 - i32::from(*plain)).abs() > 2)
        .count()
}

async fn filters_of_a_style_are_there_from_the_first_picture_on(backends: Backends) {
    let mut device = Device::new(backends).await;
    let (text, runs) = device.app.with(|cx| {
        let node = add_text(cx, "HI lo");
        let runs = Log::default();
        let log = runs.clone();
        let run = Box::new(move |_: &mut _, _: &_| log.add(()));
        cx.scene.set_on_render(node, Some(run)).unwrap();
        (node, runs)
    });
    let plain = device.image(text).await;
    assert_eq!(runs.take().len(), 1);

    let half = AlphaFilter::new(0.5);
    device.app.with(|cx| {
        change(cx, text, |text| {
            text.style_mut().filters = Some(Rc::new([half.filter()]));
        });
    });
    let filtered = device.image(text).await;
    assert_eq!(not_half(&filtered, &plain), 0);
    assert_eq!(runs.take().len(), 1);
    // Nothing is drawn again.
    assert!(device.image(text).await.pixels == filtered.pixels);

    // A filter that is off changes nothing.
    device.app.with(|cx| {
        change(cx, text, |text| {
            let off = Filter {
                enabled: false,
                ..half.filter()
            };
            text.style_mut().filters = Some(Rc::new([off]));
        });
    });
    assert!(device.image(text).await.pixels == plain.pixels);

    // In the place of the picture before it, and in another one.
    for new_text in ["HL lo", "longer"] {
        let set = |cx: &mut Context<'_>, filters: bool| {
            change(cx, text, |text| {
                text.set_text(new_text);
                let filters = filters.then(|| Rc::new([half.filter()]) as Rc<[_]>);
                text.style_mut().filters = filters;
            });
        };
        device.app.with(|cx| set(cx, true));
        let filtered = device.image(text).await;
        device.app.with(|cx| set(cx, false));
        let plain = device.image(text).await;
        assert_eq!(not_half(&filtered, &plain), 0, "{new_text}");
        device.app.with(|cx| set(cx, true));
        assert_eq!(not_half(&device.image(text).await, &plain), 0, "{new_text}");
    }
    device.app.with(|cx| {
        let renderer = cx.app.wgpu().unwrap();
        assert_eq!(renderer.gpu().take_errors(), [""; 0]);
    });
}

async fn blurred_texts_have_enough_room(backends: Backends) {
    let mut device = Device::new(backends).await;
    let blur = BlurFilter::new(4.0);
    let text = device.app.with(|cx| {
        let node = add_text(cx, "HI");
        change(cx, node, |text| {
            text.style_mut().filters = Some(Rc::new([blur.filter()]));
        });
        node
    });
    let image = device.image(text).await;
    let alphas = alphas(&image);
    let column = |x: u32| {
        let pixels = (0..SIZE.1).map(|y| alphas[(y * SIZE.0 + x) as usize]);
        pixels.max().unwrap()
    };
    // The H begins at about 22, and nothing is cut off on the way to where the blur ends.
    let edge: Vec<u8> = (10..26).map(column).collect();
    assert!(edge.is_sorted(), "{edge:?}");
    assert!(edge[0] < 3 && edge[8] > 10 && edge[15] > 60, "{edge:?}");
}

async fn filtered_texts_come_back_with_a_new_device(backends: Backends) {
    let mut device = Device::new(backends).await;
    let blur = BlurFilter::new(2.0);
    let (first, second) = device.app.with(|cx| {
        let nodes = ["first", "second"].map(|name| {
            let node = add_text(cx, name);
            change(cx, node, |text| {
                text.style_mut().filters = Some(Rc::new([blur.filter()]));
            });
            node
        });
        cx.scene.set_position(nodes[1], (5.0, 30.0)).unwrap();
        (nodes[0], nodes[1])
    });
    let stage = device.app.with(|cx| cx.app.stage());
    let before = device.image(stage).await;
    for text in ["second", "other"] {
        device.lose();
        device.notice_loss().await;
        device
            .app
            .with(|cx| change(cx, second, |view| view.set_text(text)));
        device.recover().await;
        let after = device.image(stage).await;
        if text == "second" {
            assert!(after.pixels == before.pixels);
        } else {
            assert!(after.pixels != before.pixels);
            let first = device.image(first).await;
            assert!(alphas(&first).iter().filter(|alpha| **alpha > 100).count() > 50);
        }
    }
}

/// Shows the sizes that a filter is told. Blue means that the output begins at its origin.
fn probe(resolution: FilterResolution) -> Filter {
    let wgsl = "
        @fragment
        fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
            let is_at_origin = all(gfu.uOutputFrame.xy == vec2f(0.0));
            return vec4f(gfu.uGlobalFrame.zw / 1020.0, f32(is_at_origin), 1.0);
        }";
    let shader = Shader::new(fragment_source("probe", wgsl));
    Filter {
        resolution,
        ..Filter::new(FilterProgram::Shader(shader))
    }
}

/// Ported from PixiJS v8.24.0 src/filters/__tests__/FilterSystemStack.test.ts and FilterSystemResize.test.ts, the cases
/// about texts. There is no texture of the whole screen here, so that the filter of a text is told the size of its
/// picture.
async fn filters_of_texts_and_nodes_do_not_mix(backends: Backends) {
    let mut device = Device::new(backends).await;
    let half = AlphaFilter::new(0.5);
    let (text, rect) = device.app.with(|cx| {
        cx.resize(256.0, 256.0, 1.0);
        let text = add_text(cx, "Hello");
        change(cx, text, |text| {
            text.set_resolution(Some(2.0));
            text.style_mut().filters = Some(Rc::new([half.filter()]));
        });
        let graphics = Graphics::new();
        graphics.rect(0.0, 0.0, 301.0, 201.0).fill(0x44aaff);
        let rect = cx.scene.create_view(graphics);
        cx.scene.add_child(cx.app.stage(), rect).unwrap();
        let effects = Effects {
            filters: Some([probe(FilterResolution::Fixed(1.0))].into()),
            ..Effects::default()
        };
        cx.scene.set_effects(rect, effects).unwrap();
        (text, rect)
    });
    let stage = device.app.with(|cx| cx.app.stage());
    let mut textures = Vec::new();
    for (new_text, size) in [
        ("Hello", 256),
        ("World", 256),
        ("World", 347),
        ("Hello", 301),
        ("World", 256),
    ] {
        device.app.with(|cx| {
            cx.resize(size as f32, 256.0, 1.0);
            change(cx, text, |text| text.set_text(new_text));
        });
        let image = device.picture(stage, size, 256).await.unwrap();
        let width = (size as f32 / 4.0).round() as u8;
        let shown = image.pixels.as_chunks::<4>().0[0];
        assert!(
            shown[0].abs_diff(width) <= 1 && shown[1..] == [64, 255, 255],
            "{shown:?}"
        );
        device.app.with(|cx| {
            let renderer = cx.app.wgpu().unwrap();
            assert_eq!(renderer.gpu().take_errors(), [""; 0]);
            textures.push(renderer.stats().live_textures);
        });
    }
    assert_eq!(textures[1], textures[4]);

    device.app.with(|cx| cx.scene.destroy(rect).unwrap());
    for (trim, resolution) in [
        (false, FilterResolution::Inherit),
        (false, FilterResolution::Fixed(1.0)),
        (true, FilterResolution::Inherit),
    ] {
        device.app.with(|cx| {
            change(cx, text, |text| {
                let style = text.style_mut();
                style.trim = trim;
                style.filters = Some(Rc::new([probe(resolution)]));
            });
        });
        let image = device.image(text).await;
        let bounds = device.app.with(|cx| cx.scene.local_bounds(text).unwrap());
        // It has the resolution of the text, unless it wants another one.
        let scale = if resolution == FilterResolution::Inherit {
            2.0
        } else {
            1.0
        };
        let size = [bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y];
        let size = size.map(|length| if trim { length } else { length.ceil() } * scale);
        let shown = image.pixels.as_chunks::<4>().0[(SIZE.0 * 20 + 30) as usize];
        for (shown, size) in shown.into_iter().zip(size) {
            assert!(
                (f32::from(shown) * 4.0 - size).abs() <= 4.0,
                "{shown:?}, {size}"
            );
        }
        assert_eq!(shown[2..], [255, 255]);
    }
}

on_all_backends!(
    filters_of_texts_and_nodes_do_not_mix,
    filters_of_a_style_are_there_from_the_first_picture_on,
    blurred_texts_have_enough_room,
    filtered_texts_come_back_with_a_new_device,
);

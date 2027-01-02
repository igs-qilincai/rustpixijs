// Ported from PixiJS v8.24.0 examples/text_bitmap_split-text.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::BitmapFont;
use rpixi_core::interface::{FillStyle, NodeKind};
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::split_text::SplitBitmapText;
use rpixi_text::style::TextStyle;

use crate::common::{Ease, Repeat, Stagger, Timing};

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_bitmap_split-text", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const WORDS: &str = "Break apart text into characters, words, and/or lines for easy animation.";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let font = cx
        .app
        .assets
        .load::<Rc<BitmapFont>>("https://pixijs.com/assets/bitmap-font/desyrel.xml");
    let app = demo.clone();
    demo.wait_for(cx, font, move |cx, _| animate(cx, &app));
    Ok(())
}

fn animate(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let group = cx.scene.create(NodeKind::Container);
    cx.scene
        .set_position(group, [screen.width * 0.5, screen.height * 0.5])?;
    cx.scene.add_child(demo.stage(), group)?;
    let style = |ink: u32| TextStyle {
        font_family: vec!["Desyrel".into()],
        font_size: 60.,
        fill: FillStyle::new(ink, 1.),
        word_wrap: true,
        word_wrap_width: screen.width - 100.,
        ..BitmapText::default_style()
    };
    let base = cx
        .scene
        .create_view(BitmapText::new(WORDS, style(0xffffff)));
    cx.scene.set_alpha(base, 0.5)?;
    let split = SplitBitmapText::new(cx.scene, WORDS, style(0), Default::default())?;
    let size = cx.scene.size(base)?;
    for node in [base, split.node()] {
        cx.scene
            .set_position(node, [-size.x * 0.5, -size.y * 0.5])?;
        cx.scene.add_child(group, node)?;
    }

    let offsets = Stagger::Each(0.04);
    let count = split.chars().len();
    let chars: Vec<_> = split
        .chars()
        .iter()
        .enumerate()
        .map(|(i, &node)| {
            let time = Timing {
                delay: offsets.offset(i, count),
                ..Timing::new(0.7)
            };
            (node, cx.scene.position(node), time)
        })
        .collect();
    let cycle = Timing {
        repeat: Repeat::Forever,
        yoyo: true,
        ..Timing::new(0.7 + offsets.offset(count - 1, count))
    };
    let mut elapsed = 0.;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        elapsed += tick.delta_ms / 1000.;
        if let Some(phase) = cycle.at(elapsed) {
            for &(node, end, time) in &chars {
                let t = time.at(phase.time).map_or(0., |p| p.progress);
                let x = Ease::Power4Out.value(150., f64::from(end.x), t);
                cx.scene.set_position(node, [x as f32, end.y])?;
                cx.scene
                    .set_alpha(node, Ease::Power4Out.value(0., 1., t) as f32)?;
            }
        }
        Ok(())
    });
    Ok(())
}

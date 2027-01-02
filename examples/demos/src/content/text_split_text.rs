// Ported from PixiJS v8.24.0 examples/text_split-text.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::TAU;

use rpixi::app::{Context, UpdatePriority};
use rpixi_core::interface::{FillStyle, NodeKind};
use rpixi_core::math::Point;
use rpixi_text::split_text::SplitText;
use rpixi_text::style::TextStyle;

use crate::common::{Ease, Repeat, Stagger, Timing};

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("text_split-text", start).with_setup(Setup {
    background: "#1a1a2e",
    antialias: true,
    ..Setup::DEFAULT
});

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let scene = cx.scene.create(NodeKind::Container);
    cx.scene
        .set_position(scene, [screen.width * 0.5, screen.height * 0.5])?;
    cx.scene.add_child(demo.stage(), scene)?;
    let style = TextStyle {
        font_family: vec!["Arial".into()],
        font_size: 64.,
        font_weight: 700,
        fill: FillStyle::new("white", 1.),
        ..TextStyle::default()
    };
    let split = SplitText::new(cx.scene, "PixiJS SplitText", style, Default::default())?;
    let size = cx.scene.size(split.node())?;
    cx.scene
        .set_position(split.node(), [-size.x * 0.5, -size.y * 0.5])?;
    cx.scene.add_child(scene, split.node())?;

    let count = split.chars().len();
    let chars: Vec<_> = split
        .chars()
        .iter()
        .map(|&node| (node, cx.scene.position(node).x))
        .collect();
    let mut elapsed = 0.;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        elapsed += tick.delta_ms / 1000.;
        for (i, &(node, x)) in chars.iter().enumerate() {
            let [y, angle, alpha, scale] = pose(elapsed, i, count);
            cx.scene.set_position(node, [x, y as f32])?;
            cx.scene.set_rotation(node, angle as f32)?;
            cx.scene.set_alpha(node, alpha as f32)?;
            cx.scene.set_scale(node, Point::splat(scale as f32))?;
        }
        Ok(())
    });
    Ok(())
}

fn pose(elapsed: f64, index: usize, count: usize) -> [f64; 4] {
    let stagger = Stagger::Each(0.05);
    let entry = Timing {
        delay: stagger.offset(index, count),
        ..Timing::new(0.8)
    };
    let Some(progress) = entry.at(elapsed) else {
        return [0.; 4];
    };
    let ease = Ease::BackOut(1.7);
    let angle = ease.value(0., TAU, progress.progress);
    let alpha = ease.value(0., 1., progress.progress);
    // GSAP treats the Point-valued scale as a string and rounds it to four places.
    let scale = (ease.sample(progress.progress) * 1e4).round() / 1e4;
    let wave = Timing {
        delay: entry.duration
            + stagger.offset(count - 1, count)
            + Stagger::Each(0.08).offset(index, count),
        repeat: Repeat::Forever,
        yoyo: true,
        ..Timing::new(0.4)
    };
    let y = wave
        .at(elapsed)
        .map_or(0., |p| Ease::SineInOut.value(0., -20., p.progress));
    [y, angle, alpha, scale]
}

#[cfg(test)]
#[test]
fn scale_and_then_the_staggered_wave_match_gsap() {
    assert_eq!(pose(1. / 60., 0, 15), [0., 0.59793, 0.095163, 0.0952]);
    assert_eq!(pose(0.5, 1, 15), [0., 6.907055, 1.099292, 1.0993]);
    assert_eq!(pose(1.5, 14, 15)[1..], [(TAU * 1e6).round() / 1e6, 1., 1.]);
    assert_eq!(pose(99. / 60., 1, 15)[0], -1.473598);
    assert_eq!(pose(192. / 60., 14, 15)[0], -11.564345);
}

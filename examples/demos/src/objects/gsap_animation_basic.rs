// Ported from PixiJS v8.24.0 examples/gsap_animation_basic.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::FontAsset;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeKind, StrokeStyle};
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use super::gsap_animation_keyframe::shadow;
use crate::common::{Ease, Repeat, Stagger, Timing, random};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_animation_basic", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

pub(super) const FONT: &str = "https://pixijs.com/assets/webfont-loader/Grandstander-ExtraBold.ttf";

pub(super) fn style(font_size: f32) -> TextStyle {
    TextStyle {
        font_family: vec!["Grandstander ExtraBold".into()],
        font_size,
        fill: FillStyle::new("white", 1.0),
        ..TextStyle::default()
    }
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let load = cx.app.assets.load(FONT);
    let app = demo.clone();
    demo.wait_for(cx, load, move |cx, _: Rc<FontAsset>| add_words(cx, &app));
    Ok(())
}

fn add_words(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let screen = demo.screen();
    let wrapper = cx.scene.create(NodeKind::Container);
    cx.scene
        .set_position(wrapper, [screen.width / 2.0, screen.height / 2.0])?;
    let mut row = Vec::new();
    let mut spacing = 0.0;
    for word in ["PixiJS", "&", "GSAP", "💚"] {
        let group = cx.scene.create(NodeKind::Container);
        let text = cx.scene.create_view(Text::new(word, style(36.0)));
        let mut size = cx.scene.size(text)?;
        // The pinned Noto Color Emoji face covers this range (tests/demos.toml).
        // Chrome includes the outer pixel of a bitmap glyph in its ink bounds.
        // Round the panel out to cover it, leaving the text at its natural size.
        if word
            .chars()
            .all(|c| ('\u{1f000}'..='\u{1faff}').contains(&c))
        {
            size.x = size.x.ceil();
        }
        let shape = Graphics::new();
        shape
            .round_rect(-10.0, -10.0, size.x + 20.0, size.y + 20.0, 8.0)
            .fill(0xed427c)
            .stroke(StrokeStyle::new(2.0, "white"));
        let panel = cx.scene.create(shape);
        cx.scene.set_effects(panel, shadow())?;
        cx.scene.add_child(group, panel)?;
        cx.scene.add_child(group, text)?;
        cx.scene.set_pivot(group, [size.x / 2.0, size.y / 2.0])?;
        let x = spacing + size.x / 2.0;
        spacing += cx.scene.size(group)?.x + 10.0;
        let angle = random::range(demo.random(), -80.0, 80.0);
        cx.scene.set_position(group, [x, -100.0])?;
        cx.scene.set_alpha(group, 0.0)?;
        cx.scene.set_angle(group, angle as f32)?;
        cx.scene.add_child(wrapper, group)?;
        row.push((group, x, None));
    }
    cx.scene.set_pivot(wrapper, [spacing / 2.0, 0.0])?;
    cx.scene.add_child(demo.stage(), wrapper)?;

    let offsets = Stagger::Each(0.1);
    let cycle = Timing {
        repeat: Repeat::Forever,
        yoyo: true,
        repeat_delay: 1.0,
        ..Timing::new(1.0 + offsets.offset(row.len() - 1, row.len()))
    };
    let count = row.len();
    let app = demo.clone();
    let mut elapsed = 0.0;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        elapsed += tick.delta_ms / 1000.0;
        let Some(position) = cycle.at(elapsed) else {
            return Ok(());
        };
        for (index, (node, x, active)) in row.iter_mut().enumerate() {
            let phase = Timing {
                delay: offsets.offset(index, count),
                ..Timing::new(1.0)
            };
            // GSAP's staggered from() samples an angle during setup and
            // samples it again once, when the word starts its own tween.
            let at = phase.at(position.time);
            if at.is_some() && active.is_none() {
                *active = Some(random::range(app.random(), -80.0, 80.0));
            }
            let Some(angle) = *active else { continue };
            let (group, x) = (*node, *x);
            let t = at.map_or(0.0, |p| p.progress);
            cx.scene
                .set_position(group, [x, Ease::BACK.value(-100.0, 0.0, t) as f32])?;
            cx.scene
                .set_alpha(group, Ease::BACK.value(0.0, 1.0, t) as f32)?;
            cx.scene
                .set_angle(group, Ease::BACK.value(angle, 0.0, t) as f32)?;
        }
        Ok(())
    });
    Ok(())
}

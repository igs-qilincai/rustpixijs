// Recreated from the appearance and behavior of the pixijs-site text_split-text-tags demo.

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::UnresolvedAsset;
use rpixi_core::interface::{FillStyle, NodeKind};
use rpixi_core::math::Point;
use rpixi_text::split_text::{SplitOptions, SplitText};
use rpixi_text::style::{TagStyle, TextAlign, TextStyle};

use super::graphics_svg_export::sono;
use crate::common::{Ease, STANDARD_SETUP, Stagger, Timing, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("text_split-text-tags", start).with_setup(STANDARD_SETUP);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let phrase = UnresolvedAsset::new(DemoApp::reference("rpixi-local/text_split-text-tags.txt"))
        .with_alias("phrase");
    setup(cx, demo, [phrase], |cx, app, loaded| {
        let phrase = loaded.get::<String>("phrase")?;
        let tag = |color, bold| TagStyle {
            fill: Some(FillStyle::new(color, 1.)),
            font_weight: if bold { Some(700) } else { None },
            ..Default::default()
        };
        let tags = [
            ("mint".to_owned(), tag(0x4ecdc4, true)),
            ("rose".to_owned(), tag(0xff9ff3, true)),
            ("gold".to_owned(), tag(0xf7dc6f, false)),
            ("blue".to_owned(), tag(0x54a0ff, false)),
        ];
        let style = TextStyle {
            tag_styles: Some(tags.into()),
            align: TextAlign::Center,
            word_wrap: true,
            word_wrap_width: 896.,
            line_height: 52.,
            ..sono(36., 400, 0xccccdd)
        };
        let split = SplitText::new(
            cx.scene,
            phrase,
            style,
            SplitOptions {
                char_anchor: Point::splat(0.5),
                ..Default::default()
            },
        )?;
        let height = cx.scene.height(split.node())?;
        let line_box = cx.scene.create(NodeKind::Container);
        cx.scene
            .set_position(line_box, [192., 360. - height / 2.])?;
        cx.scene.add_child(line_box, split.node())?;
        cx.scene.add_child(app.stage(), line_box)?;
        for &node in split.chars() {
            cx.scene.set_scale(node, Point::splat(0.5))?;
            cx.scene.set_alpha(node, 0.)?;
        }
        let mut elapsed = 0.;
        app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            let previous = elapsed;
            elapsed += tick.delta_ms / 1000.;
            for (i, &node) in split.chars().iter().enumerate() {
                let delay = Stagger::Each(0.025).offset(i, split.chars().len());
                if delay >= elapsed {
                    break;
                }
                if previous >= delay + 0.4 {
                    continue;
                }
                let (alpha, scale) = pop(elapsed - delay);
                cx.scene.set_alpha(node, alpha)?;
                cx.scene.set_scale(node, Point::splat(scale))?;
            }
            Ok(())
        });
        Ok(())
    })
}

fn pop(seconds: f64) -> (f32, f32) {
    let sample = |duration| Timing::new(duration).at(seconds).unwrap().progress;
    let alpha = Ease::Power2Out.value(0., 1., sample(0.3));
    // Tween the two numeric scale components around the character's center.
    let scale = Ease::BackOut(1.7).value(0.5, 1., sample(0.4));
    (alpha as f32, scale as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn entrance_keeps_the_overshoot_after_the_fade_ends() {
        assert_eq!(pop(0.), (0., 0.5));
        assert_eq!(pop(1. / 120.), (0.08104, 0.547581));
        let (alpha, scale) = pop(0.3);
        assert_eq!(alpha, 1.);
        assert!(scale > 1.);
        assert_eq!(pop(0.4), (1., 1.));
    }
}

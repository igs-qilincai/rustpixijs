// Recreated from the appearance and behavior of the pixijs-site graphics_svg-export demo.

use crate::common::{Ease, Repeat, STANDARD_SETUP, Timing, setup};
use crate::demo::{Demo, DemoApp, DemoResult};
use rpixi::app::{Context, UpdatePriority};
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{FillStyle, NodeId, NodeKind, StrokeStyle};
use rpixi_core::math::Point;
use rpixi_text::style::{DropShadow, TextAlign, TextStyle};
use rpixi_text::text::Text;

pub const DEMO: Demo = Demo::new("graphics_svg-export", start).with_setup(STANDARD_SETUP);

/// The headings and readouts in the website examples.
pub(super) fn sono(size: f32, weight: u16, color: u32) -> TextStyle {
    TextStyle {
        font_family: vec!["Sono".into(), "monospace".into()],
        font_weight: weight,
        font_size: size,
        fill: FillStyle::new(color, 1.),
        ..TextStyle::default()
    }
}

pub(super) fn caption(
    cx: &mut Context<'_>,
    parent: NodeId,
    position: [f32; 2],
    text: &str,
    mut style: TextStyle,
) -> Result<NodeId, Box<dyn std::error::Error>> {
    style.align = TextAlign::Center;
    style.drop_shadow.get_or_insert(DropShadow {
        alpha: 0.45,
        blur: 4.,
        distance: 2.,
        ..Default::default()
    });
    let node = cx
        .scene
        .create_view(Text::new(text, style).with_anchor(Point::splat(0.5)));
    cx.scene.set_position(node, position)?;
    cx.scene.add_child(parent, node)?;
    Ok(node)
}

fn badge() -> GraphicsContext {
    let g = GraphicsContext::new();
    g.round_rect(0., 0., 180., 180., 42.).fill(0xff5ea8);
    g.round_rect(0., 0., 180., 180., 42.)
        .stroke(StrokeStyle::new(2., FillStyle::new(0xffffff, 0.35)));
    g.round_rect(14., 14., 152., 152., 34.)
        .stroke(StrokeStyle::new(4., FillStyle::new(0xffffff, 1.)));
    for (y, color) in [(46., 0xffffff), (82., 0x20dcff), (118., 0xffffff)] {
        g.round_rect(36., y, 108., 16., 8.).fill(color);
    }
    g.circle(180., 0., 26.)
        .fill(0x20dcff)
        .stroke(StrokeStyle::new(3., FillStyle::new(0xffffff, 1.)));
    g
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    setup(cx, demo, [], |cx, app, _| {
        let stage = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(app.stage(), stage)?;
        caption(
            cx,
            stage,
            [360., 160.],
            "Graphics",
            sono(20., 600, 0xffb9c8),
        )?;
        caption(
            cx,
            stage,
            [920., 160.],
            "re-imported SVG",
            sono(20., 600, 0xb1e8ff),
        )?;
        caption(cx, stage, [640., 320.], "→", sono(56., 600, 0xffffff))?;
        let drawing = badge();
        let svg = drawing.to_svg_with_precision(2)?;
        let copy = GraphicsContext::new();
        copy.svg(&svg)?;
        let original = cx.scene.create(Graphics::from(drawing));
        let imported = cx.scene.create(Graphics::from(copy));
        let left = cx.scene.create(NodeKind::Container);
        let right = cx.scene.create(NodeKind::Container);
        for (id, holder, x) in [(original, left, 360.), (imported, right, 920.)] {
            cx.scene.set_position(id, [-90., -90.])?;
            cx.scene.add_child(holder, id)?;
            cx.scene.set_position(holder, [x, 320.])?;
            cx.scene.add_child(stage, holder)?;
        }
        let preview = cx.scene.create(NodeKind::Container);
        cx.scene.set_position(preview, [180., 470.])?;
        cx.scene.add_child(stage, preview)?;
        let panel = Graphics::new();
        panel
            .context()
            .round_rect(0., 0., 920., 150., 12.)
            .fill(FillStyle::new(0x09111a, 0.82))
            .stroke(StrokeStyle::new(2., FillStyle::new(0x4fe6ff, 0.2)));
        let panel = cx.scene.create(panel);
        cx.scene.add_child(preview, panel)?;
        let style = TextStyle {
            line_height: 22.,
            word_wrap: true,
            word_wrap_width: 872.,
            ..sono(14., 400, 0xcceeff)
        };
        let snippet = format!("{:.260} ...", svg);
        let code = cx.scene.create_view(Text::new(snippet, style));
        cx.scene.set_position(code, [24., 18.])?;
        cx.scene.add_child(preview, code)?;

        let swing = |duration| Timing {
            repeat: Repeat::Forever,
            yoyo: true,
            ..Timing::new(duration)
        };
        let tilt = swing(1.1);
        let pulse = swing(0.9);
        let mut elapsed = 0.;
        app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            elapsed += tick.delta_ms / 1000.;
            let rotation = Ease::SineInOut.value(-0.12, 0.12, tilt.at(elapsed).unwrap().progress);
            let scale = Ease::SineInOut.value(0.96, 1.06, pulse.at(elapsed).unwrap().progress);
            for holder in [left, right] {
                cx.scene.set_rotation(holder, rotation as f32)?;
                cx.scene.set_scale(holder, Point::splat(scale as f32))?;
            }
            Ok(())
        });
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_includes_the_stroke_and_the_top_of_the_indicator() {
        let svg = badge().to_svg_with_precision(2).unwrap();
        assert!(svg.contains(r#"viewBox="-1 -27.5 208.5 208.5""#));
        assert!(svg.len() > 260);
        let copy = GraphicsContext::new();
        copy.svg(&svg).unwrap();
        let bounds = copy.bounds();
        assert!((bounds.max_x - bounds.min_x - 208.5).abs() < 1.);
        assert!((bounds.max_y - bounds.min_y - 208.5).abs() < 1.);
    }
}

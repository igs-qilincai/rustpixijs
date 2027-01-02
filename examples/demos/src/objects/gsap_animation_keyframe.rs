// Ported from PixiJS v8.24.0 examples/gsap_animation_keyframe.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::PI;

use rpixi::app::{Context, UpdatePriority};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{Effects, NodeId, NodeKind, StrokeStyle};

use crate::common::{DropShadowFilter, Ease, Keyframes, Repeat, Stagger, Timing};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_animation_keyframe", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

pub(super) fn shadow() -> Effects {
    let filter = DropShadowFilter {
        offset: [0.0, 10.0],
        alpha: 0.25,
        blur: 4.0,
        ..DropShadowFilter::default()
    };
    Effects {
        filters: Some([filter.filter()].into()),
        ..Effects::default()
    }
}

/// Both box animations place the wrapper by its stroked bounds.
pub(super) fn boxes<const N: usize>(
    cx: &mut Context<'_>,
    demo: &DemoApp,
    step: [f32; 2],
) -> Result<[NodeId; N], Box<dyn std::error::Error>> {
    let wrapper = cx.scene.create(NodeKind::Container);
    let mut nodes = [wrapper; N];
    for (index, node) in nodes.iter_mut().enumerate() {
        let square = Graphics::new();
        square
            .round_rect(-37.5, -37.5, 75.0, 75.0, 8.0)
            .fill(0xed427c)
            .stroke(StrokeStyle::new(4.0, "white"));
        *node = cx.scene.create(square);
        cx.scene.set_effects(*node, shadow())?;
        cx.scene
            .set_position(*node, step.map(|spacing| index as f32 * spacing))?;
        cx.scene.add_child(wrapper, *node)?;
    }
    let screen = demo.screen();
    let size = cx.scene.size(wrapper)?;
    cx.scene.set_position(
        wrapper,
        [
            (screen.width - size.x) / 2.0 + 37.5,
            (screen.height - size.y) / 2.0 + 37.5,
        ],
    )?;
    cx.scene.add_child(demo.stage(), wrapper)?;
    Ok(nodes)
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let row = boxes::<4>(cx, demo, [120.0, 0.0])?;
    let mut heights = Keyframes::new([0.0, 80.0, -10.0, 30.0, 0.0]);
    heights.ease_each = Ease::Power2InOut;
    let offsets = Stagger::Each(0.2);
    let cycle = Timing {
        repeat: Repeat::Forever,
        yoyo: true,
        ..Timing::new(5.0 + offsets.offset(row.len() - 1, row.len()))
    };
    let mut elapsed = 0.0;
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        elapsed += tick.delta_ms / 1000.0;
        let Some(position) = cycle.at(elapsed) else {
            return Ok(());
        };
        for (index, &node) in row.iter().enumerate() {
            let phase = Timing {
                delay: offsets.offset(index, row.len()),
                ..Timing::new(5.0)
            };
            let t = phase.at(position.time).map_or(0.0, |p| p.progress);
            cx.scene
                .set_position(node, [index as f32 * 120.0, heights.value(t) as f32])?;
            cx.scene
                .set_rotation(node, Ease::ElasticOut.value(0.0, PI, t) as f32)?;
        }
        Ok(())
    });
    Ok(())
}

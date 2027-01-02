// Ported from PixiJS v8.24.0 src/__docs__/examples/scene-graph-order.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::Context;
use rpixi_core::interface::{FillStyle, NodeKind, TextureDescriptor};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("scene-graph-order", start).with_setup(Setup {
    size: Some([800., 600.]),
    ..Setup::DEFAULT
});

const TREE: &str = "Scene Graph:\n\napp.stage\n  ┗ A\n     ┗ B\n     ┗ C\n  ┗ D";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    let style = |color: u32| TextStyle {
        font_family: vec!["sans-serif".into()],
        fill: FillStyle::new(color, 1.),
        ..TextStyle::default()
    };
    let legend = cx.scene.create_view(Text::new(TREE, style(0xffff00)));
    cx.scene.set_position(legend, [300., 100.])?;
    cx.scene.add_child(stage, legend)?;

    let white = cx
        .scene
        .textures
        .create(TextureDescriptor::new(1, 1), vec![255; 4])?;
    let mut letters = Vec::with_capacity(4);
    for (letter, tint, pos, nested) in [
        ("A", [255, 0, 0], [100., 100.], false),
        ("B", [0, 255, 0], [20., 20.], true),
        ("C", [0, 0, 255], [20., 40.], true),
        ("D", [255, 136, 0], [140., 100.], false),
    ] {
        let tile = cx.scene.create(Sprite::new(white));
        cx.scene.set_size(tile, [100., 100.])?;
        cx.scene.set_tint(tile, tint)?;
        let text = Text::new(letter, style(0xffffff)).with_anchor(Point::splat(0.5));
        let name = cx.scene.create_view(text);
        cx.scene.set_position(name, [50., 50.])?;
        let wrapper = cx.scene.create(NodeKind::Container);
        cx.scene.set_position(wrapper, pos)?;
        cx.scene.set_visible(wrapper, false)?;
        cx.scene.add_child(wrapper, tile)?;
        cx.scene.add_child(wrapper, name)?;
        let parent = if nested { letters[0] } else { stage };
        cx.scene.add_child(parent, wrapper)?;
        letters.push(wrapper);
    }
    let mut elapsed = 0.;
    demo.on_tick(cx, move |cx, tick| {
        elapsed += tick.delta_time / 60.;
        if elapsed >= letters.len() as f64 {
            elapsed = 0.;
        }
        for (i, &letter) in letters.iter().enumerate() {
            cx.scene.set_visible(letter, elapsed >= i as f64)?;
        }
        Ok(())
    });
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::player::tests::{open, step};
    use rpixi_core::interface::NodeId;
    use std::cell::Cell;

    thread_local! {
        static ROOT: Cell<Option<NodeId>>=const{ Cell::new(None) };
    }

    #[test]
    fn children_appear_after_their_parent_and_before_the_last_sibling() {
        let mut player = open(
            |cx, demo| {
                ROOT.set(Some(demo.stage()));
                start(cx, demo)
            },
            1,
            vec![],
        );
        let root = ROOT.take().unwrap();
        let letters = {
            let cx = player.app().context();
            let &[_, a, d] = cx.scene.children(root) else {
                panic!("expected legend, A and D")
            };
            let &[_, _, b, c] = cx.scene.children(a) else {
                panic!("expected tile, label, B and C")
            };
            [a, b, c, d]
        };
        for number in 1..=270 {
            step(&mut player, number);
            if number % 60 == 30 {
                let expected = (number / 60) % 4 + 1;
                let cx = player.app().context();
                assert_eq!(
                    letters.map(|id| cx.scene.visible(id)),
                    [0, 1, 2, 3].map(|i| i < expected)
                );
            }
        }
    }
}

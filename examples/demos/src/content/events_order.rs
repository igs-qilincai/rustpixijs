// Ported from PixiJS v8.24.0 examples/events_order.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::RefCell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::EventType;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{EventMode, HitArea};
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("events_order", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

const TITLE: &str = concat!(
    "Move your mouse slowly over the boxes to\n",
    "        see the order of pointerenter, pointerleave,\n",
    "        pointerover, pointerout events on each target!"
);

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let stage = demo.stage();
    let style = |font_size| TextStyle {
        font_size,
        ..TextStyle::default()
    };
    let title = cx.scene.create_view(Text::new(TITLE, style(16.)));
    let log = cx.scene.create_view(Text::new("", style(14.)));
    for (node, y) in [(title, 0.), (log, 80.)] {
        cx.scene.set_position(node, [2., y])?;
        cx.scene.add_child(stage, node)?;
    }

    let outer = Graphics::new();
    outer.rect(0., 0., 400., 400.).fill(0);
    let inner = Graphics::new();
    inner.rect(100., 100., 200., 200.).fill(0xffffff);
    let black = cx.scene.create(outer);
    let white = cx.scene.create(inner);
    cx.scene.set_position(black, [400., 0.])?;
    cx.scene.add_child(stage, black)?;
    cx.scene.add_child(black, white)?;

    cx.scene
        .set_hit_area(stage, Some(HitArea::Rectangle(demo.screen())))?;
    let lines = Rc::new(RefCell::new(Vec::<String>::new()));
    for (node, label) in [(stage, "stage"), (white, "white box"), (black, "black box")] {
        cx.scene.set_label(node, label)?;
        cx.scene.set_event_mode(node, EventMode::Static)?;
        for kind in [
            EventType::PointerEnter,
            EventType::PointerLeave,
            EventType::PointerOver,
            EventType::PointerOut,
        ] {
            let lines = Rc::clone(&lines);
            demo.on_event(cx, node, kind, move |cx, event| {
                let name = |id| cx.scene.label(id).ok_or("an event target without a name");
                let current = name(event.current_target.ok_or("missing current target")?)?;
                let target = name(event.target.ok_or("missing target")?)?;
                let mut lines = lines.borrow_mut();
                lines.push(format!(
                    "{current} received {} event (target is {target})",
                    event.kind.name()
                ));
                if current == "stage"
                    || matches!(
                        event.kind,
                        EventType::PointerEnter | EventType::PointerLeave
                    )
                {
                    lines.push("-".repeat(41));
                    lines.push(String::new());
                }
                let first = lines.len().saturating_sub(30);
                lines.drain(..first);
                let text = cx.scene.view_mut::<Text>(log).ok_or("missing event log")?;
                text.set_text(lines.join("\n"));
                Ok(())
            })?;
        }
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::player::input::InputKind;
    use crate::player::tests::{event, open, step};
    use rpixi_core::interface::NodeId;
    use std::cell::Cell;

    thread_local! {
        static LOG:Cell<Option<NodeId>>=const{Cell::new(None)};
    }

    #[test]
    fn entering_a_child_bubbles_over_but_not_enter_and_the_log_stops_at_thirty_lines() {
        let moves = [[450., 50.], [600., 200.], [450., 50.], [100., 575.]];
        let input = moves
            .into_iter()
            .enumerate()
            .map(|(i, p)| event(10 * (i as u32 + 1), InputKind::Move, Some(p)))
            .collect();
        let mut player = open(
            |cx, demo| {
                start(cx, demo)?;
                LOG.set(Some(cx.scene.children(demo.stage())[1]));
                Ok(())
            },
            1,
            input,
        );
        let log = LOG.take().unwrap();
        let mut lines = Vec::new();
        for number in 1..=40 {
            step(&mut player, number);
            let cx = player.app().context();
            lines = cx
                .scene
                .view::<Text>(log)
                .unwrap()
                .text()
                .split('\n')
                .map(str::to_owned)
                .collect();
            if number == 20 {
                let over: Vec<_> = lines
                    .iter()
                    .filter(|s| s.contains("pointerover event (target is white box)"))
                    .collect();
                assert_eq!(over.len(), 3);
                for (line, name) in over.iter().zip(["white box", "black box", "stage"]) {
                    assert!(line.starts_with(name));
                }
                assert_eq!(
                    lines
                        .iter()
                        .filter(|s| s.contains("pointerenter event (target is white box)"))
                        .count(),
                    1
                );
            }
        }
        assert_eq!(lines.len(), 30);
        assert!(
            lines[0].starts_with("white box received pointerover"),
            "{lines:?}"
        );
        assert!(lines[27].starts_with("stage received pointerover"));
    }
}

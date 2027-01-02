// Ported from PixiJS v8.24.0 examples/gsap_animation_timeline.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::app::{Context, UpdatePriority};

use super::gsap_animation_keyframe::boxes;
use crate::common::{At, Ease, Repeat, Timeline, Tween};
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("gsap_animation_timeline", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

#[derive(Default)]
struct Sequence {
    top_angle: f64,
    middle_x: f64,
    bottom_angle: f64,
    bottom_x: f64,
}

fn sequence() -> Timeline<Sequence> {
    type Motion = Tween<Sequence>;
    let mut track = Timeline::default();
    track
        .delay(2.0)
        .repeat(Repeat::Forever, true, 1.0)
        .add(
            At::End,
            Motion::to(|s| &mut s.top_angle, -360.0).duration(2.0),
        )
        .add(
            At::End,
            Motion::to(|s| &mut s.middle_x, -100.0)
                .duration(1.0)
                .ease(Ease::ElasticOut),
        )
        .add(
            At::End,
            Motion::to(|s| &mut s.bottom_angle, 360.0)
                .duration(2.0)
                .ease(Ease::ExpoOut),
        )
        .add(
            At::Together,
            Motion::to(|s| &mut s.bottom_x, 100.0)
                .duration(2.0)
                .ease(Ease::ExpoOut),
        );
    track
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let [top, middle, bottom] = boxes(cx, demo, [0.0, 120.0])?;
    let mut track = sequence();
    let mut state = Sequence::default();
    demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
        track.advance(&mut state, tick.delta_ms / 1000.0);
        cx.scene.set_angle(top, state.top_angle as f32)?;
        cx.scene
            .set_position(middle, [state.middle_x as f32, 120.0])?;
        cx.scene.set_angle(bottom, state.bottom_angle as f32)?;
        cx.scene
            .set_position(bottom, [state.bottom_x as f32, 240.0])?;
        Ok(())
    });
    Ok(())
}

#[test]
fn the_return_trip_starts_after_a_pause_and_undoes_the_bottom_box_first() {
    let mut track = sequence();
    let mut state = Sequence::default();
    for frame in 1..=780 {
        track.advance(&mut state, 1.0 / 60.0);
        match frame {
            120 | 780 => assert_eq!(
                [
                    state.top_angle,
                    state.middle_x,
                    state.bottom_angle,
                    state.bottom_x
                ],
                [0.0; 4]
            ),
            240 => assert_eq!([state.top_angle, state.middle_x], [-360.0, 0.0]),
            420 | 480 => assert_eq!([state.bottom_angle, state.bottom_x], [360.0, 100.0]),
            600 => assert_eq!(
                [state.top_angle, state.middle_x, state.bottom_x],
                [-360.0, -100.0, 0.0]
            ),
            _ => {}
        }
    }
}

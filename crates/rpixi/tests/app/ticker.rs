//! Ported from PixiJS v8.24.0 src/ticker/__tests__/Ticker.test.ts (MIT, see THIRD_PARTY_NOTICES.md), with tests of
//! the times added.

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::{App, Context, Tick, Ticker, UpdatePriority};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use crate::support::{Log, Stand};

fn with_ticker<R>(app: &mut App, change: impl FnOnce(&mut Ticker) -> R) -> R {
    app.with(|cx| change(&mut cx.app.ticker))
}

#[test]
fn callbacks_can_be_added_and_removed() {
    let mut stand = Stand::new();
    let log = Log::default();
    let id = with_ticker(&mut stand.app, |ticker| {
        assert_eq!(ticker.count(), 0);
        let id = ticker.add(log.entry(1));
        assert_eq!(ticker.count(), 1);
        id
    });
    stand.step(1.0);
    assert_eq!(log.take(), [1]);
    with_ticker(&mut stand.app, |ticker| {
        assert!(ticker.remove(id));
        assert!(!ticker.remove(id));
        assert_eq!(ticker.count(), 0);
    });
    stand.step(1.0);
    assert_eq!(log.take(), [0; 0]);
    // Without callbacks, it still draws.
    assert_eq!(stand.frames.get(), 2);
}

#[test]
fn the_same_callback_counts_twice() {
    let mut stand = Stand::new();
    let log = Log::default();
    with_ticker(&mut stand.app, |ticker| {
        let ids = [ticker.add(log.entry(1)), ticker.add(log.entry(1))];
        assert_eq!(ticker.count(), 2);
        assert!(ids.into_iter().all(|id| ticker.remove(id)));
        assert_eq!(ticker.count(), 0);
    });
}

#[test]
fn callbacks_run_in_the_order_of_their_priorities() {
    let mut stand = Stand::new();
    let log = Log::default();
    with_ticker(&mut stand.app, |ticker| {
        ticker.add_with(UpdatePriority::LOW, log.entry("low"));
        ticker.add_with(UpdatePriority::HIGH, log.entry("high"));
        ticker.add_with(UpdatePriority::NORMAL, log.entry("normal"));
        ticker.add(log.entry("second"));
        ticker.add(log.entry("third"));
    });
    stand.step(1.0);
    assert_eq!(log.take(), ["high", "normal", "second", "third", "low"]);
}

#[test]
fn a_callback_can_run_once() {
    let mut stand = Stand::new();
    let log = Log::default();
    with_ticker(&mut stand.app, |ticker| {
        ticker.add_with(UpdatePriority::HIGH, log.entry(1));
        ticker.add_once(UpdatePriority::NORMAL, log.entry(2));
        ticker.add_with(UpdatePriority::LOW, log.entry(3));
    });
    stand.step(1.0);
    assert_eq!(log.take(), [1, 2, 3]);
    assert_eq!(with_ticker(&mut stand.app, |ticker| ticker.count()), 2);
    stand.step(1.0);
    assert_eq!(log.take(), [1, 3]);
}

/// Covers "should call inserted item with a lower priority" and "should remove emit low-priority item during emit".
#[test]
fn a_callback_that_is_added_runs_if_its_turn_has_not_passed() {
    let mut stand = Stand::new();
    let log = Log::default();
    let new = log.clone();
    let add = move |cx: &mut Context<'_>, _: &Tick| {
        new.add("main");
        let ticker = &mut cx.app.ticker;
        ticker.add_with(UpdatePriority::HIGH, new.entry("high"));
        ticker.add_with(UpdatePriority::NORMAL, new.entry("same"));
        ticker.add_with(UpdatePriority::LOW, new.entry("low"));
    };
    with_ticker(&mut stand.app, |ticker| {
        ticker.add_once(UpdatePriority::NORMAL, add)
    });
    stand.step(1.0);
    assert_eq!(log.take(), ["main", "same", "low"]);
    stand.step(1.0);
    assert_eq!(log.take(), ["high", "same", "low"]);
}

#[test]
fn a_callback_can_remove_itself_after_adding_another() {
    let mut stand = Stand::new();
    let log = Log::default();
    let this = Rc::new(Cell::new(None));
    let (id, new) = (this.clone(), log.clone());
    let callback = move |cx: &mut Context<'_>, _: &Tick| {
        new.add("first");
        let ticker = &mut cx.app.ticker;
        ticker.add_with(UpdatePriority::LOW, new.entry("second"));
        assert!(ticker.remove(id.take().unwrap()));
        assert_eq!(ticker.count(), 1);
    };
    this.set(Some(with_ticker(&mut stand.app, |ticker| {
        ticker.add(callback)
    })));
    stand.step(1.0);
    assert_eq!(log.take(), ["first", "second"]);
    stand.step(1.0);
    assert_eq!(log.take(), ["second"]);
}

/// "should remove itself before, still calling new item", which upstream skips because its timing is not reliable.
#[test]
fn what_takes_the_place_of_a_callback_has_to_wait() {
    let mut stand = Stand::new();
    let log = Log::default();
    let this = Rc::new(Cell::new(None));
    let (id, new) = (this.clone(), log.clone());
    with_ticker(&mut stand.app, |ticker| {
        this.set(Some(ticker.add(move |cx, _| {
            new.add("first");
            let ticker = &mut cx.app.ticker;
            assert!(ticker.remove(id.take().unwrap()));
            ticker.add(new.entry("second"));
            ticker.add_with(UpdatePriority::HIGH, new.entry("high"));
            // This one is not in its place.
            ticker.add_with(UpdatePriority::LOW, new.entry("low"));
        })));
        ticker.add(log.entry("old"));
    });
    stand.step(1.0);
    assert_eq!(log.take(), ["first", "old", "second", "low"]);
    stand.step(1.0);
    assert_eq!(log.take(), ["high", "old", "second", "low"]);
}

#[test]
fn callbacks_before_and_after_the_present_one_can_be_removed() {
    let mut stand = Stand::new();
    let log = Log::default();
    with_ticker(&mut stand.app, |ticker| {
        let mut others = vec![
            ticker.add_with(UpdatePriority::HIGH, log.entry("high")),
            ticker.add_with(UpdatePriority::LOW, log.entry("removed")),
        ];
        ticker.add_with(UpdatePriority::LOW, log.entry("low"));
        let log = log.clone();
        ticker.add(move |cx, _| {
            log.add("main");
            for id in others.drain(..) {
                assert!(cx.app.ticker.remove(id));
            }
            assert_eq!(cx.app.ticker.count(), 2);
        });
    });
    stand.step(1.0);
    assert_eq!(log.take(), ["high", "main", "low"]);
    stand.step(1.0);
    assert_eq!(log.take(), ["main", "low"]);
}

/// "should destroy on listener". The ticker ends together with the application.
#[test]
fn nothing_runs_after_the_end() {
    let mut stand = Stand::new();
    let log = Log::default();
    with_ticker(&mut stand.app, |ticker| {
        ticker.add(log.entry("first"));
        ticker.add(|cx, _| cx.app.exit());
        ticker.add(log.entry("second"));
    });
    assert!(!stand.step(1.0).is_presented);
    assert!(!stand.step(1.0).is_presented);
    assert_eq!(log.take(), ["first"]);
}

#[test]
fn an_update_is_completed_after_stopping() {
    let mut stand = Stand::new();
    let log = Log::default();
    with_ticker(&mut stand.app, |ticker| {
        ticker.add(|cx, _| cx.app.ticker.stop());
        ticker.add_with(UpdatePriority::LOW, log.entry("low"));
    });
    assert!(stand.step(1.0).is_presented);
    assert_eq!(log.take(), ["low"]);
    assert!(!stand.step(1.0).is_presented);
    assert_eq!(log.take(), [""; 0]);
}

#[test]
fn a_callback_that_removes_itself_does_not_hide_the_next_one() {
    let mut stand = Stand::new();
    let log = Log::default();
    let this = Rc::new(Cell::new(None));
    let (id, inner) = (this.clone(), log.clone());
    with_ticker(&mut stand.app, |ticker| {
        ticker.add_with(UpdatePriority::HIGH, log.entry(1));
        this.set(Some(ticker.add_with(UpdatePriority::HIGH, move |cx, _| {
            inner.add(2);
            cx.app.ticker.remove(id.take().unwrap());
        })));
        ticker.add_with(UpdatePriority::HIGH, log.entry(3));
    });
    stand.step(1.0);
    assert_eq!(log.take(), [1, 2, 3]);
}

#[test]
fn a_callback_can_replace_itself_while_it_runs() {
    let mut stand = Stand::new();
    let log = Log::default();
    let new = log.clone();
    with_ticker(&mut stand.app, |ticker| {
        ticker.add_once(UpdatePriority::NORMAL, move |cx, _| {
            let again = new.entry("again");
            cx.app.ticker.add_once(UpdatePriority::HIGH, again);
        });
    });
    stand.step(1.0);
    assert_eq!(log.take(), [""; 0]);
    stand.step(1.0);
    stand.step(1.0);
    assert_eq!(log.take(), ["again"]);
}

#[track_caller]
fn assert_limits(changes: &[(char, f64)], min_fps: f64, max_fps: f64) {
    let mut stand = Stand::new();
    with_ticker(&mut stand.app, |ticker| {
        assert_eq!((ticker.min_fps(), ticker.max_fps()), (10.0, 0.0));
        for &(limit, fps) in changes {
            match limit {
                '<' => ticker.set_max_fps(fps),
                _ => ticker.set_min_fps(fps),
            }
        }
        assert!((ticker.min_fps() - min_fps).abs() < 1e-9);
        assert_eq!(ticker.max_fps(), max_fps);
    });
}

#[test]
fn the_limits_of_the_rate_push_each_other() {
    assert_limits(&[('>', 30.0)], 30.0, 0.0);
    assert_limits(&[('<', 30.0), ('>', 60.0)], 60.0, 60.0);
    assert_limits(&[('<', 60.0), ('>', 30.0)], 30.0, 60.0);
    assert_limits(&[('>', 60.0), ('<', 30.0)], 30.0, 30.0);
    assert_limits(&[('>', 30.0), ('<', 60.0)], 30.0, 60.0);
    assert_limits(&[('>', 30.0), ('<', 60.0), ('<', 0.0)], 30.0, 0.0);
    assert_limits(&[('>', 60.0), ('<', 60.0)], 60.0, 60.0);
}

/// Some of these overflow the stack in PixiJS, for example 20 and then 21.
#[test]
fn limits_never_push_each_other_for_ever() {
    for first in [1.0, 20.0, 41.0] {
        for second in (1..=60).map(f64::from) {
            assert_limits(&[('<', first), ('>', second)], second, first.max(second));
            assert_limits(&[('>', first), ('<', second)], first.min(second), second);
        }
    }
}

#[test]
fn the_limit_counts_whole_milliseconds() {
    let mut stand = Stand::new();
    let log = ticks(&mut stand);
    // At least 33.3 ms.
    with_ticker(&mut stand.app, |ticker| ticker.set_max_fps(30.0));
    stand.step(33.5);
    assert_eq!(log.take(), []);
    stand.step(0.5);
    assert_eq!(log.take().len(), 1);
    // After a pause, the distance begins again.
    with_ticker(&mut stand.app, Ticker::stop);
    stand.step(500.0);
    with_ticker(&mut stand.app, Ticker::start);
    stand.step(20.0);
    assert_eq!(log.take(), []);
    stand.step(20.0);
    assert_eq!(log.take().len(), 1);
}

fn ticks(stand: &mut Stand) -> Log<(f64, f64, f64)> {
    let log = Log::default();
    let ticks = log.clone();
    with_ticker(&mut stand.app, |ticker| {
        ticker.add(move |_, tick| ticks.add((tick.delta_time, tick.delta_ms, tick.elapsed_ms)));
    });
    log
}

#[test]
fn callbacks_are_told_how_much_time_has_passed() {
    let mut stand = Stand::new();
    let log = ticks(&mut stand);
    stand.step(50.0);
    assert_eq!(log.take(), [(3.0, 50.0, 50.0)]);
    // A frame that took too long.
    stand.step(250.0);
    assert_eq!(log.take(), [(6.0, 100.0, 250.0)]);
    // The limit comes before the speed.
    with_ticker(&mut stand.app, |ticker| ticker.set_speed(2.0));
    stand.step(250.0);
    assert_eq!(log.take(), [(12.0, 200.0, 250.0)]);
    with_ticker(&mut stand.app, |ticker| ticker.set_speed(0.5));
    stand.step(50.0);
    assert_eq!(log.take(), [(1.5, 25.0, 50.0)]);
    with_ticker(&mut stand.app, |ticker| {
        assert_eq!(ticker.fps(), 20.0);
        assert_eq!(ticker.last_time_ms(), 600.0);
        assert_eq!(ticker.tick().delta_ms, 25.0);
    });
}

#[test]
fn time_without_the_ticker_does_not_count() {
    let mut stand = Stand::new();
    let log = ticks(&mut stand);
    with_ticker(&mut stand.app, Ticker::stop);
    stand.step(30.0);
    assert_eq!(log.take(), []);
    with_ticker(&mut stand.app, Ticker::start);
    stand.step(10.0);
    assert_eq!(log.take(), [(0.6, 10.0, 10.0)]);
    // Nothing happens while the clock stands still.
    assert!(!stand.step(0.0).is_presented);
    with_ticker(&mut stand.app, |ticker| {
        ticker.stop();
        ticker.start();
    });
    assert!(!stand.step(0.0).is_presented);
    assert_eq!(log.take(), []);
}

#[test]
fn the_highest_rate_leaves_out_updates() {
    let mut stand = Stand::new();
    let log = ticks(&mut stand);
    with_ticker(&mut stand.app, |ticker| ticker.set_max_fps(20.0));
    let mut counts = Vec::new();
    for _ in 0..12 {
        stand.step(20.0);
        counts.push(log.take().len());
    }
    // 50 ms between updates on average.
    assert_eq!(counts, [0, 0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 0]);
}

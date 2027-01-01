//! Applications in real windows. They need a display and take the focus, so this only does something if asked:
//!
//! `cargo test -p rpixi --test window -- --ignored`
//!
//! Windows belong to the main thread, which the usual test harness does not give away.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    if std::env::args().any(|argument| argument == "--ignored" || argument == "--include-ignored") {
        windows::run_all();
    } else {
        println!("skipped: real windows are only opened with --ignored");
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod windows {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};
    use std::time::Duration;

    use rpixi::app::{
        AppOptions, Context, DeviceEvent, ResizeTo, Tick, UpdatePriority, WindowOptions, run,
    };
    use rpixi_core::color::Color;
    use rpixi_core::interface::NodeKind;
    use rpixi_render::RendererOptions;
    use winit::dpi::LogicalSize;

    /// For everything together.
    const TIMEOUT: Duration = Duration::from_secs(60);

    pub fn run_all() {
        std::thread::spawn(|| {
            std::thread::sleep(TIMEOUT);
            eprintln!("no end after {TIMEOUT:?}");
            std::process::exit(1);
        });
        // One after the other in the same program, as after `destroy` in PixiJS.
        the_screen_follows_the_window();
        println!("the_screen_follows_the_window ... ok");
        nothing_comes_after_the_end();
        println!("nothing_comes_after_the_end ... ok");
        frames_wait_while_the_window_is_minimized();
        println!("frames_wait_while_the_window_is_minimized ... ok");
        a_stopped_ticker_draws_nothing();
        println!("a_stopped_ticker_draws_nothing ... ok");
        a_window_gets_a_new_device();
        println!("a_window_gets_a_new_device ... ok");
        a_window_shows_its_picture_again_without_a_ticker();
        println!("a_window_shows_its_picture_again_without_a_ticker ... ok");
    }

    fn options(auto_start: bool) -> WindowOptions<'static> {
        WindowOptions {
            title: "rpixi test".to_owned(),
            app: AppOptions {
                renderer: RendererOptions {
                    width: 300.0,
                    height: 200.0,
                    ..RendererOptions::default()
                },
                auto_start,
                ..AppOptions::default()
            },
        }
    }

    /// Does something after a while, whether there are frames or not.
    fn after(
        cx: &mut Context<'_>,
        delay: Duration,
        action: impl FnOnce(&mut Context<'_>) + 'static,
    ) {
        let state: Arc<Mutex<(bool, Option<Waker>)>> = Arc::default();
        let timer = Arc::clone(&state);
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let mut state = timer.lock().unwrap();
            state.0 = true;
            if let Some(waker) = state.1.take() {
                waker.wake();
            }
        });
        let is_over = std::future::poll_fn(move |cx| {
            let mut state = state.lock().unwrap();
            state.1 = Some(cx.waker().clone());
            if state.0 {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        });
        cx.spawn(is_over, move |cx, ()| action(cx));
    }

    /// Checks that everything has the size of the window, and returns it.
    fn size(cx: &mut Context<'_>) -> (f32, f32) {
        let window = cx.app.window().unwrap();
        let (pixels, scale) = (window.inner_size(), window.scale_factor());
        let size: LogicalSize<f32> = pixels.to_logical(scale);
        let screen = cx.app.screen();
        assert_eq!((screen.width, screen.height), (size.width, size.height));
        assert_eq!(cx.app.resolution(), scale as f32);
        assert_eq!(cx.app.renderer().size(), (pixels.width, pixels.height));
        (size.width, size.height)
    }

    fn the_screen_follows_the_window() {
        let sizes = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&sizes);
        run(options(true), move |cx| {
            assert!(matches!(cx.app.resize_to(), Some(ResizeTo::Window)));
            assert_eq!(size(cx), (300.0, 200.0));
            let list = Rc::clone(&log);
            cx.app.on_resize(move |cx| {
                let size = size(cx);
                list.borrow_mut().push(size);
            });
            let mut frame = 0;
            let list = Rc::clone(&log);
            cx.app.ticker.add(move |cx, _| {
                frame += 1;
                match frame {
                    3 => {
                        // The size that it was opened with is nothing new, although macOS reports it.
                        assert_eq!(list.take(), []);
                        // Every time at once, and the two that can wait together.
                        cx.fit();
                        cx.fit();
                        cx.app.queue_resize();
                        cx.app.queue_resize();
                        assert_eq!(list.take(), [(300.0, 200.0); 2]);
                    }
                    4 => {
                        assert_eq!(list.take(), [(300.0, 200.0)]);
                        let size = LogicalSize::new(400.0, 300.0);
                        _ = cx.app.window().unwrap().request_inner_size(size);
                    }
                    _ if list.borrow().last() == Some(&(400.0, 300.0)) => cx.app.exit(),
                    _ => {}
                }
            });
        })
        .unwrap();
        assert_eq!(sizes.borrow().last(), Some(&(400.0, 300.0)));
    }

    fn nothing_comes_after_the_end() {
        let count = Rc::new(Cell::new(0));
        let sizes = Rc::clone(&count);
        run(options(true), move |cx| {
            let mut frame = 0;
            cx.app.ticker.add(move |cx, _| {
                frame += 1;
                if frame == 3 {
                    let count = Rc::clone(&sizes);
                    cx.app.on_resize(move |_| count.set(count.get() + 1));
                    cx.app.queue_resize();
                    cx.app.exit();
                }
            });
        })
        .unwrap();
        assert_eq!(count.get(), 0);
    }

    fn frames_wait_while_the_window_is_minimized() {
        let ticks: Rc<RefCell<Vec<Tick>>> = Rc::default();
        let log = Rc::clone(&ticks);
        run(options(true), move |cx| {
            let list = Rc::clone(&log);
            let is_over = Rc::new(Cell::new(false));
            let ends = Rc::clone(&is_over);
            cx.app.ticker.add(move |cx, tick| {
                list.borrow_mut().push(*tick);
                if ends.get() {
                    cx.app.exit();
                }
            });
            after(cx, Duration::from_millis(500), |cx| {
                cx.app.window().unwrap().set_minimized(true);
            });
            // The animation of the system has to be over as well.
            let list = Rc::clone(&log);
            after(cx, Duration::from_millis(2500), move |_| {
                assert!(list.borrow().len() > 10);
                list.borrow_mut().clear();
            });
            let list = Rc::clone(&log);
            after(cx, Duration::from_millis(4500), move |cx| {
                assert_eq!(list.borrow().len(), 0);
                is_over.set(true);
                cx.app.window().unwrap().set_minimized(false);
            });
        })
        .unwrap();
        let ticks = ticks.borrow();
        // It knows how long that took, and callbacks are told of less, as in a page that was in the background.
        assert!(ticks[0].elapsed_ms > 2000.0, "{ticks:?}");
        assert!(ticks[0].delta_ms <= 100.0, "{ticks:?}");
    }

    /// Writes down what happens to the device.
    fn listen(cx: &mut Context<'_>) -> Rc<RefCell<Vec<&'static str>>> {
        let log: Rc<RefCell<Vec<&str>>> = Rc::default();
        let events = Rc::clone(&log);
        cx.app.on_device(move |_, event| {
            events.borrow_mut().push(match event {
                DeviceEvent::Lost(_) => "lost",
                DeviceEvent::Restored => "restored",
                _ => "failed",
            });
        });
        log
    }

    fn lose_device(cx: &mut Context<'_>) {
        let device = cx.app.wgpu().unwrap().gpu().device();
        device.destroy();
        // Only then, wgpu tells about it.
        _ = device.poll(rpixi_render::wgpu::PollType::wait_indefinitely());
    }

    /// The old surface has to go first, because a window can only have one. The picture is read from the window itself.
    fn a_window_gets_a_new_device() {
        let pictures = Rc::new(Cell::new(0));
        let count = Rc::clone(&pictures);
        let mut options = options(true);
        options.app.background = Color::new("lime").unwrap();
        run(options, move |cx| {
            let log = listen(cx);
            let mut losses = 0;
            cx.app
                .ticker
                .add_with(UpdatePriority::UTILITY, move |cx, _| {
                    let is_working = log.borrow().len() == 2 * losses;
                    assert!(!log.borrow().contains(&"failed"));
                    if !is_working {
                        return;
                    }
                    let renderer = cx.app.wgpu().unwrap();
                    let picture = renderer.read_screen(Duration::from_secs(5));
                    let pictures = Rc::clone(&count);
                    cx.spawn(picture, move |_, picture| {
                        // There is no image to draw into while the window is hidden.
                        let Ok(picture) = picture else {
                            return;
                        };
                        let pixels = picture.pixels.as_chunks::<4>().0;
                        assert!(pixels.iter().all(|pixel| *pixel == [0, 255, 0, 255]));
                        pictures.set(pictures.get() + 1);
                    });
                    if count.get() > 5 * losses {
                        if losses == 3 {
                            return cx.app.exit();
                        }
                        losses += 1;
                        lose_device(cx);
                    }
                });
        })
        .unwrap();
        assert!(pictures.get() > 15);
    }

    fn a_window_shows_its_picture_again_without_a_ticker() {
        let times = Rc::new(RefCell::new(Vec::new()));
        let result = Rc::clone(&times);
        run(options(false), move |cx| {
            let log = listen(cx);
            let (events, updates) = (Rc::clone(&log), Rc::clone(&times));
            let callback = move |_: &mut _, _: &_| updates.borrow_mut().push(events.borrow().len());
            let stage = cx.app.stage();
            _ = cx.scene.set_on_render(stage, Some(Box::new(callback)));
            after(cx, Duration::from_millis(300), |cx| {
                cx.render_stage().unwrap();
                lose_device(cx);
            });
            after(cx, Duration::from_millis(1500), move |cx| {
                assert_eq!(*log.borrow(), ["lost", "restored"]);
                cx.app.exit();
            });
        })
        .unwrap();
        // The last one is for the new device.
        assert_eq!(*result.borrow(), [0, 2]);
    }

    fn a_stopped_ticker_draws_nothing() {
        let count = Rc::new(Cell::new(0));
        let ticks = Rc::clone(&count);
        run(options(false), move |cx| {
            let node = cx.scene.create(NodeKind::Container);
            cx.scene.add_child(cx.app.stage(), node).unwrap();
            let count = Rc::clone(&ticks);
            cx.app.ticker.add(move |cx, _| {
                count.set(count.get() + 1);
                if count.get() == 3 {
                    cx.app.exit();
                }
            });
            after(cx, Duration::from_millis(300), move |cx| {
                assert_eq!(ticks.get(), 0);
                assert!(!cx.scene.is_shown(node));
                cx.app.ticker.start();
            });
        })
        .unwrap();
        assert_eq!(count.get(), 3);
    }
}

//! Work that takes longer than a frame.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use pollster::test as async_test;
use rpixi::assets::AssetError;
use rpixi_core::interface::{CaptureOptions, NodeKind, RenderError, Texture};
use rpixi_core::scene::Sprite;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::{wasm_bindgen_test as async_test, wasm_bindgen_test as test};

use crate::support::{Log, Stand};

/// Something that is ready once it was told so.
#[derive(Clone, Default)]
struct Signal(Rc<Cell<bool>>, Rc<Cell<Option<Waker>>>);

impl Signal {
    fn give(&self) {
        self.0.set(true);
        if let Some(waker) = self.1.take() {
            waker.wake();
        }
    }

    async fn wait(self) {
        std::future::poll_fn(|cx| {
            self.1.set(Some(cx.waker().clone()));
            if self.0.get() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

#[derive(Default)]
struct Wakes(AtomicU32);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn frames_go_on_until_a_task_is_done() {
    let mut stand = Stand::new();
    let log = Log::default();
    let signal = Signal::default();
    stand.app.with(|cx| {
        cx.app.ticker.add(log.entry("frame"));
        let log = log.clone();
        cx.spawn(signal.clone().wait(), move |cx, ()| {
            log.add("done");
            // The new context can do everything again.
            cx.render_stage().unwrap();
            cx.spawn(async { 7 }, move |_, number| {
                assert_eq!(number, 7);
                log.add("next");
            });
        });
    });
    stand.step(16.0);
    stand.step(16.0);
    assert_eq!(log.take(), ["frame", "frame"]);
    signal.give();
    stand.step(16.0);
    assert_eq!(log.take(), ["done", "next", "frame"]);
    // One of them is from the task.
    assert_eq!(stand.frames.get(), 4);
}

#[test]
fn tasks_can_be_cancelled() {
    let mut stand = Stand::new();
    let signal = Signal::default();
    let task = stand.app.with(|cx| {
        let task = cx.spawn(signal.clone().wait(), |_, ()| panic!("cancelled"));
        assert!(cx.app.cancel(task));
        assert!(!cx.app.cancel(task));
        cx.spawn(signal.clone().wait(), |_, ()| {})
    });
    signal.give();
    stand.app.run_tasks();
    assert!(!stand.app.with(|cx| cx.app.cancel(task)));
}

#[test]
fn tasks_end_with_the_application() {
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        cx.spawn(async {}, |cx, ()| cx.app.exit());
        cx.spawn(async {}, |_, ()| panic!("too late"));
    });
    stand.app.run_tasks();
    let mut cx = TaskContext::from_waker(Waker::noop());
    assert_eq!(stand.app.poll_settled(&mut cx), Poll::Ready(()));
}

#[test]
fn whoever_waits_is_woken_once_for_everything() {
    let mut stand = Stand::new();
    let wakes = Arc::new(Wakes::default());
    let waker = Waker::from(wakes.clone());
    let signal = Signal::default();
    stand.app.wake_by(&waker);
    let count = || wakes.0.load(Ordering::Relaxed);
    assert_eq!(count(), 0);
    stand.app.with(|cx| {
        cx.spawn(signal.clone().wait(), |_, ()| {});
        cx.spawn(async {}, |_, ()| {});
    });
    assert_eq!(count(), 1);
    stand.app.run_tasks();
    stand.app.wake_by(&waker);
    stand.app.wake_by(&waker);
    assert_eq!(count(), 1);
    signal.give();
    assert_eq!(count(), 2);
    // It is too late to wait for that.
    stand.app.wake_by(&waker);
    assert_eq!(count(), 3);
    stand.app.run_tasks();
    stand.app.wake_by(&waker);
    assert_eq!(count(), 3);
}

#[test]
fn tasks_that_never_rest_do_not_stop_the_application() {
    let mut stand = Stand::new();
    let polls = Rc::new(Cell::new(0));
    let counter = polls.clone();
    let restless = std::future::poll_fn(move |cx| {
        counter.set(counter.get() + 1);
        cx.waker().wake_by_ref();
        Poll::<()>::Pending
    });
    stand.app.with(|cx| cx.spawn(restless, |_, ()| {}));
    assert!(stand.step(16.0).is_presented);
    let first = polls.get();
    assert!((1..100).contains(&first));
    stand.step(16.0);
    assert!(polls.get() > first);
}

#[test]
fn captures_wait_without_the_scene() {
    let mut stand = Stand::new();
    let log = Log::default();
    stand.app.with(|cx| {
        let options = CaptureOptions {
            width: 2,
            height: 1,
            clear: [1.0, 0.0, 0.0, 1.0],
            transform: None,
            antialias: false,
            timeout: Duration::from_secs(10),
        };
        let hidden = cx.scene.create(NodeKind::Container);
        cx.scene.set_visible(hidden, false).unwrap();
        for node in [cx.app.stage(), hidden] {
            let image = cx.capture(node, 1.0, &options);
            let log = log.clone();
            cx.spawn(image, move |_, image| {
                log.add(image.map(|image| image.pixels))
            });
        }
    });
    assert_eq!(log.take(), []);
    let mut cx = TaskContext::from_waker(Waker::noop());
    assert_eq!(stand.app.poll_settled(&mut cx), Poll::Ready(()));
    let expected = [Ok([255, 0, 0, 255].repeat(2)), Err(RenderError::Hidden)];
    assert_eq!(log.take(), expected);
}

const IMAGE: &str =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='6' height='3'/%3E";

#[async_test]
async fn assets_arrive_without_frames() {
    let mut stand = Stand::new();
    let log = Log::default();
    stand.app.with(|cx| {
        let assets = cx.app.assets.clone();
        let result = log.clone();
        let both = async move {
            let texture = assets.load::<Texture>(IMAGE).await?;
            let broken = assets.load::<Texture>("data:image/png,broken").await;
            Ok::<_, AssetError>((texture, broken.is_err()))
        };
        cx.spawn(both, move |cx, loaded| {
            let (texture, is_broken) = loaded.unwrap();
            assert!(is_broken);
            let sprite = cx.scene.create(Sprite::new(texture));
            cx.scene.add_child(cx.app.stage(), sprite).unwrap();
            result.add(cx.scene.size(sprite).unwrap());
        });
    });
    stand.app.settled().await;
    let size = log.take()[0];
    assert_eq!((size.x, size.y), (6.0, 3.0));
    // The time that this took does not exist for the ticker.
    assert_eq!(stand.frames.get(), 0);
    stand.step(16.0);
    assert_eq!(stand.frames.get(), 1);
}

/// Fails if nothing wakes the task any more. In a browser, the runner of the tests gives up by itself.
async fn in_time<T>(future: impl Future<Output = T>) -> T {
    let is_late = Arc::new(AtomicBool::new(false));
    #[cfg(not(target_arch = "wasm32"))]
    let (_running, has_ended) = std::sync::mpsc::channel::<()>();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn({
        let is_late = Arc::clone(&is_late);
        let waker = std::future::poll_fn(|cx| Poll::Ready(cx.waker().clone())).await;
        move || {
            let result = has_ended.recv_timeout(Duration::from_secs(20));
            if result == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                is_late.store(true, Ordering::Relaxed);
                waker.wake();
            }
        }
    });
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|cx| {
        let result = future.as_mut().poll(cx);
        let is_late = is_late.load(Ordering::Relaxed);
        assert!(result.is_ready() || !is_late, "nothing has woken the task");
        result
    })
    .await
}

#[async_test]
async fn the_callback_of_assets_is_not_that_of_the_application() {
    let mut stand = Stand::new();
    let log = Log::default();
    let (sender, receiver) = std::sync::mpsc::channel();
    stand.app.with(|cx| {
        cx.app.assets.on_ready(move || sender.send(()).unwrap());
        let texture = cx.app.assets.load::<Texture>(IMAGE);
        let log = log.clone();
        cx.spawn(texture, move |_, texture| log.add(texture.is_ok()));
    });
    in_time(stand.app.settled()).await;
    assert_eq!(log.take(), [true]);
    assert!(receiver.try_recv().is_ok());
}

#[cfg(feature = "text")]
#[async_test]
async fn fonts_have_a_place() {
    use rpixi_core::interface::SharedResource;
    use rpixi_text::font::FontLibrary;

    const FONT: &[u8] = include_bytes!("../../../rpixi-text/tests/fonts/RpixiTestSans.ttf");
    let mut stand = Stand::new();
    stand.app.with(|cx| {
        assert!(cx.with_fonts(|fonts| fonts.is_empty()));
        cx.app.assets.add_file("sans.ttf", FONT);
        let font = cx
            .app
            .assets
            .load::<Rc<rpixi::assets::FontAsset>>("sans.ttf");
        cx.spawn(font, |cx, font| {
            assert_eq!(font.unwrap().family, "Sans");
            assert!(!cx.with_fonts(|fonts| fonts.is_empty()));
            // Where text finds them.
            let fonts = cx.scene.resources.get::<FontLibrary>().unwrap();
            assert!(!fonts.is_empty() && fonts.version() > 0);
            drop(fonts);
            drop(cx.scene.resources.remove::<FontLibrary>());
            assert!(cx.with_fonts(|fonts| fonts.is_empty()));
            cx.app.exit();
        });
    });
    stand.app.settled().await;
    assert!(stand.app.has_ended());
}

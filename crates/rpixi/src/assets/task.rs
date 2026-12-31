//! What replaces the promises and the event loop of JavaScript.
//!
//! Tasks run on the thread of the application, on every platform. They cannot borrow anything from it:
//! whoever needs the texture library queues a closure that the application runs in
//! [`Assets::update`](super::Assets::update).

use std::cell::{Cell, RefCell};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

use super::AssetError;

/// A future that runs on the thread of the application.
pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

pub(in crate::assets) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct State<T> {
    result: Option<Result<T, AssetError>>,
    wakers: Vec<Waker>,
}

/// A result that any number of tasks can wait for.
pub(super) struct Promise<T>(Rc<RefCell<State<T>>>);

impl<T> Clone for Promise<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Clone> Promise<T> {
    /// Also returns what sets the result. If that is dropped before, the result is an error.
    pub fn new() -> (Completer<T>, Self) {
        let state = Rc::new(RefCell::new(State {
            result: None,
            wakers: Vec::new(),
        }));
        (Completer(state.clone()), Self(state))
    }

    pub fn result(&self) -> Option<Result<T, AssetError>> {
        self.0.borrow().result.clone()
    }

    pub fn is_finished(&self) -> bool {
        self.0.borrow().result.is_some()
    }
}

impl<T: Clone> Future for Promise<T> {
    type Output = Result<T, AssetError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.0.borrow_mut();
        if let Some(result) = &state.result {
            return Poll::Ready(result.clone());
        }
        if !state.wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
            state.wakers.push(cx.waker().clone());
        }
        Poll::Pending
    }
}

pub(super) struct Completer<T>(Rc<RefCell<State<T>>>);

impl<T> Completer<T> {
    pub fn complete(self, result: Result<T, AssetError>) {
        self.set(result);
    }

    fn set(&self, result: Result<T, AssetError>) {
        let wakers = {
            let mut state = self.0.borrow_mut();
            state.result = Some(result);
            std::mem::take(&mut state.wakers)
        };
        for waker in wakers {
            waker.wake();
        }
    }
}

impl<T> Drop for Completer<T> {
    fn drop(&mut self) {
        if self.0.borrow().result.is_none() {
            self.set(Err(AssetError::Cancelled));
        }
    }
}

/// Waits for all promises, or for the first one that fails.
pub(super) async fn all<T: Clone + Unpin>(promises: Vec<Promise<T>>) -> Result<Vec<T>, AssetError> {
    let mut results: Vec<Option<T>> = promises.iter().map(|_| None).collect();
    let mut pending: Vec<_> = promises.into_iter().enumerate().collect();
    std::future::poll_fn(|cx| {
        let mut error = None;
        pending.retain_mut(|(index, promise)| match Pin::new(promise).poll(cx) {
            Poll::Pending => true,
            Poll::Ready(Ok(value)) => {
                results[*index] = Some(value);
                false
            }
            Poll::Ready(Err(reason)) => {
                error.get_or_insert(reason);
                false
            }
        });
        match error {
            Some(error) => Poll::Ready(Err(error)),
            None if pending.is_empty() => Poll::Ready(Ok(())),
            None => Poll::Pending,
        }
    })
    .await?;
    Ok(results.into_iter().flatten().collect())
}

/// Lets everything else run first.
pub(super) async fn yield_now() {
    let mut has_waited = false;
    std::future::poll_fn(|cx| {
        if std::mem::replace(&mut has_waited, true) {
            return Poll::Ready(());
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

type Callback = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Listeners {
    /// Runs tasks on the web without waiting for the next frame.
    pump: Option<Waker>,
    /// Whoever waits in [`Assets::complete`](super::Assets::complete).
    driver: Option<Waker>,
    /// The [`App`](crate::app::App) that the assets belong to.
    app: Option<Callback>,
    callback: Option<Callback>,
}

/// The tasks that can go on. Other threads add to it when they finished something.
#[derive(Default)]
pub(super) struct Queue {
    ready: Mutex<Vec<usize>>,
    has_work: AtomicBool,
    listeners: Mutex<Listeners>,
}

impl Queue {
    fn push(&self, task: usize) {
        lock(&self.ready).push(task);
        self.notify();
    }

    /// Tells everyone that [`Assets::update`](super::Assets::update) has something to do.
    pub fn notify(&self) {
        if self.has_work.swap(true, Ordering::AcqRel) {
            return;
        }
        let (wakers, callbacks) = {
            let listeners = lock(&self.listeners);
            (
                [listeners.pump.clone(), listeners.driver.clone()],
                [listeners.app.clone(), listeners.callback.clone()],
            )
        };
        for waker in wakers.into_iter().flatten() {
            waker.wake();
        }
        for callback in callbacks.into_iter().flatten() {
            callback();
        }
    }

    pub fn has_work(&self) -> bool {
        self.has_work.load(Ordering::Acquire)
    }

    /// Has to be called before looking for work.
    pub fn start_work(&self) {
        self.has_work.store(false, Ordering::Release);
    }

    pub fn set_driver(&self, waker: Option<&Waker>) {
        lock(&self.listeners).driver = waker.cloned();
    }

    pub fn set_app(&self, callback: Callback) {
        lock(&self.listeners).app = Some(callback);
    }

    pub fn set_callback(&self, callback: Callback) {
        lock(&self.listeners).callback = Some(callback);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn set_pump(&self, waker: Option<&Waker>) {
        lock(&self.listeners).pump = waker.cloned();
    }
}

struct TaskWaker {
    task: usize,
    is_queued: AtomicBool,
    queue: Arc<Queue>,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if !self.is_queued.swap(true, Ordering::AcqRel) {
            self.queue.push(self.task);
        }
    }
}

struct Task {
    /// `None` while it runs.
    future: Option<LocalFuture<()>>,
    /// Set if it should be dropped after it ran.
    is_cancelled: bool,
    waker: Arc<TaskWaker>,
}

#[derive(Default)]
pub(super) struct Executor {
    tasks: RefCell<Vec<Option<Task>>>,
    free: RefCell<Vec<usize>>,
    is_running: Cell<bool>,
    /// Counts how often everything was dropped.
    clears: Cell<u32>,
    pub queue: Arc<Queue>,
}

impl Executor {
    /// Runs the future up to where it has to wait for the first time, like a function that is `async` in
    /// JavaScript. The rest runs later, whether or not someone keeps the promise.
    pub fn spawn<T: Clone + 'static>(
        &self,
        future: impl Future<Output = Result<T, AssetError>> + 'static,
    ) -> Promise<T> {
        let (completer, promise) = Promise::new();
        self.spawn_into(completer, future);
        promise
    }

    pub fn spawn_into<T: 'static>(
        &self,
        completer: Completer<T>,
        future: impl Future<Output = Result<T, AssetError>> + 'static,
    ) {
        let mut future: LocalFuture<()> = Box::pin(async move {
            let result = future.await;
            completer.complete(result);
        });
        let free = self.free.borrow_mut().pop();
        let id = free.unwrap_or_else(|| {
            let mut tasks = self.tasks.borrow_mut();
            tasks.push(None);
            tasks.len() - 1
        });
        let waker = Arc::new(TaskWaker {
            task: id,
            is_queued: AtomicBool::new(false),
            queue: self.queue.clone(),
        });
        let std_waker = Waker::from(waker.clone());
        let clears = self.clears.get();
        let is_pending = future
            .as_mut()
            .poll(&mut Context::from_waker(&std_waker))
            .is_pending();
        if is_pending && self.clears.get() == clears {
            let mut tasks = self.tasks.borrow_mut();
            if let Some(slot) = tasks.get_mut(id) {
                *slot = Some(Task {
                    future: Some(future),
                    is_cancelled: false,
                    waker,
                });
            }
        } else {
            self.free.borrow_mut().push(id);
        }
    }

    /// Runs all tasks that can go on. Returns whether there were any.
    pub fn run_ready(&self) -> bool {
        // A callback of the application may lead back here. The wakers of tasks that run would be lost then.
        if self.is_running.replace(true) {
            return false;
        }
        let ready = std::mem::take(&mut *lock(&self.queue.ready));
        for &id in &ready {
            let task = self
                .tasks
                .borrow_mut()
                .get_mut(id)
                .and_then(Option::as_mut)
                .and_then(|task| Some((task.future.take()?, task.waker.clone())));
            let Some((mut future, waker)) = task else {
                continue;
            };
            waker.is_queued.store(false, Ordering::Release);
            let std_waker = Waker::from(waker);
            let is_pending = future
                .as_mut()
                .poll(&mut Context::from_waker(&std_waker))
                .is_pending();
            let mut tasks = self.tasks.borrow_mut();
            match tasks.get_mut(id) {
                Some(Some(task)) if is_pending && !task.is_cancelled => task.future = Some(future),
                Some(slot) => {
                    *slot = None;
                    self.free.borrow_mut().push(id);
                    drop(tasks);
                    drop(future);
                }
                None => {}
            }
        }
        self.is_running.set(false);
        !ready.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.borrow().iter().all(Option::is_none)
    }

    /// Drops all tasks. Whoever waits for them gets an error.
    pub fn clear(&self) {
        self.clears.set(self.clears.get().wrapping_add(1));
        let mut dropped = Vec::new();
        {
            let mut tasks = self.tasks.borrow_mut();
            let mut free = self.free.borrow_mut();
            for (id, slot) in tasks.iter_mut().enumerate() {
                match slot {
                    Some(task) if task.future.is_none() => task.is_cancelled = true,
                    Some(_) => {
                        dropped.extend(slot.take());
                        free.push(id);
                    }
                    None => {}
                }
            }
        }
        // Dropping them can lead back here.
        drop(dropped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn tasks_start_at_once_and_go_on_when_woken() {
        let executor = Executor::default();
        let (completer, first) = Promise::new();
        let started = Rc::new(Cell::new(false));
        let second = executor.spawn({
            let started = started.clone();
            async move {
                started.set(true);
                Ok(first.await? + 1)
            }
        });
        assert!(started.get());
        assert!(!executor.run_ready());
        completer.complete(Ok(1));
        assert!(second.result().is_none());
        assert!(executor.queue.has_work());
        assert!(executor.run_ready());
        assert_eq!(second.result().unwrap().unwrap(), 2);
        assert!(executor.is_empty());
    }

    #[test]
    fn dropped_tasks_are_cancelled() {
        let executor = Executor::default();
        let (_completer, never) = Promise::<()>::new();
        let task = executor.spawn(never);
        executor.clear();
        assert!(matches!(task.result(), Some(Err(AssetError::Cancelled))));
        let next = executor.spawn(async { Ok(1) });
        assert_eq!(next.result().unwrap().unwrap(), 1);
    }

    #[test]
    fn tasks_that_drop_all_tasks_do_not_go_on() {
        for is_later in [false, true] {
            let executor = Rc::new(Executor::default());
            let goes_on = Rc::new(Cell::new(false));
            let task = executor.spawn({
                let (executor, goes_on) = (executor.clone(), goes_on.clone());
                async move {
                    if is_later {
                        yield_now().await;
                    }
                    executor.clear();
                    yield_now().await;
                    goes_on.set(true);
                    Ok(())
                }
            });
            for _ in 0..3 {
                executor.run_ready();
            }
            assert!(matches!(task.result(), Some(Err(AssetError::Cancelled))));
            assert!(!goes_on.get() && executor.is_empty());
            let next = executor.spawn(async { Ok(1) });
            assert_eq!(next.result().unwrap().unwrap(), 1);
        }
    }

    #[test]
    fn tasks_that_run_others_can_still_be_woken() {
        let executor = Rc::new(Executor::default());
        let task = executor.spawn({
            let executor = executor.clone();
            async move {
                yield_now().await;
                let mut has_waited = false;
                std::future::poll_fn(|cx| {
                    if std::mem::replace(&mut has_waited, true) {
                        return Poll::Ready(Ok(()));
                    }
                    cx.waker().wake_by_ref();
                    executor.run_ready();
                    Poll::Pending
                })
                .await
            }
        });
        for _ in 0..3 {
            executor.run_ready();
        }
        assert!(task.is_finished());
    }

    #[test]
    fn all_fails_with_the_first_error() {
        let executor = Executor::default();
        let (first, a) = Promise::new();
        let (second, b) = Promise::new();
        let both = executor.spawn(all(vec![a.clone(), b.clone()]));
        second.complete(Ok(2));
        executor.run_ready();
        assert!(!both.is_finished());
        first.complete(Ok(1));
        executor.run_ready();
        assert_eq!(both.result().unwrap().unwrap(), [1, 2]);

        let (_never, c) = Promise::new();
        let (failing, d) = Promise::<i32>::new();
        let both = executor.spawn(all(vec![c, d]));
        failing.complete(Err(AssetError::NoSource));
        executor.run_ready();
        assert!(matches!(both.result(), Some(Err(AssetError::NoSource))));
    }
}

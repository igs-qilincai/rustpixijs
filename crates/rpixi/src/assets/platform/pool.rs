//! Threads that read and decode files.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

use crate::assets::AssetError;
use crate::assets::task::lock;

/// A thread without work ends after this time.
const IDLE_TIME: Duration = Duration::from_secs(5);
const MAX_THREADS: usize = 8;

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    jobs: VecDeque<Job>,
    timers: Vec<(Instant, Job)>,
    threads: usize,
    idle: usize,
    is_closed: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// Starts threads when there is work, and ends them when it is dropped.
#[derive(Default)]
pub(super) struct Pool(Arc<Shared>);

impl Pool {
    /// Runs a function on another thread. A panic becomes an error.
    pub fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> Result<T, AssetError> + Send + 'static,
    ) -> Pending<T> {
        let (slot, pending) = Pending::new();
        self.add(|state| {
            state.jobs.push_back(Box::new(move || {
                let result = catch_unwind(AssertUnwindSafe(job));
                let crash = |_| Err(AssetError::Io("a decoder has crashed".to_owned()));
                slot.set(result.unwrap_or_else(crash));
            }));
        });
        pending
    }

    pub fn sleep(&self, duration: Duration) -> Pending<()> {
        let (slot, pending) = Pending::new();
        self.add(|state| {
            let now = Instant::now();
            let end = now.checked_add(duration).unwrap_or(now);
            state.timers.push((end, Box::new(move || slot.set(Ok(())))));
        });
        pending
    }

    fn add(&self, change: impl FnOnce(&mut State)) {
        let mut state = lock(&self.0.state);
        change(&mut state);
        let limit = thread::available_parallelism().map_or(1, |count| count.get().min(MAX_THREADS));
        if state.idle < state.jobs.len().max(1) && state.threads < limit {
            let shared = self.0.clone();
            let builder = thread::Builder::new().name("rpixi-assets".to_owned());
            if builder.spawn(move || shared.work()).is_ok() {
                state.threads += 1;
            } else if state.threads == 0 {
                // Without any thread the work would wait for ever. Dropping it reports an error.
                state.jobs.clear();
                state.timers.clear();
            }
        }
        drop(state);
        self.0.changed.notify_one();
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let mut state = lock(&self.0.state);
        state.is_closed = true;
        let work = (
            std::mem::take(&mut state.jobs),
            std::mem::take(&mut state.timers),
        );
        drop(state);
        drop(work);
        self.0.changed.notify_all();
    }
}

impl Shared {
    fn work(&self) {
        let mut state = lock(&self.state);
        let mut idle_since = Instant::now();
        while !state.is_closed {
            let now = Instant::now();
            let due = state.timers.iter().position(|(end, _)| *end <= now);
            let job = match due {
                Some(index) => Some(state.timers.swap_remove(index).1),
                None => state.jobs.pop_front(),
            };
            if let Some(job) = job {
                drop(state);
                job();
                state = lock(&self.state);
                idle_since = Instant::now();
                continue;
            }
            let next_timer = state.timers.iter().map(|(end, _)| *end).min();
            let end = next_timer.unwrap_or(idle_since + IDLE_TIME);
            if end <= now {
                break;
            }
            state.idle += 1;
            state = self
                .changed
                .wait_timeout(state, end - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            state.idle -= 1;
        }
        state.threads -= 1;
    }
}

struct Slot<T> {
    result: Option<Result<T, AssetError>>,
    waker: Option<Waker>,
}

/// Fills a [`Pending`]. If it is dropped before, the result is an error.
struct Setter<T>(Option<Arc<Mutex<Slot<T>>>>);

impl<T> Setter<T> {
    fn set(mut self, result: Result<T, AssetError>) {
        self.finish(result);
    }

    fn finish(&mut self, result: Result<T, AssetError>) {
        let Some(slot) = self.0.take() else { return };
        let waker = {
            let mut slot = lock(&slot);
            slot.result = Some(result);
            slot.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> Drop for Setter<T> {
    fn drop(&mut self) {
        self.finish(Err(AssetError::Cancelled));
    }
}

/// What another thread is working on.
pub(super) struct Pending<T>(Arc<Mutex<Slot<T>>>);

impl<T> Pending<T> {
    fn new() -> (Setter<T>, Self) {
        let slot = Arc::new(Mutex::new(Slot {
            result: None,
            waker: None,
        }));
        (Setter(Some(slot.clone())), Self(slot))
    }
}

impl<T> Future for Pending<T> {
    type Output = Result<T, AssetError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = lock(&self.0);
        match slot.result.take() {
            Some(result) => Poll::Ready(result),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn wait<T>(pending: Pending<T>) -> Result<T, AssetError> {
        pollster::block_on(pending)
    }

    #[test]
    fn work_runs_at_the_same_time() {
        if thread::available_parallelism().map_or(1, |count| count.get()) < 2 {
            return;
        }
        let pool = Pool::default();
        let (sender, receiver) = mpsc::channel();
        // The first job can only end if the second one runs, too.
        let first = pool.run(move || receiver.recv().map_err(|_| AssetError::Cancelled));
        let second = pool.run(move || {
            sender.send(7).ok();
            Ok(())
        });
        assert_eq!(wait(first).unwrap(), 7);
        wait(second).unwrap();
    }

    #[test]
    fn a_crash_is_an_error() {
        let pool = Pool::default();
        let crashed = pool.run(|| -> Result<(), AssetError> { std::panic::panic_any(()) });
        assert!(matches!(wait(crashed), Err(AssetError::Io(_))));
        assert_eq!(wait(pool.run(|| Ok(1))).unwrap(), 1);
    }

    #[test]
    fn dropping_the_pool_ends_what_waits() {
        let pool = Pool::default();
        let sleeping = pool.sleep(Duration::from_secs(3600));
        drop(pool);
        assert!(matches!(wait(sleeping), Err(AssetError::Cancelled)));
        let pool = Pool::default();
        let start = Instant::now();
        wait(pool.sleep(Duration::from_millis(20))).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(20));
    }
}

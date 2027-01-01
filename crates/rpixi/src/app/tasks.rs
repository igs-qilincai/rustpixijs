//! Work that takes longer than a frame.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context as TaskContext, Poll, Wake, Waker};

use rpixi_core::interface::LocalFuture;

use super::Context;

/// Identifies what was started with [`Context::spawn`]. Never used twice by an application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(u64);

/// Runs with the result, once there is a context to lend.
pub(super) type Finish = Box<dyn FnOnce(&mut Context<'_>)>;

/// Tells whoever runs the application that something can go on. Other threads use it, too.
#[derive(Default)]
pub(super) struct Work {
    is_waiting: AtomicBool,
    drivers: Mutex<Vec<Waker>>,
}

impl Work {
    pub fn notify(&self) {
        self.is_waiting.store(true, Ordering::Release);
        let drivers = std::mem::take(&mut *self.lock());
        for driver in drivers {
            driver.wake();
        }
    }

    /// Wakes `driver` once, the next time that something can go on.
    pub fn add_driver(&self, driver: &Waker) {
        let mut drivers = self.lock();
        if !drivers.iter().any(|other| other.will_wake(driver)) {
            drivers.push(driver.clone());
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.is_waiting.load(Ordering::Acquire)
    }

    /// Has to be called before looking for work.
    pub fn start(&self) {
        self.is_waiting.store(false, Ordering::Release);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Waker>> {
        self.drivers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Wake for Work {
    fn wake(self: Arc<Self>) {
        self.notify();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.notify();
    }
}

struct TaskWaker {
    is_ready: AtomicBool,
    work: Arc<Work>,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if !self.is_ready.swap(true, Ordering::AcqRel) {
            self.work.notify();
        }
    }
}

struct Task {
    id: TaskId,
    future: LocalFuture<'static, Finish>,
    waker: Arc<TaskWaker>,
    is_background: bool,
}

#[derive(Default)]
pub(super) struct Tasks {
    /// In the order in which they were started.
    tasks: Vec<Task>,
    last_id: u64,
    work: Arc<Work>,
}

impl Tasks {
    pub const fn work(&self) -> &Arc<Work> {
        &self.work
    }

    pub fn spawn(&mut self, future: LocalFuture<'static, Finish>) -> TaskId {
        self.add(future, false)
    }

    /// Nobody waits for the end of this one.
    pub fn spawn_in_background(&mut self, future: LocalFuture<'static, Finish>) {
        self.add(future, true);
    }

    fn add(&mut self, future: LocalFuture<'static, Finish>, is_background: bool) -> TaskId {
        self.last_id += 1;
        let id = TaskId(self.last_id);
        self.tasks.push(Task {
            id,
            future,
            waker: Arc::new(TaskWaker {
                is_ready: AtomicBool::new(true),
                work: self.work.clone(),
            }),
            is_background,
        });
        self.work.notify();
        id
    }

    pub fn cancel(&mut self, id: TaskId) -> bool {
        let index = self.tasks.iter().position(|task| task.id == id);
        index.map(|index| self.tasks.remove(index)).is_some()
    }

    /// Whether there is nothing to wait for.
    pub fn is_empty(&self) -> bool {
        self.tasks.iter().all(|task| task.is_background)
    }

    /// Those that can go on.
    pub fn ready(&self) -> Vec<TaskId> {
        let is_ready = |task: &&Task| task.waker.is_ready.load(Ordering::Acquire);
        self.tasks
            .iter()
            .filter(is_ready)
            .map(|task| task.id)
            .collect()
    }

    /// Lets a task go on. Returns what to do at its end.
    pub fn poll(&mut self, id: TaskId) -> Option<Finish> {
        let index = self.tasks.iter().position(|task| task.id == id)?;
        let task = &mut self.tasks[index];
        task.waker.is_ready.store(false, Ordering::Release);
        let waker = Waker::from(task.waker.clone());
        match task
            .future
            .as_mut()
            .poll(&mut TaskContext::from_waker(&waker))
        {
            Poll::Ready(finish) => {
                self.tasks.remove(index);
                Some(finish)
            }
            Poll::Pending => None,
        }
    }
}

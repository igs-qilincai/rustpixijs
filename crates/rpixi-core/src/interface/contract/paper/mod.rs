//! The smallest versions of the real views.

mod effects;
mod graphics;
mod materials;
mod mesh;
mod particles;
mod spine;
mod text;

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// For futures that are ready at once.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the future is not ready"),
    }
}

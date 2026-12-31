//! Limits that keep a drawing from stopping the application or using up the memory.
//!
//! PixiJS has none. These are as high as possible, so that it needs seconds for whatever reaches them.

/// What comes after a limit was reached is left out, with a message in the log.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    /// Of a path. One curve or arc can have thousands.
    pub points: usize,
    /// For finding out which polygons of a path are holes, one for each pair of points
    pub hole_steps: u64,
    /// For dividing all polygons of a drawing into triangles, which can take about 40 seconds, or minutes if a polygon
    /// has millions of points in no order
    pub divide_steps: u64,
    /// Of a drawing
    pub vertices: usize,
    /// Of a smooth drawing, whose vertices have 10 or 16 of these numbers besides the position. A list in a browser can
    /// have 2 GB, and doubles its size when it is full.
    pub extras: usize,
}

const LIMITS: Limits = Limits {
    points: 1 << 23,
    hole_steps: 1 << 33,
    divide_steps: 1 << 32,
    vertices: 1 << 25,
    extras: 3 << 26,
};

#[cfg(not(test))]
pub(super) const fn limits() -> Limits {
    LIMITS
}

#[cfg(test)]
pub(super) use lowered::{limits, with_limits};

/// It takes too long and too much memory for most tests to reach the real ones.
#[cfg(test)]
mod lowered {
    use std::cell::Cell;

    use super::{LIMITS, Limits};

    thread_local! {
        static LOWERED: Cell<Limits> = const { Cell::new(LIMITS) };
    }

    pub fn limits() -> Limits {
        LOWERED.get()
    }

    pub fn with_limits<T>(lower: impl FnOnce(&mut Limits), run: impl FnOnce() -> T) -> T {
        let mut limits = LIMITS;
        lower(&mut limits);
        LOWERED.set(limits);
        let result = run();
        LOWERED.set(LIMITS);
        result
    }
}

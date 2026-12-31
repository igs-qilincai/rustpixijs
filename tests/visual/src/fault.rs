//! Defects the self-test injects. Every one of them has to end in a failed run.

use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    // The next ones are shown by the test double.
    /// Nothing is drawn.
    Blank,
    /// The picture is moved by a few pixels.
    Shift,
    /// Red and blue are swapped.
    Recolor,
    /// The picture has one row less.
    Resize,
    /// The scene reports an error.
    Error,
    Panic,
    /// The scene waits for something that never happens.
    Hang,
    /// The scene never gives control back.
    Spin,
    /// Another backend than the requested one is used. Also shown by rpixi, in the browser.
    Fallback,
    // The next ones are shown by rpixi, by one sprite in the middle of the drawing order.
    MissingSprite,
    WrongTexture,
    /// The sprite is one pixel further to the right.
    MovedSprite,
    WrongTint,
}

impl Fault {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "blank" => Self::Blank,
            "shift" => Self::Shift,
            "recolor" => Self::Recolor,
            "resize" => Self::Resize,
            "error" => Self::Error,
            "panic" => Self::Panic,
            "hang" => Self::Hang,
            "spin" => Self::Spin,
            "fallback" => Self::Fallback,
            "missing-sprite" => Self::MissingSprite,
            "wrong-texture" => Self::WrongTexture,
            "moved-sprite" => Self::MovedSprite,
            "wrong-tint" => Self::WrongTint,
            _ => return None,
        })
    }
}

thread_local! {
    static FAULT: Cell<Option<Fault>> = const { Cell::new(None) };
}

/// Makes every scene drawn on this thread from now on show the defect.
pub fn inject(fault: Option<Fault>) {
    FAULT.set(fault);
}

pub fn injected() -> Option<Fault> {
    FAULT.get()
}

//! Damaged fonts must be refused or drawn wrongly, but never panic, hang or take much memory.
//!
//! In a file of its own because the allocator counts everything the process does.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::layout_text;
use rpixi_text::raster::rasterize;
use rpixi_text::style::{LineJoin, StrokeShape, TextStyle};

/// For one font, including the text drawn with it. Usual are a few megabytes and milliseconds.
const MAX_BYTES: usize = 128 << 20;
const MAX_TIME: Duration = Duration::from_secs(10);

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

fn damage(original: &[u8], round: usize, random: &mut Random) -> Vec<u8> {
    let mut data = original.to_vec();
    if round.is_multiple_of(4) {
        data.truncate(random.below(original.len()));
    }
    // Few of the many outlines are drawn, so some rounds damage half a percent of the file.
    let count = if round % 10 == 1 {
        data.len() / 200
    } else {
        random.below(12)
    };
    for _ in 0..count {
        // Damage the headers and tables more often than the outlines.
        let limit = if round.is_multiple_of(2) {
            2000
        } else {
            data.len()
        };
        if !data.is_empty() {
            let at = random.below(limit.min(data.len()));
            data[at] = random.next() as u8;
        }
    }
    // Embedded images that claim another size.
    if round % 8 == 3 {
        let headers: Vec<usize> = data
            .windows(4)
            .enumerate()
            .filter(|(_, bytes)| bytes == b"IHDR")
            .map(|(at, _)| at + 4)
            .collect();
        for at in headers {
            let size = random.next() >> random.below(32);
            if let Some(bytes) = data.get_mut(at..at + 8) {
                bytes.copy_from_slice(&size.to_be_bytes());
            }
        }
    }
    data
}

fn draw(data: Vec<u8>, other_size: f32) {
    let mut fonts = FontLibrary::new();
    if fonts.add(data, &FontDescriptor::default()).is_err() {
        return;
    }
    let stroke = StrokeShape {
        width: 3.0,
        join: LineJoin::Miter,
        miter_limit: 10.0,
    };
    for text in ["AVA fi é", "中文，龘", "😀👍🏽", "\u{5D0}\u{5D1}"] {
        let Ok(layout) = layout_text(&mut fonts, text, &TextStyle::default()) else {
            continue;
        };
        for glyph in &layout.glyphs {
            for (size, stroke) in [(20.0, None), (20.0, Some(stroke)), (other_size, None)] {
                rasterize(&mut fonts, &glyph.raster(size, 1.0, stroke).0);
            }
        }
    }
}

/// `DAMAGED_FONT_ROUNDS` and `DAMAGED_FONT_SEED` ask for more and for other damage.
#[test]
fn damaged_fonts_do_not_panic_or_run_away() {
    let setting = |name: &str, default: u64| {
        std::env::var(name).map_or(default, |value| value.parse().expect("a number"))
    };
    let rounds = setting("DAMAGED_FONT_ROUNDS", 100) as usize;
    let mut random = Random(setting("DAMAGED_FONT_SEED", 0xDEAD_BEEF_CAFE_F00D));
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");

    for name in [
        "RpixiTestSans.ttf",
        "RpixiTestTC.otf",
        "RpixiTestEmoji.ttf",
        "RpixiTestEmojiBitmap.ttf",
        "RpixiTestHebrew.ttf",
        "RpixiTestVariable.ttf",
    ] {
        let original = std::fs::read(directory.join(name)).unwrap();
        let (mut worst_time, mut worst_memory) = (Duration::ZERO, 0);
        for round in 0..rounds {
            let data = damage(&original, round, &mut random);
            let before = LIVE.load(Ordering::Relaxed);
            PEAK.store(before, Ordering::Relaxed);
            let start = Instant::now();
            let other_size = match round % 16 {
                // Slow, so only sometimes.
                5 => 1500.0,
                6 => 0.7,
                7 => 90.0,
                _ => 1e6,
            };
            // On a thread, so that a font that never finishes fails the test too.
            let (sender, receiver) = mpsc::channel();
            let worker = thread::spawn(move || {
                draw(data, other_size);
                sender.send(())
            });
            let result = receiver.recv_timeout(MAX_TIME);
            let time = start.elapsed();
            let memory = PEAK.load(Ordering::Relaxed) - before;
            assert_ne!(
                result,
                Err(mpsc::RecvTimeoutError::Timeout),
                "{name}, round {round}: still drawing after {time:?}, using {memory} bytes"
            );
            assert!(worker.join().is_ok(), "{name}, round {round}");
            assert!(memory < MAX_BYTES, "{name}, round {round}: {memory} bytes");
            worst_time = worst_time.max(time);
            worst_memory = worst_memory.max(memory);
        }
        println!("{name}: at most {worst_time:?} and {worst_memory} bytes");
    }
}

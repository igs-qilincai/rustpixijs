//! Damaged fonts must be refused or drawn wrongly, but never panic, hang or take much memory.
//!
//! Most are damaged at random. The glyphs made of many layers at the end are not, because no random
//! damage gets there.
//!
//! In a file of its own because the allocator counts everything the process does.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::layout_text;
use rpixi_text::raster::{GlyphImage, rasterize};
use rpixi_text::style::{FontStyle, LineJoin, StrokeStyle, TextStyle};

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
    let stroke = StrokeStyle {
        width: 3.0,
        join: LineJoin::Miter,
        ..StrokeStyle::default()
    };
    for (text, font_weight) in [
        ("AVA fi é", 400),
        ("AVA T-y n\u{303}\u{2003}", 700),
        ("中文，龘", 400),
        ("😀👍🏽", 400),
        ("😀", 900),
        ("\u{5D0}\u{5D1}", 400),
    ] {
        let style = TextStyle {
            font_weight,
            font_style: if font_weight == 900 {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..TextStyle::default()
        };
        let Ok(layout) = layout_text(&mut fonts, text, &style) else {
            continue;
        };
        for glyph in &layout.glyphs {
            for (size, stroke) in [(20.0, None), (20.0, Some(&stroke)), (other_size, None)] {
                rasterize(&mut fonts, &glyph.raster(size, 1.0, stroke).0);
            }
        }
    }
}

/// Runs `draw` and fails if it takes too long or too much memory.
fn measure(what: &str, draw: impl FnOnce() + Send + 'static) -> (Duration, usize) {
    // Tests run at the same time, but the allocator cannot tell them apart.
    static ALONE: Mutex<()> = Mutex::new(());
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);

    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let start = Instant::now();
    // On a thread, so that a font that never finishes fails the test too.
    let (sender, receiver) = mpsc::channel();
    let worker = thread::spawn(move || {
        draw();
        sender.send(())
    });
    let result = receiver.recv_timeout(MAX_TIME);
    let time = start.elapsed();
    let memory = PEAK.load(Ordering::Relaxed).saturating_sub(before);
    assert_ne!(
        result,
        Err(mpsc::RecvTimeoutError::Timeout),
        "{what}: still drawing after {time:?}, using {memory} bytes"
    );
    assert!(worker.join().is_ok(), "{what}");
    assert!(memory < MAX_BYTES, "{what}: {memory} bytes");
    (time, memory)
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
        "RpixiTestSized.ttf",
        "RpixiTestOptical.ttf",
    ] {
        let original = std::fs::read(directory.join(name)).unwrap();
        let (mut worst_time, mut worst_memory) = (Duration::ZERO, 0);
        for round in 0..rounds {
            let data = damage(&original, round, &mut random);
            let other_size = match round % 16 {
                // Slow, so only sometimes.
                5 => 1500.0,
                6 => 0.7,
                7 => 90.0,
                _ => 1e6,
            };
            let what = format!("{name}, round {round}");
            let (time, memory) = measure(&what, move || draw(data, other_size));
            worst_time = worst_time.max(time);
            worst_memory = worst_memory.max(memory);
        }
        println!("{name}: at most {worst_time:?} and {worst_memory} bytes");
    }
}

/// `RpixiTestEmoji.ttf` with other pictures: every color glyph consists of `layers` layers, each of them
/// one em square drawn with `points` points.
fn layered_font(layers: u16, points: u16) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut font = std::fs::read(path.join("tests/fonts/RpixiTestEmoji.ttf")).unwrap();
    let em = u16_at(table(&font, b"head"), 18);
    let last_glyph = u16_at(table(&font, b"maxp"), 4) - 1;

    // The last glyph becomes the square. Nearly all of its points are in the first corner.
    let mut glyphs = table(&font, b"glyf").to_vec();
    let start = glyphs.len() as u32;
    for value in [1, 0, 0, em, em, points - 1, 0] {
        glyphs.extend(value.to_be_bytes());
    }
    glyphs.extend(std::iter::repeat_n(0x31, usize::from(points) - 3));
    glyphs.extend([0x21, 0x11, 0x21]);
    for distance in [em, em.wrapping_neg(), em] {
        glyphs.extend(distance.to_be_bytes());
    }
    glyphs.resize(glyphs.len().next_multiple_of(4), 0);

    let is_long = u16_at(table(&font, b"head"), 50) == 1;
    let mut locations = table(&font, b"loca").to_vec();
    for (glyph, offset) in [(last_glyph, start), (last_glyph + 1, glyphs.len() as u32)] {
        let glyph = usize::from(glyph);
        if is_long {
            locations[glyph * 4..][..4].copy_from_slice(&offset.to_be_bytes());
        } else {
            locations[glyph * 2..][..2].copy_from_slice(&(offset as u16 / 2).to_be_bytes());
        }
    }

    let colors = table(&font, b"COLR");
    let count = u16_at(colors, 2);
    let mut layered = Vec::new();
    let head = [0, count, 0, 14, 0, 14 + count * 6, layers];
    layered.extend(head.into_iter().flat_map(u16::to_be_bytes));
    for record in colors[14..].as_chunks::<6>().0.iter().take(count.into()) {
        layered.extend(&record[..2]);
        layered.extend([0, 0]);
        layered.extend(layers.to_be_bytes());
    }
    for _ in 0..layers {
        layered.extend(last_glyph.to_be_bytes());
        layered.extend([0, 0]);
    }

    replace_table(&mut font, b"glyf", &glyphs);
    replace_table(&mut font, b"loca", &locations);
    replace_table(&mut font, b"COLR", &layered);
    font
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> usize {
    usize::from(u16_at(data, at)) << 16 | usize::from(u16_at(data, at + 2))
}

/// Position of the entry for a table in the directory of the file.
fn directory_entry(font: &[u8], tag: &[u8; 4]) -> usize {
    let mut entries = (0..usize::from(u16_at(font, 4))).map(|index| 12 + index * 16);
    entries.find(|at| font[*at..].starts_with(tag)).unwrap()
}

fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> &'a [u8] {
    let entry = directory_entry(font, tag);
    &font[u32_at(font, entry + 8)..][..u32_at(font, entry + 12)]
}

fn replace_table(font: &mut Vec<u8>, tag: &[u8; 4], table: &[u8]) {
    let entry = directory_entry(font, tag);
    font.resize(font.len().next_multiple_of(4), 0);
    let start = font.len() as u32;
    font[entry + 8..entry + 12].copy_from_slice(&start.to_be_bytes());
    font[entry + 12..entry + 16].copy_from_slice(&(table.len() as u32).to_be_bytes());
    font.extend(table);
}

fn draw_emoji(font: Vec<u8>, size: f32) -> Option<GlyphImage> {
    let mut fonts = FontLibrary::new();
    fonts.add(font, &FontDescriptor::default()).unwrap();
    let layout = layout_text(&mut fonts, "😀", &TextStyle::default()).unwrap();
    rasterize(&mut fonts, &layout.glyphs[0].raster(size, 1.0, None).0)
}

#[test]
fn layers_are_limited_before_they_take_memory() {
    let (time, memory) = measure("as many large layers as possible", || {
        assert_eq!(draw_emoji(layered_font(u16::MAX, 3000), 20.0), None);
    });
    println!("65,535 layers of 3,000 points: {time:?} and {memory} bytes");

    // Neither many layers nor many points are a problem on their own.
    measure("many layers or many points", || {
        for (layers, points) in [(2000, 100), (50, 3000)] {
            let image = draw_emoji(layered_font(layers, points), 20.0).unwrap();
            assert_eq!((image.width, image.height), (20, 20));
        }
    });
}

#[test]
fn the_area_of_all_layers_is_limited() {
    measure("30 layers of 4 million pixels", || {
        assert_eq!(draw_emoji(layered_font(30, 4), 2000.0), None);
        assert!(draw_emoji(layered_font(30, 4), 200.0).is_some());
    });
}

//! Time and allocations of one update of a text that changes. See `EVALUATION.md`.
//!
//! cargo run --release -p rpixi-text --example update_bench

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use rpixi_core::interface::{FrameInput, NodeId, NodeKind, View};
use rpixi_core::scene::Scene;
use rpixi_text::atlas::GlyphAtlas;
use rpixi_text::bitmap_font::BitmapFace;
use rpixi_text::bitmap_layout::BitmapTextLayout;
use rpixi_text::bitmap_library::BitmapFontLibrary;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::dynamic_font::{DynamicBitmapFont, DynamicFontOptions};
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::TextLayout;
use rpixi_text::split::TextSplit;
use rpixi_text::style::{
    DropShadow, FillStyle, LineBreak, StrokeStyle, TagStyle, TextAlign, TextStyle,
};
use rpixi_text::text::Text;

/// Counts calls that get memory, including those that enlarge a buffer.
struct Counting;

static COUNT: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the allocator of the system unchanged.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        COUNT.fetch_add(1, Relaxed);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const UPDATES: usize = 2000;

/// Calls `update` with increasing numbers. Prints the fastest of ten rounds, and the allocations of the last one.
fn measure(name: &str, mut update: impl FnMut(usize)) {
    let mut step = 0;
    let mut fastest = f64::INFINITY;
    let mut allocations = 0;
    for _ in 0..10 {
        let (before, start) = (COUNT.load(Relaxed), Instant::now());
        for _ in 0..UPDATES {
            update(step);
            step += 1;
        }
        fastest = fastest.min(start.elapsed().as_secs_f64());
        allocations = COUNT.load(Relaxed) - before;
    }
    println!(
        "{name:<46} {:>8.2} µs {:>8.2} allocations",
        fastest * 1e6 / UPDATES as f64,
        allocations as f64 / UPDATES as f64
    );
}

/// Writes into a buffer that is used again, so that the text itself does not count.
fn write(buffer: &mut String, arguments: std::fmt::Arguments<'_>) {
    buffer.clear();
    std::fmt::Write::write_fmt(buffer, arguments).unwrap();
}

/// Everything a renderer reads for each image.
fn visit(layout: &TextLayout) {
    for draw in layout.draws(1.0) {
        black_box((draw.key, draw.x, draw.y, draw.style.fill.color));
    }
}

fn library_of(files: &[&str]) -> Result<FontLibrary, Box<dyn std::error::Error>> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
    let mut fonts = FontLibrary::new();
    for file in files {
        let data = std::fs::read(directory.join(file))?;
        fonts.add(data, &FontDescriptor::default())?;
    }
    Ok(fonts)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut fonts = library_of(&["RpixiTestSans.ttf", "RpixiTestTC.otf"])?;
    let style = TextStyle {
        font_family: vec!["Rpixi Test Sans".to_owned(), "Rpixi Test TC".to_owned()],
        ..TextStyle::default()
    };
    let paragraph_style = TextStyle {
        word_wrap: true,
        word_wrap_width: 400.0,
        align: TextAlign::Center,
        ..style.clone()
    };
    let chinese_style = TextStyle {
        line_break: LineBreak::Unicode,
        ..paragraph_style.clone()
    };
    let tag = TagStyle {
        font_size: Some(40.0),
        stroke: Some(Some(StrokeStyle::default())),
        ..TagStyle::default()
    };
    let tagged_style = TextStyle {
        tag_styles: Some(std::rc::Rc::new([("b".to_owned(), tag)])),
        ..paragraph_style.clone()
    };
    const LATIN: &str = "The quick brown fox jumps over the lazy dog, and the dog does not mind at all. \
        Every line of this paragraph is centered and wraps at four hundred pixels, like a dialog box.";
    const CHINESE: &str =
        "玩家完成每日任務後，即可獲得「黃金寶箱」一個（每日限領三次）；活動期間登入再送100枚金幣！";

    let mut buffer = String::with_capacity(1024);
    let mut layout = TextLayout::default();
    println!("Text");
    layout.update(&mut fonts, LATIN, &paragraph_style)?;
    measure("nothing changed, 172 characters", |_| {
        black_box(layout.update(&mut fonts, LATIN, &paragraph_style)).ok();
    });
    let mut colored = paragraph_style.clone();
    measure("color changed, 172 characters", |step| {
        colored.fill.color[0] = (step % 256) as f32 / 255.0;
        black_box(layout.update(&mut fonts, LATIN, &colored)).ok();
    });
    measure("reading what to draw, 172 characters", |_| visit(&layout));
    measure("new number, \"Score: 12345\"", |step| {
        write(&mut buffer, format_args!("Score: {}", 10_000 + step));
        black_box(layout.update(&mut fonts, &buffer, &style)).ok();
    });
    // Words that were used before are not shaped again.
    measure("new number of 100, \"Score: 42\"", |step| {
        write(&mut buffer, format_args!("Score: {}", step % 100));
        black_box(layout.update(&mut fonts, &buffer, &style)).ok();
    });
    for (name, text, style) in [
        (
            "new number in front of 172 characters",
            LATIN,
            &paragraph_style,
        ),
        ("the same with two tags", LATIN, &tagged_style),
        (
            "new number in front of 47 Chinese characters",
            CHINESE,
            &chinese_style,
        ),
    ] {
        measure(name, |step| {
            let number = step % 100;
            match style.tag_styles {
                Some(_) => write(&mut buffer, format_args!("<b>{number}</b> {text}<b>!</b>")),
                None => write(&mut buffer, format_args!("{number} {text}")),
            }
            black_box(layout.update(&mut fonts, &buffer, style)).ok();
        });
    }
    let mut split = TextSplit::default();
    layout.update(&mut fonts, LATIN, &paragraph_style)?;
    measure("splitting 172 characters", |_| {
        black_box(split.update(&mut fonts, &layout)).ok();
    });

    println!("Text whose size changes with every update");
    for family in ["Sans", "Sized", "Optical"] {
        let mut fonts = library_of(&[&format!("RpixiTest{family}.ttf")])?;
        let mut style = TextStyle {
            font_family: vec![format!("Rpixi Test {family}")],
            ..paragraph_style.clone()
        };
        // None of the sizes comes again while it is known.
        measure(&format!("172 characters, \"{family}\""), |step| {
            style.font_size = 8.0 + (step % 1000) as f32 * 0.137;
            black_box(layout.update(&mut fonts, LATIN, &style)).ok();
        });
        style.font_size = 20.0;
        measure(
            &format!("the same size, new number, \"{family}\""),
            |step| {
                write(&mut buffer, format_args!("Score: {}", 10_000 + step));
                black_box(layout.update(&mut fonts, &buffer, &style)).ok();
            },
        );
    }

    println!("BitmapText");
    let mut font =
        DynamicBitmapFont::for_all_sizes(&mut fonts, &style, DynamicFontOptions::default())?;
    font.ensure_characters(&mut fonts, LATIN)?;
    font.ensure_characters(&mut fonts, "Score: 0123456789")?;
    let mut layout = BitmapTextLayout::default();
    let visit = |layout: &BitmapTextLayout, face: &BitmapFace| {
        for draw in layout.draws(face) {
            black_box((draw.page, draw.frame, draw.x, draw.y));
        }
    };
    measure("new number, \"Score: 12345\"", |step| {
        write(&mut buffer, format_args!("Score: {}", 10_000 + step));
        layout.update(font.face(), &buffer, &style);
        visit(&layout, font.face());
    });
    measure("the same, looking for new characters as well", |step| {
        write(&mut buffer, format_args!("Score: {}", 10_000 + step));
        font.ensure_characters(&mut fonts, &buffer).unwrap();
        layout.update(font.face(), &buffer, &style);
        visit(&layout, font.face());
    });
    measure("new number in front of 172 characters", |step| {
        write(&mut buffer, format_args!("{} {LATIN}", step % 100));
        layout.update(font.face(), &buffer, &paragraph_style);
        visit(&layout, font.face());
    });

    in_a_scene(&style)?;
    pages_of_an_interface(&style)?;

    let mut fonts = library_of(&["RpixiTestSans.ttf", "RpixiTestTC.otf"])?;
    println!("Bitmap fonts from vector fonts, per glyph");
    const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    for (name, text) in [("62 Latin letters", LETTERS), ("Chinese", CHINESE)] {
        for (what, skip_kerning) in [("measuring", true), ("measuring with kerning", false)] {
            let options = DynamicFontOptions {
                skip_kerning,
                ..DynamicFontOptions::default()
            };
            let mut fastest = f64::INFINITY;
            for _ in 0..5 {
                let mut font =
                    DynamicBitmapFont::for_all_sizes(&mut fonts, &style, options.clone()).unwrap();
                let start = Instant::now();
                let cells = font.ensure_characters(&mut fonts, text).unwrap();
                fastest = fastest.min(start.elapsed().as_secs_f64() / cells.len() as f64);
            }
            println!(
                "{:<46} {:>8.1} µs",
                format!("{name}, {what}"),
                fastest * 1e6
            );
        }
        #[cfg(feature = "distance-fields")]
        distance_fields(&mut fonts, &style, name, text);
    }
    Ok(())
}

/// Many nodes of one kind.
struct Crowd<T> {
    scene: Scene,
    input: FrameInput,
    nodes: Vec<NodeId>,
    kind: PhantomData<T>,
}

impl<T: View> Crowd<T> {
    const TEXTS: usize = 1000;

    fn new(files: &[&str], view: impl Fn(usize) -> T) -> Result<Self, Box<dyn std::error::Error>> {
        let mut scene = Scene::new();
        scene.resources.insert(library_of(files)?);
        scene.resources.insert(BitmapFontLibrary::new());
        scene.resources.insert(GlyphAtlas::new());
        let root = scene.create(NodeKind::Container);
        let mut nodes = Vec::new();
        for index in 0..Self::TEXTS {
            let node = scene.create_view(view(index));
            scene.add_child(root, node)?;
            nodes.push(node);
        }
        let input = FrameInput {
            root,
            resolution: 1.0,
            delta_ms: 16.0,
        };
        Ok(Self {
            scene,
            input,
            nodes,
            kind: PhantomData,
        })
    }

    /// Per text, without a renderer. Uses the upper median (101st of 200 sorted frame times) and allocations
    /// from the last frame measured.
    fn measure(&mut self, name: &str, mut change: impl FnMut(&mut T, usize)) {
        self.measure_nodes(name, |scene, node, step| {
            if let Some(text) = scene.view_mut::<T>(node) {
                change(text, step);
            }
        });
    }

    fn measure_nodes(&mut self, name: &str, mut change: impl FnMut(&mut Scene, NodeId, usize)) {
        // A number that another text had in the frame before would not be shaped again. One step less, and sizes and short
        // numbers would stay the same.
        let steps = Self::TEXTS + 1;
        let mut times = Vec::new();
        let mut allocations = 0;
        // The first change may be none.
        for frame in 1..=200 {
            let (before, start) = (COUNT.load(Relaxed), Instant::now());
            for (index, node) in self.nodes.iter().enumerate() {
                change(&mut self.scene, *node, index + frame * steps);
            }
            black_box(self.scene.update(&self.input));
            let time = start.elapsed().as_secs_f64();
            allocations = COUNT.load(Relaxed) - before;
            times.push(time);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{name:<46} {:>8.2} µs {:>8.3} allocations",
            times[times.len() / 2] * 1e6 / Self::TEXTS as f64,
            allocations as f64 / Self::TEXTS as f64
        );
    }

    fn measure_nothing(&mut self, name: &str) {
        self.measure_nodes(name, |_, _, _| {});
    }
}

/// A number with five digits, which comes again after 90,000 steps.
const fn number(step: usize) -> usize {
    10_000 + step * 31 % 90_000
}

fn in_a_scene(style: &TextStyle) -> Result<(), Box<dyn std::error::Error>> {
    const FILES: [&str; 1] = ["RpixiTestSans.ttf"];

    println!("1000 texts in a scene, per text");
    let mut texts = Crowd::new(&FILES, |index| BitmapText::new(index, style.clone()))?;
    texts.measure_nothing("BitmapText, nothing changed");
    texts.measure("BitmapText, new number, \"Score: 12345\"", |text, step| {
        text.set_text(format_args!("Score: {}", number(step)));
    });
    texts.measure("BitmapText, new size", |text, step| {
        text.style_mut().font_size = 10.0 + (step % 50) as f32;
    });
    texts.measure("BitmapText, new length", |text, step| {
        text.set_text(&"1234567890"[..1 + step % 10]);
    });

    let score = |index| format!("Score: {}", number(index));
    let mut texts = Crowd::new(&FILES, |index| Text::new(score(index), style.clone()))?;
    texts.measure_nothing("Text, nothing changed");
    texts.measure("Text, new number, \"Score: 12345\"", |text, step| {
        text.set_text(format_args!("Score: {}", number(step)));
    });
    texts.measure("Text, one of 100 numbers, \"Score: 42\"", |text, step| {
        text.set_text(format_args!("Score: {}", step % 100));
    });
    texts.measure("Text, one of 50 sizes", |text, step| {
        text.style_mut().font_size = 10.0 + (step % 50) as f32;
    });
    let black = FillStyle {
        color: [0.0; 3],
        ..FillStyle::default()
    };
    let covered = TextStyle {
        stroke: Some(StrokeStyle {
            fill: black,
            width: 3.0,
            ..StrokeStyle::default()
        }),
        drop_shadow: Some(DropShadow::default()),
        ..style.clone()
    };
    let mut texts = Crowd::new(&FILES, |index| Text::new(score(index), covered.clone()))?;
    texts.measure_nodes("Text with a shadow, new alpha", |scene, node, step| {
        scene
            .set_alpha(node, (step % 100) as f32 / 100.0)
            .unwrap_or_default();
    });
    texts.measure("the same, transparent, new number", |text, step| {
        text.set_text(format_args!("Score: {}", number(step)));
    });
    texts.measure(
        "the same with a blurred shadow, new number",
        |text, step| {
            let shadow = text.style_mut().drop_shadow.as_mut();
            shadow.into_iter().for_each(|shadow| shadow.blur = 2.0);
            text.set_text(format_args!("Score: {}", number(step)));
        },
    );
    Ok(())
}

/// What the glyphs of an interface take.
fn pages_of_an_interface(style: &TextStyle) -> Result<(), Box<dyn std::error::Error>> {
    const CHARACTERS: &str = include_str!("../tests/fonts/characters-tc.txt");

    println!("Pages for 500 Chinese characters in the sizes 14, 18 and 24");
    let text: String = CHARACTERS
        .chars()
        .filter(|character| ('\u{4E00}'..='\u{9FFF}').contains(character))
        .take(500)
        .collect();
    for resolution in [1.0, 2.0, 3.0] {
        let mut scene = Scene::new();
        scene.resources.insert(library_of(&["RpixiTestTC.otf"])?);
        scene.resources.insert(GlyphAtlas::new());
        let root = scene.create(NodeKind::Container);
        for font_size in [14.0, 18.0, 24.0] {
            let style = TextStyle {
                font_size,
                ..style.clone()
            };
            let node = scene.create_view(Text::new(&text, style));
            scene.add_child(root, node)?;
        }
        let start = Instant::now();
        let report = scene.update(&FrameInput {
            root,
            resolution,
            delta_ms: 16.0,
        });
        let time = start.elapsed().as_secs_f64() * 1000.0;
        let sizes = scene.textures.iter().map(|(_, source)| {
            let descriptor = source.descriptor();
            (descriptor.width, descriptor.height)
        });
        let sizes: Vec<_> = sizes.collect();
        let pixels: u32 = sizes.iter().map(|(width, height)| width * height).sum();
        println!(
            "resolution {resolution}: {} glyphs in {time:.1} ms, pages {sizes:?}, {:.1} MB",
            report.counters.glyph_rasterizations,
            f64::from(pixels) * 4.0 / 1e6,
        );
    }
    Ok(())
}

#[cfg(feature = "distance-fields")]
fn distance_fields(fonts: &mut FontLibrary, style: &TextStyle, name: &str, text: &str) {
    use rpixi_text::bitmap_font::{DistanceField, DistanceFieldKind};

    for kind in [DistanceFieldKind::Sdf, DistanceFieldKind::Msdf] {
        let field = DistanceField { kind, range: 4.0 };
        let options = DynamicFontOptions {
            distance_field: Some(field),
            ..DynamicFontOptions::default()
        };
        let mut font = DynamicBitmapFont::for_all_sizes(fonts, style, options).unwrap();
        let cells = font.ensure_characters(fonts, text).unwrap();
        let (mut fastest, mut slowest_glyph) = (f64::INFINITY, 0.0_f64);
        for _ in 0..5 {
            let (start, mut slowest) = (Instant::now(), 0.0_f64);
            for cell in &cells {
                let start = Instant::now();
                black_box(cell.distance_field(fonts, field));
                slowest = slowest.max(start.elapsed().as_secs_f64());
            }
            let mean = start.elapsed().as_secs_f64() / cells.len() as f64;
            if mean < fastest {
                (fastest, slowest_glyph) = (mean, slowest);
            }
        }
        println!(
            "{:<46} {:>8.1} µs, slowest {:>8.1} µs",
            format!("{name}, {kind:?} at 100 px"),
            fastest * 1e6,
            slowest_glyph * 1e6
        );
    }
}

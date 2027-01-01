//! Inputs and output format shared by the native and the web evaluation programs.

use std::collections::HashSet;
use std::fmt::Write;

use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::layout::{TextLayout, layout_text};
use rpixi_text::raster::rasterize;
use rpixi_text::style::{
    FontStyle, LineBreak, LineJoin, StrokeStyle, TextAlign, TextStyle, WhiteSpace,
};

/// In this order, so that both programs assign the same face ids.
pub const FONT_FILES: [&str; 8] = [
    "RpixiTestSans.ttf",
    "RpixiTestTC.otf",
    "RpixiTestEmoji.ttf",
    "RpixiTestEmojiBitmap.ttf",
    "RpixiTestHebrew.ttf",
    "RpixiTestVariable.ttf",
    "RpixiTestSized.ttf",
    "RpixiTestOptical.ttf",
];

pub const PARAGRAPH: &str = "玩家完成每日任務後，即可獲得「黃金寶箱」一個（每日限領三次）；活動期間登入再送 100 枚 \
    Premium Coins！若遇到問題，請聯絡客服中心，或寄信至 support-center，我們將於 24 小時內回覆。";

pub struct Case {
    pub name: String,
    pub text: &'static str,
    pub style: TextStyle,
}

fn families(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

pub fn default_style() -> TextStyle {
    TextStyle {
        font_family: families(&["Rpixi Test Sans", "Rpixi Test TC", "Rpixi Test Emoji"]),
        ..TextStyle::default()
    }
}

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut add = |name: &str, text, style| {
        cases.push(Case {
            name: name.to_owned(),
            text,
            style,
        });
    };
    let base = default_style;
    let wrapped = |width: f32| TextStyle {
        word_wrap: true,
        word_wrap_width: width,
        ..default_style()
    };

    add("empty", "", base());
    add(
        "latin",
        "The quick brown fox jumps over the lazy dog.",
        base(),
    );
    add("kerning", "AVATAR Toyota Wave P. LT", base());
    add("accents", "Crème brûlée, Ångström, e\u{301}", base());
    add("newlines", "one\ntwo\r\nthree\rfour\n\nsix", base());
    add("hebrew", "abc \u{5E9}\u{5DC}\u{5D5}\u{5DD} 123 def", base());
    add(
        "hebrew-first",
        "\u{5E9}\u{5DC}\u{5D5}\u{5DD} abc (123)!",
        base(),
    );
    add("cjk", "繁體中文，測試「標點」。", base());
    add("mixed", "獲得 100 枚 Coins！VIP會員", base());
    add(
        "cjk-punctuation",
        "「『（《【，。、；：！？】》）』」……——·～ㄅㄆㄇˊˇˋ˙",
        base(),
    );
    add(
        "cjk-first",
        "Lv.99 鷹酬鬱籲龜鑿灣，AVATAR To\n臺灣龘（永）",
        TextStyle {
            font_family: families(&["Rpixi Test TC"]),
            ..base()
        },
    );
    add("emoji", "Hi 😀🔥 👍🏽 👨‍👩‍👧 🇹🇼 ❤️", base());
    add("missing-glyph", "a\u{0E01}b", base());
    add("separators", "\u{5E9}\u{2029}abc\u{85}\u{1C}x\ty", base());

    for (label, line_break) in [("pixi", LineBreak::Pixi), ("unicode", LineBreak::Unicode)] {
        for break_words in [false, true] {
            for white_space in [WhiteSpace::Normal, WhiteSpace::Pre, WhiteSpace::PreLine] {
                add(
                    &format!("wrap-{label}-{break_words}-{white_space:?}"),
                    PARAGRAPH,
                    TextStyle {
                        break_words,
                        white_space,
                        line_break,
                        ..wrapped(300.0)
                    },
                );
            }
        }
    }
    for align in [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ] {
        add(
            &format!("align-{align:?}"),
            "Justified text with several words on every line of it",
            TextStyle {
                align,
                ..wrapped(200.0)
            },
        );
    }
    add(
        "spacing",
        "Office 間距 e\u{301}",
        TextStyle {
            letter_spacing: 3.5,
            line_height: 40.0,
            leading: 5.0,
            ..base()
        },
    );
    for join in [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel] {
        add(
            &format!("stroke-{join:?}"),
            "Stroke 描邊鬱龍",
            TextStyle {
                stroke: Some(StrokeStyle {
                    width: 4.0,
                    join,
                    ..StrokeStyle::default()
                }),
                ..base()
            },
        );
    }
    add(
        "synthetic",
        "Bold italic",
        TextStyle {
            font_weight: 700,
            font_style: FontStyle::Italic,
            ..base()
        },
    );
    for font_weight in [400, 650, 900] {
        add(
            &format!("variable-{font_weight}"),
            "Variable weight",
            TextStyle {
                font_family: families(&["Rpixi Test Variable"]),
                font_weight,
                ..base()
            },
        );
    }
    for font_size in [8.0, 20.0, 40.0] {
        add(
            &format!("optical-{font_size}"),
            "Letters by font size",
            TextStyle {
                font_family: families(&["Rpixi Test Optical"]),
                font_size,
                ..base()
            },
        );
    }
    add(
        "bitmap-emoji",
        "😀👍🏽",
        TextStyle {
            font_family: families(&["Rpixi Test Emoji Bitmap"]),
            ..base()
        },
    );
    for font_size in [9.5, 14.0, 61.0] {
        add(
            &format!("size-{font_size}"),
            "Size 字級",
            TextStyle {
                font_size,
                ..base()
            },
        );
    }
    cases
}

pub fn add_font(fonts: &mut FontLibrary, data: Vec<u8>) {
    fonts
        .add(data, &FontDescriptor::default())
        .expect("test font");
}

fn fnv1a(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Writes every number a renderer would use. `f32` prints with enough digits to be exact, so equal
/// reports mean bit-identical results.
pub fn report(fonts: &mut FontLibrary) -> String {
    let mut out = String::new();
    let (mut glyph_count, mut image_count) = (0, 0);

    for case in cases() {
        let layout = layout_text(fonts, case.text, &case.style).expect("layout");
        let metrics = layout.font_metrics;
        writeln!(
            out,
            "case {} size {} {} lines {} height {} ascent {} descent {}",
            case.name,
            layout.width,
            layout.height,
            layout.lines.len(),
            layout.line_height,
            metrics.ascent,
            metrics.descent
        )
        .unwrap();
        assert!(
            ["missing-glyph", "separators"].contains(&case.name.as_str())
                || layout.glyphs.iter().all(|glyph| glyph.glyph_id != 0),
            "the test fonts lack a character of {}",
            case.name
        );
        for line in &layout.lines {
            writeln!(
                out,
                " line {} {} {} {:?}",
                line.x,
                line.baseline,
                line.width,
                layout.line_text(line)
            )
            .unwrap();
        }
        for glyph in &layout.glyphs {
            glyph_count += 1;
            writeln!(
                out,
                "  glyph {:?} {} at {} {} advance {} cluster {:?}",
                glyph.face, glyph.glyph_id, glyph.x, glyph.y, glyph.advance, glyph.cluster
            )
            .unwrap();
        }
        image_count += write_images(&mut out, fonts, &layout, &case.style);
    }
    writeln!(out, "total glyphs {glyph_count} images {image_count}").unwrap();
    out
}

fn write_images(
    out: &mut String,
    fonts: &mut FontLibrary,
    layout: &TextLayout,
    style: &TextStyle,
) -> usize {
    let mut seen = HashSet::new();
    for resolution in [1.0, 2.0] {
        for glyph in &layout.glyphs {
            for stroke in [None, style.stroke.as_ref()] {
                let key = glyph.raster(style.font_size, resolution, stroke).0;
                if !seen.insert(key) {
                    continue;
                }
                let kind = if stroke.is_some() { "stroke" } else { "fill" };
                let Some(image) = rasterize(fonts, &key) else {
                    writeln!(out, "  {kind} {} none", glyph.glyph_id).unwrap();
                    continue;
                };
                write!(
                    out,
                    "  {kind} {} {:?} {} {} {}x{} ",
                    glyph.glyph_id, image.content, image.left, image.top, image.width, image.height
                )
                .unwrap();
                if stroke.is_some() {
                    // Round joins go through trigonometry, which differs between platforms, so the
                    // comparison needs the pixels.
                    for value in &image.data {
                        write!(out, "{value:02x}").unwrap();
                    }
                    out.push('\n');
                } else {
                    writeln!(out, "{:016x}", fnv1a(&image.data)).unwrap();
                }
            }
        }
    }
    seen.len()
}

/// Fastest of several batches of `rounds` runs, in microseconds per run. The minimum is the least
/// affected by other work on the machine.
fn fastest(now: &impl Fn() -> f64, rounds: u32, mut run: impl FnMut(u32)) -> f64 {
    (0..10)
        .map(|batch| {
            let start = now();
            for round in 0..rounds {
                run(batch * rounds + round);
            }
            (now() - start) / f64::from(rounds) * 1000.0
        })
        .fold(f64::INFINITY, f64::min)
}

/// Times loading a font file and the first texts drawn with it. `now` returns milliseconds.
pub fn bench_font(data: &[u8], now: impl Fn() -> f64) -> String {
    let style = |family: String| TextStyle {
        font_family: vec![family],
        word_wrap: true,
        word_wrap_width: 300.0,
        break_words: true,
        ..TextStyle::default()
    };
    let descriptor = FontDescriptor {
        family: Some("Font".to_owned()),
        ..FontDescriptor::default()
    };
    let load = || {
        let mut fonts = FontLibrary::new();
        fonts.add(data.to_vec(), &descriptor).expect("font");
        fonts
    };
    let load_time = fastest(&now, 5, |_| {
        std::hint::black_box(load());
    });
    let cold = fastest(&now, 5, |_| {
        layout_text(&mut load(), PARAGRAPH, &style("Font".to_owned())).expect("layout");
    });
    let mut fonts = load();
    let style = style("Font".to_owned());
    let warm = fastest(&now, 20, |_| {
        layout_text(&mut fonts, PARAGRAPH, &style).expect("layout");
    });
    let layout = layout_text(&mut fonts, PARAGRAPH, &style).expect("layout");
    let keys: HashSet<_> = layout
        .glyphs
        .iter()
        .map(|glyph| glyph.raster(26.0, 1.0, None).0)
        .collect();
    let draw = fastest(&now, 5, |_| {
        for key in &keys {
            std::hint::black_box(rasterize(&mut fonts, key));
        }
    });
    format!(
        "{} byte font: load {load_time:.0} us, load and lay out a paragraph {cold:.0} us, lay it out \
         again {warm:.0} us, rasterize its {} glyph images at 26 px {draw:.0} us\n",
        data.len(),
        keys.len(),
    )
}

/// Times typical operations. `now` returns milliseconds.
pub fn bench(fonts: &mut FontLibrary, now: impl Fn() -> f64) -> String {
    let mut out = String::new();
    let mut time = |name: &str, rounds: u32, run: &mut dyn FnMut(u32)| {
        // The first run fills caches and is reported on its own.
        let start = now();
        run(0);
        let first = now() - start;
        let time = fastest(&now, rounds, |round| run(1 + round));
        writeln!(out, "{name}: {time:.1} us (first {:.1} us)", first * 1000.0).unwrap();
    };

    let style = default_style();
    time("layout, 13 character label that changes", 2000, &mut |i| {
        let text = format!("Score: {:06}", i % 1_000_000);
        layout_text(fonts, &text, &style).expect("layout");
    });
    for (name, line_break, break_words) in [
        ("PixiJS breaks", LineBreak::Pixi, true),
        ("Unicode breaks", LineBreak::Unicode, false),
    ] {
        let style = TextStyle {
            word_wrap: true,
            word_wrap_width: 300.0,
            line_break,
            break_words,
            ..default_style()
        };
        let characters = PARAGRAPH.chars().count();
        time(
            &format!("layout, {characters} character mixed paragraph, {name}"),
            100,
            &mut |_| {
                layout_text(fonts, PARAGRAPH, &style).expect("layout");
            },
        );
    }

    let stroke = StrokeStyle {
        width: 4.0,
        join: LineJoin::Round,
        ..StrokeStyle::default()
    };
    let latin = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let chinese = "玩家完成每日任務後即可獲得黃金寶箱一個限領三次活動期間登入再送若遇到問題請聯絡客服中心鑰匙龍";
    for (script, text) in [("Latin", latin), ("Chinese", chinese)] {
        let glyphs = layout_text(fonts, text, &style).expect("layout").glyphs;
        for (name, size, stroke) in [
            ("fill 26 px", 26.0, None),
            ("fill 100 px", 100.0, None),
            ("stroke 26 px", 26.0, Some(&stroke)),
        ] {
            time(
                &format!("rasterize, {} {script} glyphs, {name}", glyphs.len()),
                20,
                &mut |_| {
                    for glyph in &glyphs {
                        let key = glyph.raster(size, 1.0, stroke).0;
                        std::hint::black_box(rasterize(fonts, &key));
                    }
                },
            );
        }
    }
    out
}

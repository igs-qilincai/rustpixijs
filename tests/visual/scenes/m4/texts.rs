// Ported from PixiJS v8.24.0 tests/visual/scenes/{text,text-split,text-bitmap}/*.scene.ts (MIT, see
// THIRD_PARTY_NOTICES.md).
//! Scenes that upstream has for several kinds of text.

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{LineJoin, NodeKind, StrokeStyle};
use rpixi_text::style::{DropShadow, FontStyle, FontVariant, TextAlign, TextStyle, WhiteSpace};

use super::kinds::{Kind, Kinds, Piece, kinds, load_fonts, show_all};
use super::{
    LOADED, LOADED_SANS, SANS, VARIABLE, add_frame, add_view, bold, colored, filled, italic,
    load_sans, stroked, style, wrapped,
};
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

pub const ALIGNMENT: Kinds = kinds!("text-alignment", build alignment, Setup::sized(800, 128));

async fn alignment(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let style = colored(LOADED, 24.0, "black");
    let text = "Hello world test alignment test alignment";
    alignments(stage, kind, text, &style).await
}

/// A column between two lines for each alignment.
pub async fn alignments(
    stage: &mut RpixiStage,
    kind: Kind,
    text: &str,
    style: &TextStyle,
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let alignments = [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ];
    for (x, align) in [20.0, 220.0, 420.0, 620.0].into_iter().zip(alignments) {
        let lines = Graphics::new();
        for x in [x, x + 160.0] {
            lines.move_to(x, 0.0).line_to(x, 200.0);
        }
        lines.stroke(0xcccccc);
        stage.add(lines)?;
        let style = TextStyle {
            align,
            ..wrapped(160.0, false, style.clone())
        };
        kind.show(stage, text, style, [x, 10.0])?;
    }
    Ok(())
}

pub const BASIC: Kinds = kinds!("text-basic", build basic);

async fn basic(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let text = "I should be red & white and wrapping with shadow 🔥";
    becomes_narrow(stage, kind, text, |_| {}).await
}

/// A text that only gets its width and color when it was there already.
pub async fn becomes_narrow(
    stage: &mut RpixiStage,
    kind: Kind,
    text: &str,
    change: fn(&mut TextStyle),
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = TextStyle {
        stroke: stroked("white", 2.0),
        line_height: 15.0,
        letter_spacing: 6.0,
        align: TextAlign::Center,
        drop_shadow: Some(DropShadow {
            blur: 5.0,
            color: filled("blue").color,
            ..DropShadow::default()
        }),
        ..style(SANS, 18.0)
    };
    let mut text = kind.show(stage, text, style, [0.0; 2])?;
    stage.render()?;
    text.change_style(stage, |style| {
        style.word_wrap = true;
        style.fill = filled("red");
        style.word_wrap_width = 120.0;
        change(style);
    })
}

pub const BOUNDS: Kinds = kinds!("text-bounds", build bounds, Setup::sized(128, 64));

async fn bounds(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_sans(stage).await?;
    load_fonts(stage).await?;
    let text = "aff fi if fl";
    let style = TextStyle {
        letter_spacing: 2.0,
        ..colored(LOADED_SANS, 24.0, "red")
    };
    let first = kind.show_anchored(stage, text, style, [0.5; 2], [0.0; 2])?;
    let size = stage.scene().size(first.node())?;
    let position = [10.0 + size.x / 2.0, size.y / 2.0];
    stage.scene().set_position(first.node(), position)?;
    let [_, _, _, height] = add_frame(stage, first.node(), 0xfeeb77, 2.0)?;
    let style = TextStyle {
        font_style: FontStyle::Italic,
        ..colored(SANS, 24.0, "red")
    };
    let second = kind.show(stage, text, style, [10.0, height + 5.0])?;
    add_frame(stage, second.node(), 0xfeeb77, 2.0).map(drop)
}

pub const BREAK_ALL: Kinds = kinds!("text-break-all", list break_all);

fn break_all(kind: Kind) -> Vec<Piece> {
    let style = wrapped(80.0, true, kind.style(LOADED, 20.0));
    vec![
        ("Thiswillbreak", style.clone(), [0.0; 2]),
        ("Hello World Test", style, [0.0, 50.0]),
    ]
}

pub const BREAK_WORD_AT_START: Kinds =
    kinds!("text-break-word-at-start", list break_word_at_start, Setup::sized(250, 300));

fn break_word_at_start(kind: Kind) -> Vec<Piece> {
    let style = TextStyle {
        font_style: FontStyle::Italic,
        font_weight: 900,
        letter_spacing: 4.0,
        ..kind.style(VARIABLE, 20.0)
    };
    let text = "Pixi.js - The HTML5 Creation Engine. Create beautiful digital content with the \
                supercalifragilisticexpialidociously fastest, most flexible 2D WebGL renderer.";
    vec![(text, wrapped(200.0, true, style), [0.0; 2])]
}

/// Long words are broken as a last resort, and others after their hyphen.
pub const BREAK_WORD: Kinds = kinds!("text-break-word", list break_word);

fn break_word(kind: Kind) -> Vec<Piece> {
    let style = wrapped(70.0, false, kind.style(LOADED, 18.0));
    vec![
        ("Hello World", style.clone(), [0.0; 2]),
        ("Superlongword", style.clone(), [0.0, 45.0]),
        ("self-aware", style, [0.0, 90.0]),
    ]
}

pub const DROP_SHADOW_WORD_WRAP: Kinds = kinds!(
    "text-drop-shadow-word-wrap",
    list drop_shadow_word_wrap,
    Setup::sized(300, 400)
);

fn drop_shadow_word_wrap(_: Kind) -> Vec<Piece> {
    let shadowed = |font_size, width, color, [distance, blur, alpha]: [f32; 3]| TextStyle {
        drop_shadow: Some(DropShadow {
            color: filled(color).color,
            distance,
            blur,
            alpha,
            ..DropShadow::default()
        }),
        ..wrapped(width, false, style(LOADED, font_size))
    };
    vec![
        (
            "Hello world this is a test with wrapping",
            shadowed(28.0, 200.0, "red", [4.0, 0.0, 1.0]),
            [10.0, 10.0],
        ),
        (
            "Shadow text and plain text mixed",
            shadowed(24.0, 200.0, "purple", [5.0, 2.0, 0.8]),
            [10.0, 140.0],
        ),
        (
            "This entire sentence has a green glow shadow and wraps to multiple lines",
            shadowed(24.0, 250.0, "green", [3.0, 4.0, 1.0]),
            [10.0, 260.0],
        ),
    ]
}

/// The angle is 45 radians, as upstream.
pub fn far_shadow(alpha: f32) -> DropShadow {
    DropShadow {
        alpha,
        distance: 15.0,
        angle: 45.0,
        ..DropShadow::default()
    }
}

pub const DROP_SHADOW: Kinds = kinds!("text-drop-shadow", build drop_shadow);

async fn drop_shadow(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let style = TextStyle {
        drop_shadow: Some(far_shadow(0.5)),
        ..bold(36.0)
    };
    other_shadow(stage, kind, "PixiJS", style, "red").await
}

/// A text whose shadow gets another color when it was there already.
pub async fn other_shadow(
    stage: &mut RpixiStage,
    kind: Kind,
    text: &str,
    style: TextStyle,
    color: &str,
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let mut text = kind.show(stage, text, style, [0.0; 2])?;
    stage.render()?;
    text.change_style(stage, |style| {
        if let Some(shadow) = &mut style.drop_shadow {
            shadow.color = filled(color).color;
        }
    })
}

pub const DYNAMIC_DESTROY: Kinds = kinds!("text-dynamic-destroy", build dynamic_destroy);

async fn dynamic_destroy(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    for texts in [["Hello 1", "Hello 2"], ["World1", "World2"]] {
        let container = stage.add(NodeKind::Container)?;
        for ((text, color), y) in texts.into_iter().zip(["#FFC700", "green"]).zip([0.0, 40.0]) {
            let style = TextStyle {
                fill: filled(color),
                ..bold(32.0)
            };
            let text = kind.show(stage, text, style, [0.0, y])?;
            stage.scene().add_child(container, text.node())?;
        }
        if texts[0] == "Hello 1" {
            stage.render()?;
            stage.scene().destroy(container)?;
        }
    }
    Ok(())
}

pub const DYNAMIC_UPDATE: Kinds = kinds!("text-dynamic-update", build dynamic_update);

async fn dynamic_update(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = TextStyle {
        fill: filled("#FFC700"),
        ..bold(32.0)
    };
    kind.show(stage, "1", style.clone(), [0.0; 2])?;
    let mut second = kind.show(stage, "2", style, [0.0, 40.0])?;
    stage.render()?;
    second.set_text(stage, "1")
}

pub const FONT_STYLES: Kinds = kinds!("text-font-styles", list font_styles, Setup::sized(440, 200));

fn font_styles(_: Kind) -> Vec<Piece> {
    use FontStyle::{Italic, Normal, Oblique};
    let style = |font_style, font_variant| TextStyle {
        font_style,
        font_variant,
        ..colored(LOADED, 36.0, "black")
    };
    let (normal, small_caps) = (FontVariant::Normal, FontVariant::SmallCaps);
    vec![
        ("normal", style(Normal, normal), [10.0, 10.0]),
        ("italic", style(Italic, normal), [150.0, 10.0]),
        ("oblique", style(Oblique, normal), [280.0, 10.0]),
        ("Hello World", style(Normal, normal), [10.0, 70.0]),
        ("Hello World", style(Normal, small_caps), [230.0, 70.0]),
        ("Hello World", style(Italic, small_caps), [10.0, 130.0]),
    ]
}

pub const FONT_WEIGHTS: Kinds =
    kinds!("text-font-weights", build font_weights, Setup::sized(200, 256));

async fn font_weights(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    for step in 1..10_u16 {
        let style = TextStyle {
            font_weight: step * 100,
            ..style(VARIABLE, 28.0)
        };
        let text = format!("{} Weight", step * 100);
        let y = f32::from(step - 1) * 28.0;
        kind.show(stage, &text, style, [4.0, y])?;
    }
    Ok(())
}

pub const LETTER_SPACING: Kinds =
    kinds!("text-letter-spacing", list letter_spacing, Setup::sized(450, 50));

fn letter_spacing(_: Kind) -> Vec<Piece> {
    let spaced = |letter_spacing| TextStyle {
        letter_spacing,
        ..colored(LOADED, 24.0, "black")
    };
    vec![
        ("ls:0", spaced(0.0), [10.0, 10.0]),
        ("ls:5", spaced(5.0), [130.0, 10.0]),
        ("ls:10", spaced(10.0), [250.0, 10.0]),
        ("ls:-2", spaced(-2.0), [370.0, 10.0]),
    ]
}

pub const LINE_HEIGHT: Kinds = kinds!("text-line-height", list line_height, Setup::sized(350, 100));

fn line_height(_: Kind) -> Vec<Piece> {
    let spaced = |line_height| TextStyle {
        line_height,
        ..colored(LOADED, 24.0, "black")
    };
    vec![
        ("default\nLine2", spaced(0.0), [10.0, 10.0]),
        ("lh:20\nLine2", spaced(20.0), [140.0, 10.0]),
        ("lh:40\nLine2", spaced(40.0), [270.0, 10.0]),
    ]
}

pub const LOAD_TTF: Kinds = kinds!("text-load-ttf-font", build load_ttf);

async fn load_ttf(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_sans(stage).await?;
    for (font_weight, font_style, color, y) in [
        (900, FontStyle::Normal, "blue", 55.0),
        (100, FontStyle::Normal, "white", 20.0),
        (700, FontStyle::Italic, "white", 90.0),
    ] {
        let style = TextStyle {
            font_weight,
            font_style,
            ..colored(LOADED_SANS, 24.0, color)
        };
        kind.show(stage, "Herborn", style, [10.0, y])?;
    }
    Ok(())
}

pub const STROKE_LINE_JOIN: Kinds =
    kinds!("text-stroke-linejoin", list stroke_line_join, Setup::sized(200, 300));

fn stroke_line_join(_: Kind) -> Vec<Piece> {
    let joined = |join| TextStyle {
        stroke: Some(StrokeStyle {
            join,
            fill: filled("#333333"),
            width: 16.0,
            ..StrokeStyle::default()
        }),
        ..style(LOADED, 64.0)
    };
    vec![
        ("MWV", joined(LineJoin::Miter), [20.0, 20.0]),
        ("MWV", joined(LineJoin::Round), [20.0, 112.0]),
        ("MWV", joined(LineJoin::Bevel), [20.0, 204.0]),
    ]
}

/// Instead of U+2665, this has a heart that is in one of the fonts.
pub const LONG_TEXT: &str = " Should have\tspace\u{2003}at the\u{2000}beginning of the line.\n   And 3 more here. But after \
     that there should be no\u{3000}more ridiculous spaces at the beginning of lines. And none at the end. And \
     all this text is just to check the wrapping abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz. I \
     \u{2764} text. 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2     ";

pub const WHITE_SPACE: Kinds = kinds!("text-whitespace", build white_space, Setup::sized(700, 850));

async fn white_space(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let text = "Hello    World\n\nNew Line";
    let small = style(LOADED, 20.0);
    let small = match kind {
        Kind::Bitmap | Kind::Text => small,
        Kind::Split | Kind::SplitBitmap => heavy(small),
    };
    white_spaces(stage, kind, text, [&style(LOADED, 28.0), &small], 28.0).await
}

pub fn heavy(style: TextStyle) -> TextStyle {
    TextStyle {
        font_weight: 900,
        ..italic(style)
    }
}

/// A column for each way to treat white space. The second style is for a long text.
pub async fn white_spaces(
    stage: &mut RpixiStage,
    kind: Kind,
    text: &str,
    [text_style, small]: [&TextStyle; 2],
    label_size: f32,
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let modes = [WhiteSpace::Normal, WhiteSpace::Pre, WhiteSpace::PreLine];
    let column = 700.0 / 3.0;
    for (index, (white_space, name)) in modes
        .into_iter()
        .zip(["normal", "pre", "pre-line"])
        .enumerate()
    {
        let x = (index as f32 + 0.5) * column;
        let label = colored(LOADED, label_size, "black");
        kind.show_anchored(stage, name, label, [0.5, 0.0], [x, 10.0])?;
        let short = TextStyle {
            white_space,
            ..wrapped(column - 20.0, false, text_style.clone())
        };
        kind.show_anchored(stage, text, short, [0.5, 0.0], [x, 50.0])?;
        let small = TextStyle {
            white_space,
            letter_spacing: 4.0,
            ..wrapped(column - 20.0, true, small.clone())
        };
        kind.show_anchored(stage, LONG_TEXT, small, [0.5, 0.0], [x, 200.0])?;
    }
    Ok(())
}

pub const WORD_WRAP_LONG: Kinds =
    kinds!("text-word-wrap-long", build word_wrap_long, Setup::sized(200, 420));

async fn word_wrap_long(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    for (text, y) in [
        ("Long words are problematic.", 0.0),
        ("This has only short words.", 210.0),
    ] {
        let area = Graphics::new();
        area.rect(0.0, 0.0, 200.0, 200.0).fill(0x3366ff);
        add_view(stage, area, [0.0, y])?;
        let style = TextStyle {
            font_weight: 700,
            align: TextAlign::Center,
            ..wrapped(100.0, false, style(LOADED, 30.0))
        };
        kind.show_anchored(stage, text, style, [0.5; 2], [100.0, y + 100.0])?;
    }
    Ok(())
}

pub const WORD_WRAP: Kinds = kinds!("text-word-wrap", list word_wrap, Setup::sized(300, 350));

fn word_wrap(_: Kind) -> Vec<Piece> {
    let style = |break_words| wrapped(200.0, break_words, colored(LOADED, 28.0, "black"));
    let long = "Supercalifragilisticexpialidocious";
    vec![
        ("Hello world this is a test", style(false), [10.0, 10.0]),
        (long, style(false), [10.0, 110.0]),
        (long, style(true), [10.0, 200.0]),
    ]
}

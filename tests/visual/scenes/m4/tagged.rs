// Ported from PixiJS v8.24.0 tests/visual/scenes/{text/tagged,text-split}/*.scene.ts (MIT, see
// THIRD_PARTY_NOTICES.md).
//! Texts with tags, as a whole and as a node for each character.

use std::rc::Rc;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, StrokeStyle, TextureSpace};
use rpixi_text::style::{
    DropShadow, FontStyle, FontVariant, TagStyle, TextAlign, TextBaseline, TextStyle,
};

use super::kinds::{Kind, Kinds, Piece, kinds, load_fonts, show_all};
use super::painted::{PRIMARY, cool, framed, linear, neon, outline, radial, rainbow, warm, wide};
use super::texts::{alignments, becomes_narrow, far_shadow, heavy, other_shadow, white_spaces};
use super::{
    LOADED, SANS, VARIABLE_FILE, bold, colored, filled, load_font, stroked, style, tags, wrapped,
};
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

type Tags = Option<Rc<[(String, TagStyle)]>>;

fn tagged<const N: usize>(styles: [(&str, TagStyle); N]) -> Tags {
    let styles = styles.into_iter();
    Some(
        styles
            .map(|(name, style)| (name.to_owned(), style))
            .collect(),
    )
}

fn painted<const N: usize>(fills: [(&str, FillStyle); N]) -> Tags {
    tagged(fills.map(|(name, fill)| {
        let style = TagStyle {
            fill: Some(fill),
            ..TagStyle::default()
        };
        (name, style)
    }))
}

fn weight(font_weight: u16) -> TagStyle {
    TagStyle {
        font_weight: Some(font_weight),
        ..TagStyle::default()
    }
}

fn slant(font_style: FontStyle) -> TagStyle {
    TagStyle {
        font_style: Some(font_style),
        ..TagStyle::default()
    }
}

fn on(text_baseline: TextBaseline) -> TagStyle {
    TagStyle {
        text_baseline: Some(text_baseline),
        ..TagStyle::default()
    }
}

fn with_stroke(stroke: Option<StrokeStyle>, fill: Option<FillStyle>) -> TagStyle {
    TagStyle {
        stroke: Some(stroke),
        fill,
        ..TagStyle::default()
    }
}

fn red_and_blue() -> Tags {
    tags([("red", "red"), ("blue", "blue")])
}

pub const ALIGNMENT: Kinds =
    kinds!("text-alignment-tagged", build alignment, Setup::sized(800, 128));

async fn alignment(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let thin = TagStyle {
        font_weight: Some(100),
        ..slant(FontStyle::Italic)
    };
    let style = TextStyle {
        tag_styles: tagged([
            ("bold", weight(700)),
            ("normal", weight(400)),
            ("italic", thin),
        ]),
        ..colored(LOADED, 24.0, "black")
    };
    let text =
        "<bold>Hello</bold> <normal>world</normal> <italic>test</italic> alignment test alignment";
    load_font(stage, LOADED, VARIABLE_FILE, &["100", "normal", "bold"]).await?;
    alignments(stage, kind, text, &style).await
}

/// A line where the letters stand.
fn add_line(stage: &mut RpixiStage, color: u32) -> Result<(), SceneError> {
    let line = Graphics::new();
    line.move_to(0.0, 20.0).line_to(1100.0, 20.0);
    line.stroke(StrokeStyle {
        fill: filled(color),
        width: 2.0,
        ..StrokeStyle::default()
    });
    stage.add(line).map(drop)
}

pub const BASELINE: Kinds =
    kinds!("text-baseline-individual-tagged", build baseline, Setup::sized(400, 30));

async fn baseline(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let colored_tag = |color: &str, style: TagStyle| TagStyle {
        fill: Some(filled(color)),
        ..style
    };
    let small = TagStyle {
        font_size: Some(14.0),
        ..TagStyle::default()
    };
    for (text, text_baseline, tag, x) in [
        (
            "alpha<b>betic</b>",
            TextBaseline::Alphabetic,
            ("b", colored_tag("red", weight(700))),
            10.0,
        ),
        (
            "bot<i>tom</i>",
            TextBaseline::Bottom,
            ("i", colored_tag("blue", slant(FontStyle::Italic))),
            140.0,
        ),
        (
            "mid<s>dle</s>",
            TextBaseline::Middle,
            ("s", colored_tag("green", small)),
            250.0,
        ),
    ] {
        let style = TextStyle {
            text_baseline,
            tag_styles: tagged([tag]),
            ..colored(LOADED, 20.0, "black")
        };
        kind.show(stage, text, style, [x, 0.0])?;
    }
    add_line(stage, 0xfeeb77)
}

pub const BASELINES: Kinds =
    kinds!("text-baselines-full-tagged", build baselines, Setup::sized(500, 64));

async fn baselines(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    add_line(stage, 0xffff00)?;
    let style = TextStyle {
        padding: 100.0,
        tag_styles: tagged([
            ("top", on(TextBaseline::Top)),
            ("hang", on(TextBaseline::Hanging)),
            ("mid", on(TextBaseline::Middle)),
            ("alpha", on(TextBaseline::Alphabetic)),
            ("ideo", on(TextBaseline::Ideographic)),
            ("bot", on(TextBaseline::Bottom)),
        ]),
        ..style(LOADED, 20.0)
    };
    let text = "<top>top</top> <hang>hanging</hang> <mid>middle</mid> <alpha>alphabetic</alpha> \
                <ideo>ideographic</ideo> <bot>bottom</bot>";
    kind.show(stage, text, style, [10.0, 0.0]).map(drop)
}

pub const BREAK_ALL: Kinds = kinds!("text-break-all-tagged", list break_all);

fn break_all(kind: Kind) -> Vec<Piece> {
    let style = TextStyle {
        tag_styles: tags([("green", "green"), ("yellow", "yellow")]),
        ..wrapped(80.0, true, kind.style(LOADED, 20.0))
    };
    let second = "<yellow>Hello</yellow> <green>World</green> Test";
    vec![
        ("<green>Thiswillbreak</green>", style.clone(), [0.0; 2]),
        (second, style, [0.0, 50.0]),
    ]
}

/// A tag with a shadow has the default for everything that it does not say, as upstream.
fn shadow_color(color: &str) -> TagStyle {
    TagStyle {
        drop_shadow: Some(Some(DropShadow {
            color: filled(color).color,
            ..DropShadow::default()
        })),
        ..TagStyle::default()
    }
}

pub const DROP_SHADOW: Kinds = kinds!("text-drop-shadow-tagged", build drop_shadow);

async fn drop_shadow(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let style = TextStyle {
        align: TextAlign::Center,
        drop_shadow: Some(far_shadow(0.5)),
        tag_styles: tagged([("red", shadow_color("red")), ("blue", shadow_color("blue"))]),
        ..bold(36.0)
    };
    let text = "Hello\n<red>Pixi</red><blue>JS</blue>";
    other_shadow(stage, kind, text, style, "green").await
}

pub const DROP_SHADOW_WORD_WRAP: Kinds = kinds!(
    "text-drop-shadow-word-wrap-tagged",
    list drop_shadow_word_wrap,
    Setup::sized(300, 400)
);

fn drop_shadow_word_wrap(_: Kind) -> Vec<Piece> {
    let shadowed = |color: &str, [distance, blur, alpha]: [f32; 3]| TagStyle {
        fill: Some(filled("white")),
        drop_shadow: Some(Some(DropShadow {
            color: filled(color).color,
            distance,
            blur,
            alpha,
            ..DropShadow::default()
        })),
        ..TagStyle::default()
    };
    let style = |font_size, width, tag_styles| TextStyle {
        tag_styles,
        ..wrapped(width, false, colored(LOADED, font_size, "black"))
    };
    let first = tagged([
        ("red", shadowed("red", [4.0, 0.0, 1.0])),
        ("blue", shadowed("blue", [4.0, 0.0, 1.0])),
    ]);
    let plain = TagStyle {
        fill: Some(filled("orange")),
        ..TagStyle::default()
    };
    let second = tagged([
        ("shadow", shadowed("purple", [5.0, 2.0, 0.8])),
        ("plain", plain),
    ]);
    let third = tagged([("glow", shadowed("green", [3.0, 4.0, 1.0]))]);
    vec![
        (
            "Hello <red>world this is</red> a <blue>test with wrapping</blue>",
            style(28.0, 200.0, first),
            [10.0, 10.0],
        ),
        (
            "<shadow>Shadow text</shadow> and <plain>plain text</plain> mixed",
            style(24.0, 200.0, second),
            [10.0, 140.0],
        ),
        (
            "<glow>This entire sentence has a green glow shadow and wraps to multiple lines</glow>",
            style(24.0, 250.0, third),
            [10.0, 260.0],
        ),
    ]
}

pub const FONT_STYLES: Kinds =
    kinds!("text-font-styles-tagged", list font_styles, Setup::sized(440, 200));

fn font_styles(_: Kind) -> Vec<Piece> {
    let small = || TagStyle {
        font_variant: Some(FontVariant::SmallCaps),
        ..TagStyle::default()
    };
    let style = |tag_styles| TextStyle {
        tag_styles,
        ..colored(LOADED, 36.0, "black")
    };
    let slants = tagged([
        ("normal", slant(FontStyle::Normal)),
        ("italic", slant(FontStyle::Italic)),
        ("oblique", slant(FontStyle::Oblique)),
    ]);
    let variants = tagged([("normal", weight(400)), ("small", small())]);
    let both = TagStyle {
        font_weight: Some(700),
        ..slant(FontStyle::Italic)
    };
    let nested = tagged([
        ("small", small()),
        ("bold", weight(700)),
        ("italic", slant(FontStyle::Italic)),
        ("both", both),
    ]);
    vec![
        (
            "<normal>normal</normal> <italic>italic</italic> <oblique>oblique</oblique>",
            style(slants),
            [10.0, 10.0],
        ),
        (
            "<normal>Hello World</normal> <small>Hello World</small>",
            style(variants),
            [10.0, 70.0],
        ),
        (
            "<small><bold>Hello</bold> <italic>World</italic></small> <both>Bold+Italic</both>",
            style(nested),
            [10.0, 130.0],
        ),
    ]
}

pub const FONT_WEIGHTS: Kinds =
    kinds!("text-font-weights-tagged", list font_weights, Setup::sized(200, 256));

fn font_weights(_: Kind) -> Vec<Piece> {
    let names = ["w1", "w2", "w3", "w4", "w5", "w6", "w7", "w8", "w9"];
    let mut next = 0;
    let weights = names.map(|name| {
        next += 100;
        (name, weight(next))
    });
    let style = TextStyle {
        line_height: 28.0,
        tag_styles: tagged(weights),
        ..style(LOADED, 28.0)
    };
    let text = "<w1>100</w1> Weight\n<w2>200</w2> Weight\n<w3>300</w3> Weight\n<w4>400</w4> Weight\n\
                <w5>500</w5> Weight\n<w6>600</w6> Weight\n<w7>700</w7> Weight\n<w8>800</w8> Weight\n\
                <w9>900</w9> Weight";
    vec![(text, style, [4.0, 0.0])]
}

/// Two lines with different strokes and translucent fills.
pub const STROKE_ALPHA: Kinds = kinds!("text-stroke-alpha-tagged", list stroke_alpha);

fn stroke_alpha(_: Kind) -> Vec<Piece> {
    let translucent = filled("rgba(255, 0, 0, 0.25)");
    let red = with_stroke(stroked("black", 4.0), Some(translucent.clone()));
    let blue = with_stroke(
        outline(FillStyle::new("red", 0.5), 6.0),
        Some(filled("rgba(0, 0, 255, 0.5)")),
    );
    let style = TextStyle {
        fill: translucent,
        stroke: stroked("white", 4.0),
        tag_styles: tagged([("red", red), ("blue", blue)]),
        ..style(SANS, 64.0)
    };
    vec![("<red>Hi</red>\n<blue>Hi</blue>", style, [0.0; 2])]
}

pub const STROKE_ANCHOR: Kinds = kinds!("text-stroke-anchor-tagged", build stroke_anchor);

async fn stroke_anchor(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = TextStyle {
        align: TextAlign::Center,
        tag_styles: tagged([
            ("thick", with_stroke(stroked("black", 10.0), None)),
            ("thin", with_stroke(stroked("red", 5.0), None)),
        ]),
        ..wrapped(200.0, true, bold(36.0))
    };
    let text = "<thick>Pixi</thick><thin>JS</thin>";
    kind.show_anchored(stage, text, style, [0.5; 2], [64.0; 2])
        .map(drop)
}

pub const STROKE_FILLS: Kinds = kinds!("text-stroke-fills-tagged", list stroke_fills);

fn stroke_fills(_: Kind) -> Vec<Piece> {
    let gradient = linear([0.0; 2], [67.0, 0.0], TextureSpace::Global, &PRIMARY);
    let style = TextStyle {
        tag_styles: tagged([
            (
                "solid",
                with_stroke(stroked("red", 5.0), Some(filled("blue"))),
            ),
            (
                "colored",
                with_stroke(stroked("red", 5.0), Some(FillStyle::new("blue", 0.5))),
            ),
            (
                "gradient",
                with_stroke(outline(gradient, 5.0), Some(filled("blue"))),
            ),
        ]),
        ..style(SANS, 24.0)
    };
    let text = "<solid>Solid</solid>\n<colored>Colored</colored>\n<gradient>Gradient</gradient>";
    vec![(text, style, [0.0; 2])]
}

pub const STROKE_SHADOW: Kinds = kinds!("text-stroke-shadow-tagged", list stroke_shadow);

fn stroke_shadow(_: Kind) -> Vec<Piece> {
    let style = TextStyle {
        align: TextAlign::Center,
        drop_shadow: Some(far_shadow(1.0)),
        tag_styles: tagged([
            ("red", with_stroke(stroked("red", 10.0), None)),
            ("blue", with_stroke(stroked("blue", 8.0), None)),
        ]),
        ..bold(50.0)
    };
    vec![("<red>H</red><blue>i</blue>", style, [0.0; 2])]
}

/// White letters on white. Only the last word has a stroke.
pub const STROKE: Kinds = kinds!("text-stroke-tagged", build stroke);

async fn stroke(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let area = Graphics::new();
    area.rect(0.0, 0.0, 128.0, 128.0).fill("white");
    stage.add(area)?;
    let style = TextStyle {
        align: TextAlign::Center,
        tag_styles: tagged([
            ("stroked", with_stroke(stroked("black", 0.0), None)),
            ("plain", with_stroke(stroked("black", 4.0), None)),
        ]),
        ..wrapped(200.0, true, bold(36.0))
    };
    let text = "<stroked>PixiJS is very cool</stroked> <plain>indeed</plain>";
    kind.show(stage, text, style, [0.0; 2]).map(drop)
}

pub const MULTI_GRADIENT: Kinds =
    kinds!("text-multi-gradient-tagged", list multi_gradient, Setup::sized(300, 140));

fn multi_gradient(_: Kind) -> Vec<Piece> {
    let style = |tag_styles| TextStyle {
        tag_styles,
        ..colored(LOADED, 24.0, "black")
    };
    vec![
        (
            "<warm>Warm</warm> <cool>Cool</cool> <rainbow>Rainbow</rainbow>",
            style(painted([
                ("warm", warm()),
                ("cool", cool()),
                ("rainbow", rainbow()),
            ])),
            [5.0, 0.0],
        ),
        (
            "<linear>Linear</linear> vs <radial>Radial</radial>",
            style(painted([("linear", warm()), ("radial", radial())])),
            [5.0, 32.0],
        ),
        (
            "<g>One</g> <g>Two</g> <g>Three</g>",
            style(painted([("g", wide())])),
            [5.0, 64.0],
        ),
        (
            "<both>Both</both>",
            style(tagged([("both", with_stroke(neon(), Some(cool())))])),
            [5.0, 96.0],
        ),
    ]
}

pub const INHERITANCE: Kinds = kinds!(
    "text-style-inheritance-tagged",
    list inheritance,
    Setup::sized(400, 450)
);

fn inheritance(_: Kind) -> Vec<Piece> {
    let local = |end, stops: &[(f32, u32)]| linear([0.0; 2], end, TextureSpace::Local, stops);
    let base = |fill, tag_styles| TextStyle {
        fill,
        tag_styles,
        ..wrapped(350.0, false, style(LOADED, 28.0))
    };
    let tag_gradients = painted([
        (
            "grad1",
            local([1.0, 0.0], &[(0.0, 0xff00ff), (1.0, 0xffff00)]),
        ),
        (
            "grad2",
            local([0.0, 1.0], &[(0.0, 0x00ffff), (1.0, 0xff00ff)]),
        ),
    ]);
    let styles = tagged([
        (
            "bold",
            TagStyle {
                fill: Some(filled("cyan")),
                ..weight(700)
            },
        ),
        (
            "italic",
            TagStyle {
                fill: Some(filled("magenta")),
                ..slant(FontStyle::Italic)
            },
        ),
    ]);
    vec![
        (
            "Base gradient <red>solid red</red> <blue>solid blue</blue> back to gradient",
            base(local([1.0; 2], &PRIMARY), red_and_blue()),
            [10.0, 10.0],
        ),
        (
            "Solid white <grad1>gradient 1</grad1> <grad2>gradient 2</grad2> white again",
            base(filled("white"), tag_gradients),
            [10.0, 150.0],
        ),
        (
            "<outer>Outer yellow <inner>inner red</inner> outer yellow again</outer>",
            base(
                filled("white"),
                tags([("outer", "yellow"), ("inner", "red")]),
            ),
            [10.0, 290.0],
        ),
        (
            "Base <bold>bold <italic>bold+italic</italic> bold</bold> base",
            TextStyle {
                tag_styles: styles,
                ..style(LOADED, 28.0)
            },
            [10.0, 380.0],
        ),
    ]
}

pub const TAGGED: Kinds = kinds!("text-tagged", build changed_tags);

async fn changed_tags(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let text = "<green>I should</green> be red & white and wrapping with shadow 🔥";
    let change = |style: &mut TextStyle| style.tag_styles = tags([("green", "green")]);
    becomes_narrow(stage, kind, text, change).await
}

pub const TRIM_BOUNDS: Kinds = kinds!("text-trim-bounds-tagged", build trim_bounds);

async fn trim_bounds(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let style = TextStyle {
        tag_styles: tags([("red", "red"), ("blue", "blue"), ("green", "green")]),
        ..style(LOADED, 24.0)
    };
    let texts = ["<red>NO</red> <blue>TRIM</blue>", "<green>TRIM</green>"];
    framed(stage, kind, texts, &style).await
}

pub const WHITE_SPACE: Kinds =
    kinds!("text-whitespace-tagged", build white_space, Setup::sized(800, 950));

async fn white_space(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let base = TextStyle {
        tag_styles: red_and_blue(),
        ..style(LOADED, 28.0)
    };
    let text = "Hello    <red>World</red>\n\n<blue>New Line</blue>";
    let small = heavy(style(LOADED, 20.0));
    white_spaces(stage, kind, text, [&base, &small], 24.0).await?;
    let style = TextStyle {
        tag_styles: tags([("green", "green"), ("yellow", "yellow")]),
        ..style(LOADED, 28.0)
    };
    let text = "<green>Multiple    spaces</green>\tand\t<yellow>tabs</yellow>";
    kind.show(stage, text, style, [10.0, 880.0]).map(drop)
}

pub const WORD_WRAP: Kinds =
    kinds!("text-word-wrap-tagged", list word_wrap, Setup::sized(300, 400));

fn word_wrap(_: Kind) -> Vec<Piece> {
    let style = |break_words, tag_styles| TextStyle {
        tag_styles,
        ..wrapped(200.0, break_words, colored(LOADED, 28.0, "black"))
    };
    vec![
        (
            "Hello <red>world this is</red> a <blue>test with wrapping</blue>",
            style(false, red_and_blue()),
            [10.0, 10.0],
        ),
        (
            "<green>Supercalifragilistic</green>expialidocious",
            style(false, tags([("green", "green")])),
            [10.0, 120.0],
        ),
        (
            "<yellow>Super<orange>califragilistic</orange>expialidocious</yellow>",
            style(true, tags([("yellow", "yellow"), ("orange", "orange")])),
            [10.0, 240.0],
        ),
    ]
}

/// The whole text, and next to it the same in characters.
pub const LINE_HEIGHT: Scene = Scene::new("m4-text-tagged-line-height-split", |cx| {
    Box::pin(line_height(&mut cx.stage))
})
.setup(Setup::sized(400, 128));

async fn line_height(stage: &mut RpixiStage) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = TextStyle {
        line_height: 60.0,
        tag_styles: tags([("tag1", "red"), ("tag2", "blue")]),
        ..colored(LOADED, 36.0, "black")
    };
    let text = "<tag1>Hello,</tag1><tag2> world!</tag2>";
    let whole = Kind::Text.show(stage, text, style.clone(), [0.0; 2])?;
    let width = stage.scene().size(whole.node())?.x;
    Kind::Split.show(stage, text, style, [width + 10.0, 0.0])?;
    Ok(())
}

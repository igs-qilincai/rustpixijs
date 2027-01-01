//! Chinese texts. Upstream has no scene with any.

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{StrokeStyle, TextureSpace};
use rpixi_text::style::{DropShadow, LineBreak, TagStyle, TextAlign, TextStyle};

use super::kinds::{Kind, load_fonts};
use super::painted::linear;
use super::{SANS, TC, filled, italic, stroked, style, tags, wrapped};
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

/// Latin letters and digits come from the first font, everything else from the one with Chinese.
fn mixed(font_size: f32) -> TextStyle {
    TextStyle {
        font_family: vec![SANS.to_owned(), TC.to_owned()],
        ..style(SANS, font_size)
    }
}

const NOTICE: &str =
    "玩家完成每日任務後，即可獲得「黃金寶箱」一個（每日限領三次）；活動期間登入再送100枚金幣！";

fn add_column(
    stage: &mut RpixiStage,
    [x, y]: [f32; 2],
    width: f32,
    height: f32,
) -> Result<(), SceneError> {
    let column = Graphics::new();
    column.rect(x, y, width, height).stroke(StrokeStyle {
        fill: filled("#cccccc"),
        ..StrokeStyle::default()
    });
    stage.add(column).map(drop)
}

/// The rules of PixiJS only break a Chinese sentence if words may be broken, and then anywhere. Those of Unicode keep
/// punctuation marks with their neighbors. The last line is the first kind without broken words.
pub const WRAPPING: Scene =
    Scene::new("m4-chinese-wrapping", |cx| Box::pin(wrapping(cx))).setup(Setup::sized(590, 190));

async fn wrapping(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    load_fonts(stage).await?;
    for (x, align, break_words, line_break) in [
        (10.0, TextAlign::Left, true, LineBreak::Pixi),
        (204.0, TextAlign::Left, false, LineBreak::Unicode),
        (398.0, TextAlign::Right, false, LineBreak::Unicode),
    ] {
        add_column(stage, [x, 10.0], 182.0, 135.0)?;
        let style = TextStyle {
            align,
            line_break,
            ..wrapped(182.0, break_words, mixed(18.0))
        };
        Kind::Text.show(stage, NOTICE, style, [x, 10.0])?;
    }
    let style = wrapped(182.0, false, mixed(14.0));
    Kind::Text
        .show(stage, NOTICE, style, [10.0, 155.0])
        .map(drop)
}

/// Columns whose width changes by half a character, so that other marks would come to the edges.
pub const PUNCTUATION: Scene = Scene::new("m4-chinese-punctuation", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let text = "他說：「好！」（真的嗎？）我們走吧……等等，還有《山海經》、《史記》；都帶上。";
        let mut x = 10.0;
        for width in [80.0, 88.0, 96.0, 104.0, 112.0] {
            add_column(stage, [x, 10.0], width, 200.0)?;
            let style = TextStyle {
                line_break: LineBreak::Unicode,
                ..wrapped(width, false, mixed(16.0))
            };
            Kind::Text.show(stage, text, style, [x, 10.0])?;
            x += width + 12.0;
        }
        Ok(())
    })
})
.setup(Setup::sized(560, 220));

/// Chinese, Latin and digits in one line, in different sizes, and with the fonts in another order.
pub const MIXED: Scene = Scene::new("m4-chinese-mixed", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let text = "第3關 Boss HP 12,500/99% 攻擊力+15";
        Kind::Text.show(stage, text, mixed(20.0), [10.0, 5.0])?;
        let chinese_first = TextStyle {
            font_family: vec![TC.to_owned(), SANS.to_owned()],
            ..mixed(20.0)
        };
        Kind::Text.show(stage, text, chinese_first, [10.0, 35.0])?;
        let tag = |color, font_size| TagStyle {
            fill: Some(filled(color)),
            font_size: Some(font_size),
            ..TagStyle::default()
        };
        let sizes = [
            ("big".to_owned(), tag("yellow", 36.0)),
            ("small".to_owned(), tag("#ffcccc", 12.0)),
        ];
        let style = TextStyle {
            tag_styles: Some(sizes.into()),
            ..mixed(20.0)
        };
        let text = "獲得<big>100</big>枚金幣<small>（每日限領3次）</small>，等級Lv.<big>7</big>";
        Kind::Text.show(stage, text, style, [10.0, 60.0])?;
        let style = TextStyle {
            letter_spacing: 3.0,
            tag_styles: tags([("red", "red")]),
            ..mixed(20.0)
        };
        let text = "字距<red>3px</red>的Text，共12字";
        Kind::Text.show(stage, text, style, [10.0, 115.0]).map(drop)
    })
})
.setup(Setup::sized(440, 150));

pub const SIZES: Scene = Scene::new("m4-chinese-sizes", |cx| {
    Box::pin(async {
        load_fonts(&mut cx.stage).await?;
        let mut y = 5.0;
        for size in [10.0, 12.0, 14.0, 16.0, 20.0, 28.0, 40.0] {
            let text = "攻擊力提升，歡迎回來";
            Kind::Text.show(&mut cx.stage, text, mixed(size), [10.0, y])?;
            y += size * 1.5;
        }
        Ok(())
    })
})
.setup(Setup::sized(440, 230));

pub const STYLES: Scene =
    Scene::new("m4-chinese-styles", |cx| Box::pin(styles(cx))).setup(Setup::sized(360, 220));

async fn styles(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    load_fonts(stage).await?;
    let base = || mixed(30.0);
    let shadow = |blur, distance| {
        Some(DropShadow {
            blur,
            distance,
            ..DropShadow::default()
        })
    };
    let gradient = linear(
        [0.0; 2],
        [0.0, 1.0],
        TextureSpace::Local,
        &[(0.0, 0xffff00), (1.0, 0xff0000)],
    );
    for (text, style, position) in [
        (
            "描邊文字",
            TextStyle {
                stroke: stroked("black", 5.0),
                ..base()
            },
            [10.0, 5.0],
        ),
        (
            "陰影文字",
            TextStyle {
                drop_shadow: shadow(0.0, 4.0),
                ..base()
            },
            [190.0, 5.0],
        ),
        (
            "模糊陰影",
            TextStyle {
                drop_shadow: shadow(6.0, 4.0),
                stroke: stroked("blue", 3.0),
                ..base()
            },
            [10.0, 60.0],
        ),
        (
            "漸層文字",
            TextStyle {
                fill: gradient,
                ..base()
            },
            [190.0, 60.0],
        ),
        (
            "粗體文字",
            TextStyle {
                font_weight: 700,
                ..base()
            },
            [10.0, 115.0],
        ),
        ("Italic文字", italic(base()), [190.0, 115.0]),
    ] {
        kind_text(stage, text, style, position)?;
    }
    // Strokes that cover their neighbors, in a transparent text.
    let style = TextStyle {
        stroke: stroked("black", 8.0),
        letter_spacing: -4.0,
        ..base()
    };
    let text = Kind::Text.show(stage, "半透明的重疊描邊", style, [10.0, 165.0])?;
    Ok(stage.scene().set_alpha(text.node(), 0.5)?)
}

fn kind_text(
    stage: &mut RpixiStage,
    text: &str,
    style: TextStyle,
    position: [f32; 2],
) -> Result<(), SceneError> {
    Kind::Text.show(stage, text, style, position).map(drop)
}

/// Every other character of a text in characters is turned, and they get smaller.
pub const SPLIT: Scene = Scene::new("m4-chinese-split", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        for (kind, y) in [(Kind::Split, 10.0), (Kind::SplitBitmap, 70.0)] {
            let text = kind.show(stage, "恭喜獲得MVP！", mixed(32.0), [15.0, y])?;
            for (index, char) in text.chars().iter().enumerate() {
                let scene = stage.scene();
                let size = scene.size(*char)?;
                scene.set_origin(*char, [size.x / 2.0, size.y / 2.0])?;
                let angle = if index % 2 == 0 { 0.2 } else { -0.2 };
                scene.set_rotation(*char, angle)?;
                let scale = 1.0 - index as f32 * 0.05;
                scene.set_scale(*char, [scale; 2])?;
            }
        }
        Ok(())
    })
})
.setup(Setup::sized(280, 130));

/// Bitmap texts know no other rules for breaking lines than those of PixiJS.
pub const BITMAP: Scene = Scene::new("m4-bitmap-chinese", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        add_column(stage, [10.0, 10.0], 200.0, 130.0)?;
        let style = wrapped(200.0, true, mixed(18.0));
        Kind::Bitmap.show(stage, NOTICE, style, [10.0, 10.0])?;
        let style = TextStyle {
            stroke: stroked("black", 4.0),
            ..mixed(28.0)
        };
        Kind::Bitmap
            .show(stage, "分數：12345", style, [10.0, 150.0])
            .map(drop)
    })
})
.setup(Setup::sized(220, 200));

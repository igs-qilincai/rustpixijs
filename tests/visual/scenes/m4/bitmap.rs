// Ported from PixiJS v8.24.0 tests/visual/scenes/text-bitmap/*.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).
//! Bitmap fonts made from vector fonts.

use std::rc::Rc;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, LineJoin, NodeKind, Paint,
    SamplerStyle, ScaleMode, StrokeStyle, TextureSpace,
};
use rpixi_core::math::Point;
use rpixi_text::bitmap_library::BitmapFontInstallOptions;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::dynamic_font::CharacterSet;
use rpixi_text::style::{DropShadow, FontStyle, FontVariant, TextAlign, TextStyle, WhiteSpace};

use super::{
    OUTFIT, SANS, VARIABLE, add_anchored, add_bitmap, add_frame, add_test_fonts, add_view, failed,
    filled, load_font, load_outfit, stroked, style,
};
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

/// A scene of bitmap texts in Outfit, each with its text, style and position.
macro_rules! outfit {
    ($id:literal, [$(($text:expr, $style:expr, $position:expr)),* $(,)?]) => {
        Scene::new($id, |cx| {
            Box::pin(async {
                load_outfit(&mut cx.stage).await?;
                $(add_bitmap(&mut cx.stage, $text, $style, $position)?;)*
                Ok(())
            })
        })
    };
}

/// The same in the fonts of the tests.
macro_rules! test_fonts {
    ($id:literal, [$(($text:expr, $style:expr, $position:expr)),* $(,)?]) => {
        Scene::new($id, |cx| {
            Box::pin(async {
                add_test_fonts(&mut cx.stage)?;
                $(add_bitmap(&mut cx.stage, $text, $style, $position)?;)*
                Ok(())
            })
        })
    };
}

fn install(stage: &mut RpixiStage, name: &str, style: TextStyle) -> Result<(), SceneError> {
    let options = BitmapFontInstallOptions::new(name, style);
    let installed = stage.app.context().install_bitmap_font(&options);
    installed.map(drop).map_err(failed)
}

fn colored(family: &str, font_size: f32, color: &str) -> TextStyle {
    TextStyle {
        fill: filled(color),
        ..style(family, font_size)
    }
}

fn wrapped(width: f32, break_words: bool, style: TextStyle) -> TextStyle {
    TextStyle {
        word_wrap: true,
        word_wrap_width: width,
        break_words,
        ..style
    }
}

pub const INSTALL_FILL: Scene = Scene::new("bitmap-install-fill", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_outfit(stage).await?;
        let stops = [
            (0.0, "#EE7536"),
            (0.2, "#EEA043"),
            (0.7, "#DD552A"),
            (1.0, "#EE7535"),
        ];
        let stops = stops.map(|(offset, color)| {
            let [red, green, blue] = filled(color).color;
            ColorStop {
                offset,
                color: [red, green, blue, 1.0],
            }
        });
        let gradient = Gradient::new(
            GradientKind::Linear {
                start: Point::new(0.0, 0.0),
                end: Point::new(0.0, 1.0),
            },
            stops.to_vec(),
            GradientOptions {
                space: TextureSpace::Local,
                ..GradientOptions::default()
            },
        );
        let fill = FillStyle {
            paint: Paint::Gradient(Rc::new(gradient)),
            ..FillStyle::default()
        };
        let with_gradient = TextStyle {
            fill,
            stroke: stroked("white", 4.0),
            ..style(OUTFIT, 36.0)
        };
        install(stage, "nonTint", with_gradient)?;
        install(stage, "tint", style(OUTFIT, 36.0))?;
        // The color should be ignored here, because the font has its own.
        let text_style = colored("nonTint", 35.0, "green");
        let text = add_anchored(stage, "BitText", text_style, [0.5, 0.0], [64.0, 0.0])?;
        let height = stage.scene().local_bounds(text)?.bottom();
        let text_style = colored("tint", 35.0, "blue");
        add_anchored(
            stage,
            "BitText",
            text_style,
            [0.5, 0.0],
            [64.0, height + 10.0],
        )?;
        Ok(())
    })
});

pub const INSTALL_LAYOUT: Scene = Scene::new("bitmap-install-layout-text", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_outfit(stage).await?;
        let font = TextStyle {
            letter_spacing: 5.0,
            stroke: stroked("white", 4.0),
            ..colored(OUTFIT, 36.0, "blue")
        };
        install(stage, "normal-stroke-font", font)?;
        let text = "Bitmap\nText,\n so cool!";
        let style = style("normal-stroke-font", 35.0);
        add_anchored(stage, text, style, [0.5; 2], [64.0; 2]).map(drop)
    })
});

pub const INSTALL_SIZES: Scene = Scene::new("bitmap-install-text", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_outfit(stage).await?;
        for (name, factor, y) in [
            ("normal", 1.0, 0.0),
            ("small", 0.5, 30.0),
            ("large", 2.0, 60.0),
        ] {
            let font = TextStyle {
                letter_spacing: 5.0,
                line_height: 20.0,
                stroke: stroked("yellow", 4.0 * factor),
                ..colored(OUTFIT, 35.0 * factor, "green")
            };
            install(stage, name, font)?;
            add_bitmap(stage, "Canvas", style(name, 35.0), [0.0, y])?;
        }
        Ok(())
    })
});

pub const ALIGNMENT: Scene =
    Scene::new("bitmap-text-alignment", |cx| Box::pin(alignment(cx))).setup(Setup::sized(800, 128));

async fn alignment(cx: &mut SceneContext) -> Result<(), SceneError> {
    load_outfit(&mut cx.stage).await?;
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
        cx.stage.add(lines)?;
        let style = TextStyle {
            align,
            ..wrapped(160.0, false, colored(OUTFIT, 24.0, "black"))
        };
        let text = "Hello world test alignment test alignment";
        add_bitmap(&mut cx.stage, text, style, [x, 10.0])?;
    }
    Ok(())
}

pub const BASIC: Scene = Scene::new("bitmap-text-basic", |cx| {
    Box::pin(async {
        add_test_fonts(&mut cx.stage)?;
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
        let text = "I should be red & white and wrapping with shadow 🔥";
        let node = add_bitmap(&mut cx.stage, text, style, [0.0; 2])?;
        cx.stage.render()?;
        let text = cx.stage.scene().view_mut::<BitmapText>(node);
        if let Some(text) = text {
            let style = text.style_mut();
            style.word_wrap = true;
            style.fill = filled("red");
            style.word_wrap_width = 120.0;
        }
        Ok(())
    })
});

pub const BOUNDS: Scene = Scene::new("bitmap-text-bounds", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_font(stage, "fonts/msdf/pinyon/PinyonScript-Regular.ttf").await?;
        add_test_fonts(stage)?;
        let text = "aff fi if fl";
        let style = TextStyle {
            letter_spacing: 2.0,
            ..colored("PinyonScript Regular", 24.0, "red")
        };
        let first = add_anchored(stage, text, style, [0.5; 2], [0.0; 2])?;
        let bounds = stage.scene().local_bounds(first)?;
        let half = |from: f32, to: f32| (to - from) / 2.0;
        let position = [
            10.0 + half(bounds.left(), bounds.right()),
            half(bounds.top(), bounds.bottom()),
        ];
        stage.scene().set_position(first, position)?;
        let [_, _, _, height] = add_frame(stage, first, 0xfeeb77, 2.0)?;
        let style = TextStyle {
            font_style: FontStyle::Italic,
            ..colored(SANS, 24.0, "red")
        };
        let second = add_bitmap(stage, text, style, [10.0, height + 5.0])?;
        add_frame(stage, second, 0xfeeb77, 2.0).map(drop)
    })
})
.setup(Setup::sized(128, 64));

pub const BREAK_ALL: Scene = outfit!(
    "bitmap-text-break-all",
    [
        (
            "Thiswillbreak",
            wrapped(80.0, true, style(OUTFIT, 20.0)),
            [0.0; 2]
        ),
        (
            "Hello World Test",
            wrapped(80.0, true, style(OUTFIT, 20.0)),
            [0.0, 50.0]
        ),
    ]
);

pub const BREAK_WORD_AT_START: Scene = test_fonts!(
    "bitmap-text-break-word-at-start",
    [(
        "Pixi.js - The HTML5 Creation Engine. Create beautiful digital content with the \
     supercalifragilisticexpialidociously fastest, most flexible 2D WebGL renderer.",
        wrapped(
            200.0,
            true,
            TextStyle {
                font_style: FontStyle::Italic,
                font_weight: 900,
                letter_spacing: 4.0,
                ..style(VARIABLE, 20.0)
            }
        ),
        [0.0; 2]
    )]
)
.setup(Setup::sized(250, 300));

/// Long words are broken as a last resort, and others after their hyphen.
pub const BREAK_WORD: Scene = outfit!(
    "bitmap-text-break-word",
    [
        (
            "Hello World",
            wrapped(70.0, false, style(OUTFIT, 18.0)),
            [0.0; 2]
        ),
        (
            "Superlongword",
            wrapped(70.0, false, style(OUTFIT, 18.0)),
            [0.0, 45.0]
        ),
        (
            "self-aware",
            wrapped(70.0, false, style(OUTFIT, 18.0)),
            [0.0, 90.0]
        ),
    ]
);

fn shadowed(
    font_size: f32,
    width: f32,
    color: &str,
    [distance, blur, alpha]: [f32; 3],
) -> TextStyle {
    TextStyle {
        drop_shadow: Some(DropShadow {
            color: filled(color).color,
            distance,
            blur,
            alpha,
            ..DropShadow::default()
        }),
        ..wrapped(width, false, style(OUTFIT, font_size))
    }
}

pub const DROP_SHADOW_WORD_WRAP: Scene = outfit!(
    "bitmap-text-drop-shadow-word-wrap",
    [
        (
            "Hello world this is a test with wrapping",
            shadowed(28.0, 200.0, "red", [4.0, 0.0, 1.0]),
            [10.0, 10.0]
        ),
        (
            "Shadow text and plain text mixed",
            shadowed(24.0, 200.0, "purple", [5.0, 2.0, 0.8]),
            [10.0, 140.0]
        ),
        (
            "This entire sentence has a green glow shadow and wraps to multiple lines",
            shadowed(24.0, 250.0, "green", [3.0, 4.0, 1.0]),
            [10.0, 260.0]
        ),
    ]
)
.setup(Setup::sized(300, 400));

fn bold(font_size: f32) -> TextStyle {
    TextStyle {
        font_weight: 700,
        ..style(SANS, font_size)
    }
}

/// The angle is 45 radians, as upstream.
fn far_shadow(alpha: f32) -> DropShadow {
    DropShadow {
        alpha,
        distance: 15.0,
        angle: 45.0,
        ..DropShadow::default()
    }
}

pub const DROP_SHADOW: Scene = Scene::new("bitmap-text-drop-shadow", |cx| {
    Box::pin(async {
        add_test_fonts(&mut cx.stage)?;
        let style = TextStyle {
            drop_shadow: Some(far_shadow(0.5)),
            ..bold(36.0)
        };
        let node = add_bitmap(&mut cx.stage, "PixiJS", style, [0.0; 2])?;
        cx.stage.render()?;
        let text = cx.stage.scene().view_mut::<BitmapText>(node);
        if let Some(shadow) = text.and_then(|text| text.style_mut().drop_shadow.as_mut()) {
            shadow.color = filled("red").color;
        }
        Ok(())
    })
});

pub const DYNAMIC_DESTROY: Scene = Scene::new("bitmap-text-dynamic-destroy", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        for texts in [["Hello 1", "Hello 2"], ["World1", "World2"]] {
            let container = stage.add(NodeKind::Container)?;
            for ((text, color), y) in texts.into_iter().zip(["#FFC700", "green"]).zip([0.0, 40.0]) {
                let style = TextStyle {
                    fill: filled(color),
                    ..bold(32.0)
                };
                let text = add_bitmap(stage, text, style, [0.0, y])?;
                stage.scene().add_child(container, text)?;
            }
            if texts[0] == "Hello 1" {
                stage.render()?;
                stage.scene().destroy(container)?;
            }
        }
        Ok(())
    })
});

pub const DYNAMIC_UPDATE: Scene = Scene::new("bitmap-text-dynamic-update", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        let style = TextStyle {
            fill: filled("#FFC700"),
            ..bold(32.0)
        };
        add_bitmap(stage, "1", style.clone(), [0.0; 2])?;
        let second = add_bitmap(stage, "2", style, [0.0, 40.0])?;
        stage.render()?;
        if let Some(text) = stage.scene().view_mut::<BitmapText>(second) {
            text.set_text(1);
        }
        Ok(())
    })
});

/// The second text begins with a space.
pub const DYNAMIC: Scene = test_fonts!(
    "bitmap-text-dynamic",
    [
        ("abcdefgh", style(SANS, 30.0), [0.0; 2]),
        (" ijk", style(SANS, 30.0), [0.0, 40.0]),
    ]
);

/// Of the emoji of upstream, the font for tests has the fire and the flag. Instead of the others, it has a family and a
/// thumb with the color of skin.
pub const EMOJI: Scene = Scene::new("bitmap-text-emoji", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_outfit(stage).await?;
        add_test_fonts(stage)?;
        install(stage, "outfit-emoji", style(OUTFIT, 50.0))?;
        let text = "🔥👍\u{1F3FD}\n👨\u{200D}👩\u{200D}👧🇹🇼";
        add_bitmap(stage, text, style("outfit-emoji", 50.0), [0.0; 2]).map(drop)
    })
});

/// Upstream sets one fill to null, which cannot be expressed here. It means white, like no fill at all.
pub const FILL: Scene = Scene::new("bitmap-text-fill", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_outfit(stage).await?;
        add_test_fonts(stage)?;
        for (text, style, y) in [
            ("Im fill 0x0", colored(OUTFIT, 26.0, "black"), 0.0),
            ("Im fill null", style(SANS, 26.0), 30.0),
            ("Im fill undefined", style(OUTFIT, 26.0), 60.0),
            ("Im fill red", colored(OUTFIT, 26.0, "red"), 90.0),
        ] {
            add_bitmap(stage, text, style, [0.0, y])?;
        }
        Ok(())
    })
});

fn slanted(font_style: FontStyle, font_variant: FontVariant) -> TextStyle {
    TextStyle {
        font_style,
        font_variant,
        ..colored(OUTFIT, 36.0, "black")
    }
}

pub const FONT_STYLES: Scene = outfit!(
    "bitmap-text-font-styles",
    [
        (
            "normal",
            slanted(FontStyle::Normal, FontVariant::Normal),
            [10.0, 10.0]
        ),
        (
            "italic",
            slanted(FontStyle::Italic, FontVariant::Normal),
            [150.0, 10.0]
        ),
        (
            "oblique",
            slanted(FontStyle::Oblique, FontVariant::Normal),
            [280.0, 10.0]
        ),
        (
            "Hello World",
            slanted(FontStyle::Normal, FontVariant::Normal),
            [10.0, 70.0]
        ),
        (
            "Hello World",
            slanted(FontStyle::Normal, FontVariant::SmallCaps),
            [230.0, 70.0]
        ),
        (
            "Hello World",
            slanted(FontStyle::Italic, FontVariant::SmallCaps),
            [10.0, 130.0]
        ),
    ]
)
.setup(Setup::sized(440, 200));

pub const FONT_WEIGHTS: Scene = Scene::new("bitmap-text-font-weights", |cx| {
    Box::pin(async {
        add_test_fonts(&mut cx.stage)?;
        for step in 1..10_u16 {
            let style = TextStyle {
                font_weight: step * 100,
                ..style(VARIABLE, 28.0)
            };
            let text = format!("{} Weight", step * 100);
            let y = f32::from(step - 1) * 28.0;
            add_bitmap(&mut cx.stage, &text, style, [4.0, y])?;
        }
        Ok(())
    })
})
.setup(Setup::sized(200, 256));

/// A large font that is drawn with a tenth of its size, enlarged eight times and not filtered.
pub const INSTALL_NUMERIC: Scene = Scene::new("bitmap-text-install", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        let font = TextStyle {
            stroke: Some(StrokeStyle {
                width: 18.0,
                join: LineJoin::Round,
                ..StrokeStyle::default()
            }),
            ..colored(SANS, 200.0, "black")
        };
        let options = BitmapFontInstallOptions {
            chars: &[CharacterSet::Range('0', '9')],
            texture_style: SamplerStyle {
                mag_filter: ScaleMode::Nearest,
                min_filter: ScaleMode::Nearest,
                mipmap_filter: ScaleMode::Nearest,
                ..SamplerStyle::default()
            },
            ..BitmapFontInstallOptions::new("big-outfit", font)
        };
        let installed = stage.app.context().install_bitmap_font(&options);
        installed.map_err(failed)?;
        let text = add_anchored(
            stage,
            "1234",
            style("big-outfit", 20.0),
            [0.5; 2],
            [64.0; 2],
        )?;
        Ok(stage.scene().set_scale(text, [8.0; 2])?)
    })
});

fn italic(style: TextStyle) -> TextStyle {
    TextStyle {
        font_style: FontStyle::Italic,
        ..style
    }
}

pub const ITALICS_LARGE: Scene = test_fonts!(
    "bitmap-text-italics-large",
    [("WORLD", italic(bold(64.0)), [0.0; 2]),]
)
.setup(Setup::sized(256, 128));

pub const ITALICS: Scene = test_fonts!(
    "bitmap-text-italics",
    [("Italic", italic(style(SANS, 32.0)), [0.0; 2]),]
);

pub const LETTER_SPACING: Scene = Scene::new("bitmap-text-letter-spacing", |cx| {
    Box::pin(async {
        load_outfit(&mut cx.stage).await?;
        for (letter_spacing, x) in [(0.0, 10.0), (5.0, 130.0), (10.0, 250.0), (-2.0, 370.0)] {
            let style = TextStyle {
                letter_spacing,
                ..colored(OUTFIT, 24.0, "black")
            };
            add_bitmap(
                &mut cx.stage,
                &format!("ls:{letter_spacing}"),
                style,
                [x, 10.0],
            )?;
        }
        Ok(())
    })
})
.setup(Setup::sized(450, 50));

fn spaced(line_height: f32) -> TextStyle {
    TextStyle {
        line_height,
        ..colored(OUTFIT, 24.0, "black")
    }
}

pub const LINE_HEIGHT: Scene = outfit!(
    "bitmap-text-line-height",
    [
        ("default\nLine2", spaced(0.0), [10.0, 10.0]),
        ("lh:20\nLine2", spaced(20.0), [140.0, 10.0]),
        ("lh:40\nLine2", spaced(40.0), [270.0, 10.0]),
    ]
)
.setup(Setup::sized(350, 100));

pub const LOAD_TTF: Scene = Scene::new("bitmap-text-load-ttf-font", |cx| {
    Box::pin(async {
        load_font(&mut cx.stage, "fonts/Herborn.ttf").await?;
        for (font_weight, font_style, color, y) in [
            (900, FontStyle::Normal, "blue", 55.0),
            (100, FontStyle::Normal, "white", 20.0),
            (700, FontStyle::Italic, "white", 90.0),
        ] {
            let style = TextStyle {
                font_weight,
                font_style,
                ..colored("Herborn", 24.0, color)
            };
            add_bitmap(&mut cx.stage, "Herborn", style, [10.0, y])?;
        }
        Ok(())
    })
});

fn translucent() -> TextStyle {
    TextStyle {
        stroke: stroked("white", 4.0),
        ..colored(SANS, 64.0, "rgba(255, 0, 0, 0.25)")
    }
}

pub const STROKE_ALPHA: Scene = test_fonts!(
    "bitmap-text-stroke-alpha",
    [
        ("Hi", translucent(), [0.0; 2]),
        ("Hi", translucent(), [0.0, 64.0]),
    ]
);

pub const STROKE_ANCHOR: Scene = Scene::new("bitmap-text-stroke-anchor", |cx| {
    Box::pin(async {
        add_test_fonts(&mut cx.stage)?;
        let style = TextStyle {
            stroke: stroked("black", 10.0),
            align: TextAlign::Center,
            ..wrapped(200.0, true, bold(36.0))
        };
        add_anchored(&mut cx.stage, "PixiJS", style, [0.5; 2], [64.0; 2]).map(drop)
    })
});

fn joined(join: LineJoin) -> TextStyle {
    TextStyle {
        stroke: Some(StrokeStyle {
            join,
            fill: filled("#333333"),
            width: 16.0,
            ..StrokeStyle::default()
        }),
        ..style(OUTFIT, 64.0)
    }
}

pub const STROKE_LINE_JOIN: Scene = outfit!(
    "bitmap-text-stroke-linejoin",
    [
        ("MWV", joined(LineJoin::Miter), [20.0, 20.0]),
        ("MWV", joined(LineJoin::Round), [20.0, 112.0]),
        ("MWV", joined(LineJoin::Bevel), [20.0, 204.0]),
    ]
)
.setup(Setup::sized(200, 300));

fn with_all() -> TextStyle {
    TextStyle {
        drop_shadow: Some(far_shadow(1.0)),
        stroke: stroked("red", 10.0),
        ..bold(50.0)
    }
}

pub const STROKE_SHADOW: Scene = test_fonts!(
    "bitmap-text-stroke-shadow",
    [("H", with_all(), [0.0; 2]), ("H", with_all(), [0.0, 50.0]),]
);

/// Instead of U+2665, this has a heart that is in one of the fonts.
pub const WHITE_SPACE: Scene = Scene::new("bitmap-text-whitespace", |cx| Box::pin(white_space(cx)))
    .setup(Setup::sized(700, 850));

async fn white_space(cx: &mut SceneContext) -> Result<(), SceneError> {
    let long = " Should have\tspace\u{2003}at the\u{2000}beginning of the line.\n   And 3 more here. But after \
         that there should be no\u{3000}more ridiculous spaces at the beginning of lines. And none at the end. And \
         all this text is just to check the wrapping abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz. I \
         \u{2764} text. 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2     ";
    let stage = &mut cx.stage;
    load_outfit(stage).await?;
    add_test_fonts(stage)?;
    let modes = [WhiteSpace::Normal, WhiteSpace::Pre, WhiteSpace::PreLine];
    let column = 700.0 / 3.0;
    for (index, (white_space, name)) in modes
        .into_iter()
        .zip(["normal", "pre", "pre-line"])
        .enumerate()
    {
        let x = (index as f32 + 0.5) * column;
        let label = colored(OUTFIT, 28.0, "black");
        add_anchored(stage, name, label, [0.5, 0.0], [x, 10.0])?;
        let short = TextStyle {
            white_space,
            ..wrapped(column - 20.0, false, style(OUTFIT, 28.0))
        };
        let text = "Hello    World\n\nNew Line";
        add_anchored(stage, text, short, [0.5, 0.0], [x, 50.0])?;
        let small = TextStyle {
            white_space,
            letter_spacing: 4.0,
            ..wrapped(column - 20.0, true, style(OUTFIT, 20.0))
        };
        add_anchored(stage, long, small, [0.5, 0.0], [x, 200.0])?;
    }
    Ok(())
}

pub const WORD_WRAP_LONG: Scene = Scene::new("bitmap-text-word-wrap-long", |cx| {
    Box::pin(async {
        load_outfit(&mut cx.stage).await?;
        for (text, y) in [
            ("Long words are problematic.", 0.0),
            ("This has only short words.", 210.0),
        ] {
            let area = Graphics::new();
            area.rect(0.0, 0.0, 200.0, 200.0).fill(0x3366ff);
            add_view(&mut cx.stage, area, [0.0, y])?;
            let style = TextStyle {
                font_weight: 700,
                align: TextAlign::Center,
                ..wrapped(100.0, false, style(OUTFIT, 30.0))
            };
            add_anchored(&mut cx.stage, text, style, [0.5; 2], [100.0, y + 100.0])?;
        }
        Ok(())
    })
})
.setup(Setup::sized(200, 420));

const LONG_WORD: &str = "Supercalifragilisticexpialidocious";

pub const WORD_WRAP: Scene = outfit!(
    "bitmap-text-word-wrap",
    [
        (
            "Hello world this is a test",
            wrapped(200.0, false, colored(OUTFIT, 28.0, "black")),
            [10.0, 10.0]
        ),
        (
            LONG_WORD,
            wrapped(200.0, false, colored(OUTFIT, 28.0, "black")),
            [10.0, 110.0]
        ),
        (
            LONG_WORD,
            wrapped(200.0, true, colored(OUTFIT, 28.0, "black")),
            [10.0, 200.0]
        ),
    ]
)
.setup(Setup::sized(300, 350));

pub const WRAP: Scene = Scene::new("bitmap-text-wrap", |cx| {
    Box::pin(async {
        load_outfit(&mut cx.stage).await?;
        let style = |break_words| wrapped(72.0, break_words, style(OUTFIT, 24.0));
        let first = add_bitmap(&mut cx.stage, "thiswillbreak", style(true), [0.0; 2])?;
        let height = cx.stage.scene().local_bounds(first)?.bottom();
        let position = [0.0, height + 10.0];
        add_bitmap(&mut cx.stage, "thiswillnotbreak", style(false), position).map(drop)
    })
});

pub const SIMPLE: Scene = outfit!(
    "dynamic-bitmap-text",
    [
        ("hello!", style(OUTFIT, 32.0), [0.0; 2]),
        (
            "hello!",
            TextStyle {
                stroke: stroked("blue", 5.0),
                ..style(OUTFIT, 40.0)
            },
            [0.0, 30.0]
        ),
        (
            "hello!",
            TextStyle {
                stroke: stroked("red", 4.0),
                ..colored(OUTFIT, 32.0, "blue")
            },
            [0.0, 80.0]
        ),
    ]
);

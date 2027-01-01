// Ported from PixiJS v8.24.0 tests/visual/scenes/text-bitmap/*.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).
//! Bitmap fonts made from vector fonts.

use std::rc::Rc;

use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, LineJoin, Paint, SamplerStyle,
    ScaleMode, StrokeStyle, TextureSpace,
};
use rpixi_core::math::Point;
use rpixi_text::bitmap_library::BitmapFontInstallOptions;
use rpixi_text::dynamic_font::CharacterSet;
use rpixi_text::style::{TextAlign, TextStyle};

use super::texts::far_shadow;
use super::{
    LOADED, SANS, add_anchored, add_bitmap, add_test_fonts, bold, colored, failed, filled, install,
    italic, load_variable, stroked, style, wrapped,
};
use crate::engine::Setup;
use crate::scene::Scene;

/// A scene of bitmap texts in a font from a file, each with its text, style and position.
macro_rules! loaded {
    ($id:literal, [$(($text:expr, $style:expr, $position:expr)),* $(,)?]) => {
        Scene::new($id, |cx| {
            Box::pin(async {
                load_variable(&mut cx.stage).await?;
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

pub const INSTALL_FILL: Scene = Scene::new("bitmap-install-fill", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_variable(stage).await?;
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
            ..style(LOADED, 36.0)
        };
        install(stage, "nonTint", with_gradient)?;
        install(stage, "tint", style(LOADED, 36.0))?;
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
        load_variable(stage).await?;
        let font = TextStyle {
            letter_spacing: 5.0,
            stroke: stroked("white", 4.0),
            ..colored(LOADED, 36.0, "blue")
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
        load_variable(stage).await?;
        for (name, factor, y) in [
            ("normal", 1.0, 0.0),
            ("small", 0.5, 30.0),
            ("large", 2.0, 60.0),
        ] {
            let font = TextStyle {
                letter_spacing: 5.0,
                line_height: 20.0,
                stroke: stroked("yellow", 4.0 * factor),
                ..colored(LOADED, 35.0 * factor, "green")
            };
            install(stage, name, font)?;
            add_bitmap(stage, "Canvas", style(name, 35.0), [0.0, y])?;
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
        load_variable(stage).await?;
        add_test_fonts(stage)?;
        install(stage, "loaded-emoji", style(LOADED, 50.0))?;
        let text = "🔥👍\u{1F3FD}\n👨\u{200D}👩\u{200D}👧🇹🇼";
        add_bitmap(stage, text, style("loaded-emoji", 50.0), [0.0; 2]).map(drop)
    })
});

/// Upstream sets one fill to null, which cannot be expressed here. It means white, like no fill at all.
pub const FILL: Scene = Scene::new("bitmap-text-fill", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_variable(stage).await?;
        add_test_fonts(stage)?;
        for (text, style, y) in [
            ("Im fill 0x0", colored(LOADED, 26.0, "black"), 0.0),
            ("Im fill null", style(SANS, 26.0), 30.0),
            ("Im fill undefined", style(LOADED, 26.0), 60.0),
            ("Im fill red", colored(LOADED, 26.0, "red"), 90.0),
        ] {
            add_bitmap(stage, text, style, [0.0, y])?;
        }
        Ok(())
    })
});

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
            ..BitmapFontInstallOptions::new("big", font)
        };
        let installed = stage.app.context().install_bitmap_font(&options);
        installed.map_err(failed)?;
        let text = add_anchored(stage, "1234", style("big", 20.0), [0.5; 2], [64.0; 2])?;
        Ok(stage.scene().set_scale(text, [8.0; 2])?)
    })
});

pub const ITALICS_LARGE: Scene = test_fonts!(
    "bitmap-text-italics-large",
    [("WORLD", italic(bold(64.0)), [0.0; 2]),]
)
.setup(Setup::sized(256, 128));

pub const ITALICS: Scene = test_fonts!(
    "bitmap-text-italics",
    [("Italic", italic(style(SANS, 32.0)), [0.0; 2]),]
);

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

pub const WRAP: Scene = Scene::new("bitmap-text-wrap", |cx| {
    Box::pin(async {
        load_variable(&mut cx.stage).await?;
        let style = |break_words| wrapped(72.0, break_words, style(LOADED, 24.0));
        let first = add_bitmap(&mut cx.stage, "thiswillbreak", style(true), [0.0; 2])?;
        let height = cx.stage.scene().local_bounds(first)?.bottom();
        let position = [0.0, height + 10.0];
        add_bitmap(&mut cx.stage, "thiswillnotbreak", style(false), position).map(drop)
    })
});

pub const SIMPLE: Scene = loaded!(
    "dynamic-bitmap-text",
    [
        ("hello!", style(LOADED, 32.0), [0.0; 2]),
        (
            "hello!",
            TextStyle {
                stroke: stroked("blue", 5.0),
                ..style(LOADED, 40.0)
            },
            [0.0, 30.0]
        ),
        (
            "hello!",
            TextStyle {
                stroke: stroked("red", 4.0),
                ..colored(LOADED, 32.0, "blue")
            },
            [0.0, 80.0]
        ),
    ]
);

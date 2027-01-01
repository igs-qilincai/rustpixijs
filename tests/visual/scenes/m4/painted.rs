// Ported from PixiJS v8.24.0 tests/visual/scenes/{text,text-split}/*.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).
//! Gradients, patterns, strokes, resolutions and everything else that only texts in vector fonts have.

use std::rc::Rc;

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, Paint, Pattern, SamplerStyle,
    ScaleMode, StrokeStyle, Texture, TextureDescriptor, TextureSpace,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;
use rpixi_text::style::{DropShadow, TextAlign, TextBaseline, TextStyle};
use rpixi_text::text::Text;

use super::kinds::{Kind, Kinds, Shown, kinds, load_fonts};
use super::texts::far_shadow;
use super::{
    LOADED, SANS, add_frame, add_view, bold, colored, failed, filled, install, italic, stroked,
    style, wrapped,
};
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::{Scene, SceneContext};

pub fn linear(
    start: [f32; 2],
    end: [f32; 2],
    space: TextureSpace,
    stops: &[(f32, u32)],
) -> FillStyle {
    let kind = GradientKind::Linear {
        start: start.into(),
        end: end.into(),
    };
    gradient(kind, space, stops)
}

pub fn gradient(kind: GradientKind, space: TextureSpace, stops: &[(f32, u32)]) -> FillStyle {
    let stop = |&(offset, color): &(f32, u32)| {
        let [red, green, blue] = filled(color).color;
        ColorStop {
            offset,
            color: [red, green, blue, 1.0],
        }
    };
    let options = GradientOptions {
        space,
        ..GradientOptions::default()
    };
    let gradient = Gradient::new(kind, stops.iter().map(stop).collect(), options);
    FillStyle {
        paint: Paint::Gradient(Rc::new(gradient)),
        ..FillStyle::default()
    }
}

pub fn outline(fill: FillStyle, width: f32) -> Option<StrokeStyle> {
    Some(StrokeStyle {
        fill,
        width,
        ..StrokeStyle::default()
    })
}

pub const PRIMARY: [(f32, u32); 3] = [(0.0, 0xff0000), (0.5, 0x00ff00), (1.0, 0x0000ff)];
const LOCAL: TextureSpace = TextureSpace::Local;
const GLOBAL: TextureSpace = TextureSpace::Global;

pub const BASELINES: Kinds = kinds!("text-baselines-full", build baselines, Setup::sized(700, 64));

async fn baselines(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let line = Graphics::new();
    line.move_to(0.0, 20.0).line_to(1100.0, 20.0);
    line.stroke(StrokeStyle::new(2.0, "yellow"));
    stage.add(line)?;
    for (index, (name, text_baseline)) in [
        ("top", TextBaseline::Top),
        ("hanging", TextBaseline::Hanging),
        ("middle", TextBaseline::Middle),
        ("alphabetic", TextBaseline::Alphabetic),
        ("ideographic", TextBaseline::Ideographic),
        ("bottom", TextBaseline::Bottom),
    ]
    .into_iter()
    .enumerate()
    {
        let style = TextStyle {
            text_baseline,
            padding: 100.0,
            ..style(LOADED, 20.0)
        };
        kind.show(stage, name, style, [10.0 + index as f32 * 125.0, 0.0])?;
    }
    Ok(())
}

pub const DROP_SHADOW_LOW_RES: Kinds =
    kinds!("text-drop-shadow-low-res", build drop_shadow_low_res);

async fn drop_shadow_low_res(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    for (resolution, y) in [(0.25, 4.0), (0.5, 68.0)] {
        let style = TextStyle {
            drop_shadow: Some(DropShadow {
                color: filled("red").color,
                distance: 6.0,
                angle: std::f32::consts::FRAC_PI_4,
                ..DropShadow::default()
            }),
            ..bold(40.0)
        };
        let text = kind.show(stage, "Pixi,", style, [8.0, y])?;
        set_resolution(stage, &text, resolution);
    }
    Ok(())
}

fn set_resolution(stage: &mut RpixiStage, text: &Shown, resolution: f32) {
    let node = [text.node()];
    for node in node.iter().chain(text.chars()) {
        if let Some(text) = stage.scene().view_mut::<Text>(*node) {
            text.set_resolution(Some(resolution));
        }
    }
}

/// The resolution changes after the text was drawn.
pub const DYNAMIC: Kinds = kinds!("text-dynamic", build dynamic);

async fn dynamic(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let text = kind.show(stage, "PixiJS", bold(36.0), [0.0; 2])?;
    stage.render()?;
    set_resolution(stage, &text, 0.5);
    Ok(())
}

pub const FILL_GRADIENT: Kinds = kinds!("text-fill-gradient", build fill_gradient);

async fn fill_gradient(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    for (space, is_stroke, y) in [
        (GLOBAL, false, 0.0),
        (LOCAL, false, 32.0),
        (GLOBAL, true, 64.0),
        (LOCAL, true, 96.0),
    ] {
        let end = if space == LOCAL {
            [1.0; 2]
        } else {
            [60.0, 30.0]
        };
        let gradient = linear([0.0; 2], end, space, &PRIMARY);
        let style = if is_stroke {
            TextStyle {
                fill: FillStyle::new("white", 0.5),
                stroke: outline(gradient, 5.0),
                ..style(LOADED, 26.0)
            }
        } else {
            TextStyle {
                fill: gradient,
                ..style(LOADED, 26.0)
            }
        };
        kind.show(stage, "Im fill", style, [5.0, y])?;
    }
    Ok(())
}

pub const FILL_PADDING: Scene = Scene::new("m4-text-fill-padding", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let vertical = |stops| linear([0.0; 2], [0.0, 1.0], LOCAL, stops);
        let style = TextStyle {
            fill: vertical(&[(0.0, 0xff0000), (1.0, 0x0000ff)]),
            stroke: outline(vertical(&[(0.0, 0xffffff), (1.0, 0x000000)]), 4.0),
            ..style(SANS, 32.0)
        };
        let first = Kind::Text.show(stage, "P: 0", style.clone(), [0.0; 2])?;
        let y = stage.scene().size(first.node())?.y;
        let style = TextStyle {
            padding: 1000.0,
            ..style
        };
        Kind::Text.show(stage, "P: 1000", style, [0.0, y]).map(drop)
    })
});

pub const FILL_PATTERN: Scene = Scene::new("m4-text-fill-pattern", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let style = TextStyle {
            fill: patterned(tiles(stage, [26, 37], 13)?),
            ..style(LOADED, 64.0)
        };
        Kind::Text.show(stage, "Pattern", style, [0.0; 2])?;
        Kind::Text.show(stage, "Solid", colored(LOADED, 64.0, "red"), [0.0, 80.0])?;
        Ok(())
    })
})
.setup(Setup::sized(256, 160));

/// A picture of our own, in place of one of upstream: squares in five colors.
pub fn tiles(
    stage: &mut RpixiStage,
    [width, height]: [u32; 2],
    side: u32,
) -> Result<Texture, SceneError> {
    const COLORS: [[u8; 4]; 5] = [
        [255, 200, 0, 255],
        [230, 40, 90, 255],
        [40, 90, 230, 255],
        [250, 250, 250, 255],
        [20, 140, 60, 255],
    ];
    let color = |x: u32, y: u32| COLORS[((x / side + 2 * (y / side)) % 5) as usize];
    let pixels = (0..height).flat_map(|y| (0..width).flat_map(move |x| color(x, y)));
    let descriptor = TextureDescriptor::new(width, height);
    let texture = stage
        .scene()
        .textures
        .create(descriptor, pixels.collect::<Vec<_>>());
    Ok(texture?.into())
}

fn patterned(texture: Texture) -> FillStyle {
    FillStyle {
        paint: Paint::Pattern(Rc::new(Pattern::new(texture))),
        ..FillStyle::default()
    }
}

/// Texts that change while only one of each pair is visible.
pub const INVISIBLE_UPDATE: Scene = Scene::new("m4-text-invisible-value-update", |cx| {
    Box::pin(invisible_update(cx))
});

async fn invisible_update(cx: &mut SceneContext) -> Result<(), SceneError> {
    let stage = &mut cx.stage;
    load_fonts(stage).await?;
    let style = TextStyle {
        line_height: 24.0,
        ..colored(SANS, 24.0, "black")
    };
    let mut texts = Vec::new();
    for (kind, text, y) in [
        (Kind::Bitmap, "BText 0", 0.0),
        (Kind::Bitmap, "BText 0", 24.0),
        (Kind::Text, "Text 0", 48.0),
        (Kind::Text, "Text 0", 72.0),
    ] {
        texts.push(kind.show(stage, text, style.clone(), [0.0, y])?);
    }
    stage.render()?;
    let hidden = [texts[0].node(), texts[2].node()];
    for node in hidden {
        stage.scene().set_visible(node, false)?;
    }
    stage.render()?;
    for step in 1..=3 {
        for (index, text) in texts.iter_mut().enumerate() {
            let first = if index < 2 { "B" } else { "" };
            text.set_text(stage, &format!("{first}Text {step}"))?;
        }
        stage.render()?;
    }
    for node in hidden {
        stage.scene().set_visible(node, true)?;
    }
    Ok(())
}

/// A bitmap text and a text.
pub const ITALICS: Scene = Scene::new("m4-italics", |cx| {
    Box::pin(both(
        &mut cx.stage,
        "Italic",
        italic(style(SANS, 32.0)),
        40.0,
    ))
});

pub const ITALICS_LARGE: Scene = Scene::new("m4-italics-large", |cx| {
    Box::pin(both(&mut cx.stage, "WORLD", italic(bold(64.0)), 64.0))
})
.setup(Setup::sized(256, 128));

async fn both(
    stage: &mut RpixiStage,
    text: &str,
    style: TextStyle,
    y: f32,
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    Kind::Bitmap.show(stage, text, style.clone(), [0.0; 2])?;
    Kind::Text.show(stage, text, style, [0.0, y]).map(drop)
}

pub const LEADING: Scene = Scene::new("m4-text-leading", |cx| {
    Box::pin(async {
        load_fonts(&mut cx.stage).await?;
        for (text, leading, x) in [
            ("ld:0\nLine2", 0.0, 10.0),
            ("ld:10\nLine2", 10.0, 140.0),
            ("ld:20\nLine2", 20.0, 270.0),
        ] {
            let style = TextStyle {
                leading,
                ..colored(LOADED, 24.0, "black")
            };
            Kind::Text.show(&mut cx.stage, text, style, [x, 10.0])?;
        }
        Ok(())
    })
})
.setup(Setup::sized(400, 100));

pub fn warm() -> FillStyle {
    let stops = [(0.0, 0xff0000), (0.5, 0xff8800), (1.0, 0xffff00)];
    linear([0.0; 2], [1.0, 0.0], LOCAL, &stops)
}

pub fn cool() -> FillStyle {
    linear(
        [0.0; 2],
        [0.0, 1.0],
        LOCAL,
        &[(0.0, 0x0000ff), (1.0, 0x00ffff)],
    )
}

pub fn rainbow() -> FillStyle {
    let stops = [
        (0.0, 0xff0000),
        (0.2, 0xff8800),
        (0.4, 0xffff00),
        (0.6, 0x00ff00),
        (0.8, 0x0000ff),
        (1.0, 0x8800ff),
    ];
    linear([0.0; 2], [1.0; 2], LOCAL, &stops)
}

pub fn radial() -> FillStyle {
    let center = Point::new(0.5, 0.5);
    let kind = GradientKind::Radial {
        center,
        inner_radius: 0.0,
        outer_center: center,
        outer_radius: 0.7,
        scale: 1.0,
        rotation: 0.0,
    };
    gradient(kind, LOCAL, &[(0.0, 0xffffff), (1.0, 0x8800ff)])
}

pub fn wide() -> FillStyle {
    linear([0.0; 2], [200.0, 0.0], GLOBAL, &PRIMARY)
}

pub fn neon() -> Option<StrokeStyle> {
    let stops = [(0.0, 0x00ffff), (1.0, 0xff00ff)];
    outline(linear([0.0; 2], [1.0, 0.0], LOCAL, &stops), 3.0)
}

pub const MULTI_GRADIENT: Kinds =
    kinds!("text-multi-gradient", build multi_gradient, Setup::sized(300, 140));

async fn multi_gradient(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    for (text, fill, stroke, position) in [
        ("Warm", warm(), None, [5.0, 0.0]),
        ("Cool", cool(), None, [70.0, 0.0]),
        ("Rainbow", rainbow(), None, [130.0, 0.0]),
        ("Linear", warm(), None, [5.0, 32.0]),
        ("Radial", radial(), None, [100.0, 32.0]),
        ("One Two Three", wide(), None, [5.0, 64.0]),
        ("Both", cool(), neon(), [5.0, 96.0]),
    ] {
        let style = TextStyle {
            fill,
            stroke,
            ..style(LOADED, 24.0)
        };
        kind.show(stage, text, style, position)?;
    }
    Ok(())
}

pub const MULTILINE_GRADIENT: Scene = Scene::new("m4-text-multiline-gradient", |cx| {
    Box::pin(async {
        load_fonts(&mut cx.stage).await?;
        let vertical = |stops| linear([0.0; 2], [0.0, 1.0], LOCAL, stops);
        let style = TextStyle {
            fill: vertical(&[(0.0, 0xffffff), (1.0, 0x000000)]),
            stroke: outline(vertical(&[(0.0, 0xff0000), (1.0, 0x0000ff)]), 10.0),
            ..style(SANS, 36.0)
        };
        let text = "Live\nLife\nLove";
        Kind::Text
            .show(&mut cx.stage, text, style, [0.0; 2])
            .map(drop)
    })
});

pub const PATTERN_GRADIENT: Scene = Scene::new("m4-text-pattern-gradient", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let texture = tiles(stage, [750, 750], 25)?;
        let gradient = linear([0.0; 2], [1.0, 0.0], LOCAL, &PRIMARY);
        let mut y = 0.0;
        for fill in [gradient, patterned(texture)] {
            let style = TextStyle {
                stroke: outline(fill, 10.0),
                ..style(SANS, 36.0)
            };
            let text = Kind::Text.show(stage, "PixiJS", style, [0.0, y])?;
            y += stage.scene().size(text.node())?.y;
        }
        Ok(())
    })
});

/// White text on white, with a stroke that has no width. Nothing of it may be visible.
pub const STROKE: Scene = Scene::new("m4-text-stroke", |cx| {
    Box::pin(no_stroke(&mut cx.stage, "white"))
})
.control(|cx| Box::pin(no_stroke(&mut cx.stage, "black")));

async fn no_stroke(stage: &mut RpixiStage, color: &str) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let area = Graphics::new();
    area.rect(0.0, 0.0, 128.0, 128.0).fill("white");
    stage.add(area)?;
    let style = TextStyle {
        stroke: stroked("black", 0.0),
        align: TextAlign::Center,
        fill: filled(color),
        ..wrapped(200.0, true, bold(36.0))
    };
    Kind::Text
        .show(stage, "PixiJS is very cool indeed", style, [0.0; 2])
        .map(drop)
}

/// The whole text has a bitmap text below.
pub const STROKE_ALPHA: Kinds = kinds!("text-stroke-alpha", build stroke_alpha);

async fn stroke_alpha(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let style = TextStyle {
        stroke: stroked("white", 4.0),
        ..colored(SANS, 64.0, "rgba(255, 0, 0, 0.25)")
    };
    with_bitmap(stage, kind, "Hi", style, 64.0).await
}

async fn with_bitmap(
    stage: &mut RpixiStage,
    kind: Kind,
    text: &str,
    style: TextStyle,
    y: f32,
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    kind.show(stage, text, style.clone(), [0.0; 2])?;
    if kind == Kind::Text {
        Kind::Bitmap.show(stage, text, style, [0.0, y])?;
    }
    Ok(())
}

pub const STROKE_ANCHOR: Kinds = kinds!("text-stroke-anchor", build stroke_anchor);

async fn stroke_anchor(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = TextStyle {
        stroke: stroked("black", 10.0),
        align: TextAlign::Center,
        ..wrapped(200.0, true, bold(36.0))
    };
    kind.show_anchored(stage, "PixiJS", style, [0.5; 2], [64.0; 2])
        .map(drop)
}

/// Strokes that get wider, and fills with another color.
pub const STROKE_FILLS: Kinds = kinds!("text-stroke-fills", build stroke_fills);

async fn stroke_fills(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let gradient = linear([0.0; 2], [67.0, 0.0], GLOBAL, &PRIMARY);
    let styles = [(1.0, filled("red")), (0.5, filled("red")), (0.5, gradient)];
    let styles = styles.map(|(alpha, stroke)| TextStyle {
        fill: FillStyle::new("white", alpha),
        stroke: outline(stroke, 1.0),
        ..style(SANS, 24.0)
    });
    let height = size_of(stage, "PixiJS", &styles[0])?.y;
    let mut texts = Vec::new();
    for (style, line) in styles.into_iter().zip([0.0, 1.0, 2.0]) {
        texts.push(kind.show(stage, "PixiJS", style, [0.0, line * height])?);
    }
    stage.render()?;
    for (text, alpha) in texts.iter_mut().zip([1.0, 0.5, 1.0]) {
        text.change_style(stage, |style| {
            style.fill = FillStyle::new("blue", alpha);
            if let Some(stroke) = &mut style.stroke {
                stroke.width = 5.0;
            }
        })?;
    }
    Ok(())
}

/// As one node.
fn size_of(stage: &mut RpixiStage, text: &str, style: &TextStyle) -> Result<Point, SceneError> {
    let node = Kind::Text
        .show(stage, text, style.clone(), [0.0; 2])?
        .node();
    let size = stage.scene().size(node)?;
    stage.scene().destroy(node)?;
    Ok(size)
}

pub const STROKE_SHADOW: Kinds = kinds!("text-stroke-shadow", build stroke_shadow);

async fn stroke_shadow(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let style = TextStyle {
        drop_shadow: Some(far_shadow(1.0)),
        stroke: stroked("red", 10.0),
        ..bold(50.0)
    };
    with_bitmap(stage, kind, "H", style, 50.0).await
}

/// Ten times as large, and not filtered.
pub const TEXTURE_STYLE: Scene = Scene::new("m4-text-texture-style", |cx| {
    Box::pin(async {
        load_fonts(&mut cx.stage).await?;
        let style = TextStyle {
            line_height: 15.0,
            letter_spacing: 6.0,
            ..style(SANS, 18.0)
        };
        let mut text = Text::new("X", style);
        text.set_texture_style(SamplerStyle {
            mag_filter: ScaleMode::Nearest,
            min_filter: ScaleMode::Nearest,
            mipmap_filter: ScaleMode::Nearest,
            ..SamplerStyle::default()
        });
        let text = add_view(&mut cx.stage, text, [0.0; 2])?;
        Ok(cx.stage.scene().set_scale(text, [10.0; 2])?)
    })
});

pub const TRIM: Scene = Scene::new("m4-text-trim", |cx| {
    Box::pin(async {
        load_fonts(&mut cx.stage).await?;
        for (trim, y) in [(true, 0.0), (false, 30.0)] {
            let style = TextStyle {
                trim,
                ..style(SANS, 20.0)
            };
            Kind::Text.show(&mut cx.stage, "    text     ", style, [0.0, y])?;
        }
        Ok(())
    })
});

pub const TRIM_BOUNDS: Kinds = kinds!("text-trim-bounds", build trim_bounds);

async fn trim_bounds(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    let style = colored(SANS, 24.0, "red");
    framed(stage, kind, ["NO TRIM", "TRIM"], &style).await
}

/// A text with its bounds, and another one that is trimmed.
pub async fn framed(
    stage: &mut RpixiStage,
    kind: Kind,
    texts: [&str; 2],
    style: &TextStyle,
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let mut y = 0.0;
    for (text, trim, padding) in [(texts[0], false, 25.0), (texts[1], true, 5.0)] {
        let style = TextStyle {
            trim,
            padding,
            letter_spacing: 2.0,
            ..style.clone()
        };
        let text = kind.show(stage, text, style, [10.0, y])?;
        y = add_frame(stage, text.node(), 0xfeeb77, 2.0)?[3] + 5.0;
    }
    Ok(())
}

pub const TRIM_DYNAMIC: Kinds =
    kinds!("text-trim-dynamic", build trim_dynamic, Setup::sized(750, 40));

async fn trim_dynamic(stage: &mut RpixiStage, kind: Kind) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let style = TextStyle {
        trim: true,
        fill: filled("black"),
        ..italic(bold(36.0))
    };
    let text = "Rich text with a lot of options and across multiple lines";
    let mut text = kind.show(stage, text, style, [0.0; 2])?;
    stage.render()?;
    text.set_text(stage, "Rich text with a lot of option 22222")
}

pub const TRIM_RESOLUTION: Scene = Scene::new("m4-text-trim-res", |cx| {
    Box::pin(async {
        load_fonts(&mut cx.stage).await?;
        let style = TextStyle {
            trim: true,
            ..style(SANS, 40.0)
        };
        Kind::Text.show(&mut cx.stage, "TRIM", style.clone(), [0.0; 2])?;
        let text = Text::new("TRIM", style).with_resolution(4.0);
        add_view(&mut cx.stage, text, [0.0, 50.0]).map(drop)
    })
});

/// The first text has just as much room as it needs.
pub const WORD_WRAP_EXACT: Scene = Scene::new("m4-text-word-wrap-no-premature-break", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let (text, style) = ("p jdk f svzmrq", colored(LOADED, 24.0, "black"));
        let width = size_of(stage, text, &style)?.x.ceil() + 1.0;
        Kind::Text.show(stage, text, wrapped(width, false, style.clone()), [10.0; 2])?;
        Kind::Text.show(stage, text, style, [10.0, 50.0]).map(drop)
    })
})
.setup(Setup::sized(300, 128));

/// A texture made from a text, as `getTexture` does it.
pub const TEXTURE: Scene = Scene::new("m4-create-text", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let style = TextStyle {
            stroke: stroked("white", 2.0),
            line_height: 15.0,
            letter_spacing: 6.0,
            drop_shadow: Some(DropShadow {
                blur: 5.0,
                color: filled("blue").color,
                ..DropShadow::default()
            }),
            ..style(SANS, 18.0)
        };
        let text = Kind::Text.show(stage, "text as\ntexture\n🔥", style, [0.0; 2])?;
        let size = stage.scene().size(text.node())?;
        let region = Rectangle::new(0.0, 0.0, size.x.ceil(), size.y.ceil());
        let options = GenerateTextureOptions::new(region);
        let mut cx = stage.app.context();
        let texture = cx.generate_texture(text.node(), &options).map_err(failed)?;
        stage.scene().destroy(text.node())?;
        let mut sprite = Sprite::new(texture);
        sprite.set_anchor(Point::new(0.5, 0.5));
        let sprite = stage.add(sprite)?;
        Ok(stage.scene().set_position(sprite, [64.0; 2])?)
    })
});

/// The characters become a staircase.
fn step_down(stage: &mut RpixiStage, text: &Shown) -> Result<(), SceneError> {
    for (index, char) in text.chars().iter().enumerate() {
        let x = stage.scene().position(*char).x;
        stage
            .scene()
            .set_position(*char, [x, 10.0 + index as f32 * 10.0])?;
        let root = stage.root;
        stage.scene().add_child(root, *char)?;
    }
    Ok(())
}

pub const SPLIT: Scene = Scene::new("m4-text-split", |cx| {
    Box::pin(async {
        load_fonts(&mut cx.stage).await?;
        let style = colored(LOADED, 35.0, "black");
        let text = Kind::Split.show(&mut cx.stage, "Canvas", style, [0.0; 2])?;
        step_down(&mut cx.stage, &text)
    })
});

pub const SPLIT_BITMAP: Scene = Scene::new("m4-bitmap-split", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_fonts(stage).await?;
        let font = TextStyle {
            letter_spacing: 5.0,
            line_height: 20.0,
            stroke: stroked("yellow", 4.0),
            ..colored(LOADED, 35.0, "green")
        };
        install(stage, "normal-stroke-font", font)?;
        let style = Kind::SplitBitmap.style("normal-stroke-font", 35.0);
        let text = Kind::SplitBitmap.show(stage, "Canvas", style, [0.0; 2])?;
        step_down(stage, &text)
    })
});

/// Texts that begin with spaces, cut and as a whole. Upstream has a fourth column with HTML.
pub const LEADING_SPACES: Scene = Scene::new("m4-text-leading-whitespace-split", |cx| {
    Box::pin(leading_spaces(&mut cx.stage))
})
.setup(Setup::sized(800, 320));

async fn leading_spaces(stage: &mut RpixiStage) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    let plain = "  Hello, world!";
    let tagged = "  <green>Hello,</green> <red>world!</red>";
    let tag_styles = super::tags([("green", "#66ff66"), ("red", "#ff6666")]);
    let label = |size| colored(LOADED, size, "black");
    for (x, name, text, kinds) in [
        (10.0, "Canvas Text", plain, [Kind::Split, Kind::Text]),
        (210.0, "Tagged Text", tagged, [Kind::Split, Kind::Text]),
        (
            410.0,
            "Bitmap Text",
            plain,
            [Kind::SplitBitmap, Kind::Bitmap],
        ),
    ] {
        Kind::Text.show(stage, name, label(14.0), [x, 10.0])?;
        let marker = Graphics::new();
        marker.rect(x, 40.0, 1.0, 220.0).fill(0xff00ff);
        stage.add(marker)?;
        for (kind, name, y) in kinds
            .into_iter()
            .zip(["split", "regular"])
            .zip([60.0, 140.0])
            .map(|((kind, name), y)| (kind, name, y))
        {
            let style = TextStyle {
                tag_styles: (text == tagged).then(|| tag_styles.clone()).flatten(),
                ..style(LOADED, 24.0)
            };
            kind.show(stage, text, style, [x, y])?;
            Kind::Text.show(stage, name, label(11.0), [x, y + 40.0])?;
        }
    }
    Ok(())
}

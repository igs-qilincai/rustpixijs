//! M4: text.
//!
//! The scenes with pictures of their own only use the fonts of the tests of `rpixi-text`, and colors instead of images:
//! nothing that belongs to PixiJS may be in the repository. Those in `prebuilt` are compared with upstream and load
//! the same files.

use std::fmt::Write;
use std::rc::Rc;

use rpixi::assets::{AssetData, FontAsset, UnresolvedAsset};
use rpixi_core::color::Color;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeId, StrokeStyle, View};
use rpixi_core::math::Point;
use rpixi_text::bitmap_library::BitmapFontInstallOptions;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::font::FontDescriptor;
use rpixi_text::style::{FontStyle, TagStyle, TextStyle};

use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

mod bitmap;
mod chinese;
mod filtered;
mod kinds;
mod mixed;
mod painted;
mod prebuilt;
mod tagged;
mod texts;

pub const SCENES: &[Scene] = &[
    bitmap::INSTALL_FILL,
    bitmap::INSTALL_LAYOUT,
    bitmap::INSTALL_SIZES,
    texts::ALIGNMENT.bitmap,
    texts::BASIC.bitmap,
    texts::BOUNDS.bitmap,
    texts::BREAK_ALL.bitmap,
    texts::BREAK_WORD_AT_START.bitmap,
    texts::BREAK_WORD.bitmap,
    texts::DROP_SHADOW_WORD_WRAP.bitmap,
    texts::DROP_SHADOW.bitmap,
    texts::DYNAMIC_DESTROY.bitmap,
    texts::DYNAMIC_UPDATE.bitmap,
    bitmap::DYNAMIC,
    bitmap::EMOJI,
    bitmap::FILL,
    texts::FONT_STYLES.bitmap,
    texts::FONT_WEIGHTS.bitmap,
    prebuilt::GLYPHLESS_WORD_BREAK,
    bitmap::INSTALL_NUMERIC,
    bitmap::ITALICS_LARGE,
    bitmap::ITALICS,
    texts::LETTER_SPACING.bitmap,
    texts::LINE_HEIGHT.bitmap,
    texts::LOAD_TTF.bitmap,
    prebuilt::NO_BASE_XML,
    prebuilt::NO_BASE,
    bitmap::STROKE_ALPHA,
    bitmap::STROKE_ANCHOR,
    texts::STROKE_LINE_JOIN.bitmap,
    bitmap::STROKE_SHADOW,
    texts::WHITE_SPACE.bitmap,
    texts::WORD_WRAP_LONG.bitmap,
    texts::WORD_WRAP.bitmap,
    bitmap::WRAP,
    filtered::TINTED,
    bitmap::SIMPLE,
    prebuilt::MSDF,
    prebuilt::SDF,
    mixed::CACHE_AS_TEXTURE,
    mixed::DISPLAY_STATUS,
    mixed::INVISIBLE_STAGE,
    mixed::VISIBLE_STAGE,
    mixed::DYNAMIC_SCALING,
    mixed::LINE_HEIGHT,
    mixed::STROKE,
    texts::ALIGNMENT.text,
    texts::ALIGNMENT.split,
    painted::BASELINES.text,
    painted::BASELINES.split,
    texts::BASIC.text,
    texts::BASIC.split,
    texts::BOUNDS.text,
    texts::BOUNDS.split,
    texts::BREAK_ALL.text,
    texts::BREAK_WORD_AT_START.text,
    texts::BREAK_WORD.text,
    texts::BREAK_WORD.split_bitmap,
    texts::DROP_SHADOW_WORD_WRAP.text,
    texts::DROP_SHADOW.text,
    texts::DROP_SHADOW.split,
    painted::DROP_SHADOW_LOW_RES.text,
    painted::DROP_SHADOW_LOW_RES.split,
    texts::DYNAMIC_DESTROY.text,
    texts::DYNAMIC_UPDATE.text,
    painted::DYNAMIC.text,
    painted::FILL_GRADIENT.text,
    painted::FILL_GRADIENT.split,
    painted::FILL_PADDING,
    painted::FILL_PATTERN,
    filtered::STYLE.text,
    filtered::STYLE.split,
    texts::FONT_STYLES.text,
    texts::FONT_WEIGHTS.text,
    painted::INVISIBLE_UPDATE,
    painted::ITALICS,
    painted::ITALICS_LARGE,
    painted::LEADING,
    texts::LETTER_SPACING.text,
    texts::LINE_HEIGHT.text,
    texts::LOAD_TTF.text,
    painted::MULTI_GRADIENT.text,
    painted::MULTILINE_GRADIENT,
    painted::PATTERN_GRADIENT,
    painted::STROKE,
    painted::STROKE_ALPHA.text,
    painted::STROKE_ALPHA.split,
    painted::STROKE_ANCHOR.split,
    painted::STROKE_FILLS.text,
    painted::STROKE_FILLS.split,
    texts::STROKE_LINE_JOIN.text,
    painted::STROKE_SHADOW.text,
    painted::STROKE_SHADOW.split,
    painted::TEXTURE,
    painted::TEXTURE_STYLE,
    painted::TRIM,
    painted::TRIM_BOUNDS.text,
    painted::TRIM_BOUNDS.split,
    painted::TRIM_DYNAMIC.text,
    painted::TRIM_DYNAMIC.split,
    painted::TRIM_RESOLUTION,
    texts::WHITE_SPACE.text,
    texts::WHITE_SPACE.split_bitmap,
    texts::WORD_WRAP_LONG.text,
    texts::WORD_WRAP_LONG.split,
    texts::WORD_WRAP.text,
    painted::WORD_WRAP_EXACT,
    painted::SPLIT,
    painted::SPLIT_BITMAP,
    painted::LEADING_SPACES,
    tagged::ALIGNMENT.text,
    tagged::ALIGNMENT.split,
    tagged::BASELINE.text,
    tagged::BASELINE.split,
    tagged::BASELINES.text,
    tagged::BREAK_ALL.text,
    tagged::DROP_SHADOW.text,
    tagged::DROP_SHADOW_WORD_WRAP.text,
    filtered::TAGGED.text,
    filtered::TAGGED.split,
    tagged::FONT_STYLES.text,
    tagged::FONT_STYLES.split,
    tagged::FONT_WEIGHTS.text,
    tagged::MULTI_GRADIENT.text,
    tagged::MULTI_GRADIENT.split,
    tagged::STROKE_ALPHA.text,
    tagged::STROKE_ANCHOR.text,
    tagged::STROKE_FILLS.text,
    tagged::STROKE_FILLS.split,
    tagged::STROKE_SHADOW.text,
    tagged::STROKE.text,
    tagged::INHERITANCE.text,
    tagged::INHERITANCE.split,
    tagged::TAGGED.text,
    tagged::TAGGED.split,
    tagged::TRIM_BOUNDS.text,
    tagged::WHITE_SPACE.text,
    tagged::WORD_WRAP.text,
    tagged::LINE_HEIGHT,
    filtered::EFFECTS,
    chinese::WRAPPING,
    chinese::PUNCTUATION,
    chinese::MIXED,
    chinese::SIZES,
    chinese::STYLES,
    chinese::SPLIT,
    chinese::BITMAP,
];

/// In place of Outfit: [`VARIABLE`], but loaded as a file like there, for one weight.
const LOADED: &str = "Loaded Variable";
/// In place of the other files that upstream loads.
const LOADED_SANS: &str = "Loaded Sans";
/// In place of Arial. It only has the regular weight, so bold letters are made from it.
const SANS: &str = "Rpixi Test Sans";
/// With weights from 400 to 900.
const VARIABLE: &str = "Rpixi Test Variable";
/// Chinese.
const TC: &str = "Rpixi Test TC";

fn failed(error: impl std::fmt::Display) -> SceneError {
    SceneError::Engine(error.to_string())
}

const SANS_FILE: &[u8] =
    include_bytes!("../../../../crates/rpixi-text/tests/fonts/RpixiTestSans.ttf");
const VARIABLE_FILE: &[u8] =
    include_bytes!("../../../../crates/rpixi-text/tests/fonts/RpixiTestVariable.ttf");

/// Loads a font through the assets, as upstream does. The file is one of ours, because the pictures of these scenes are
/// in the repository and may not show anything that belongs to PixiJS.
async fn load_font(
    stage: &mut RpixiStage,
    family: &str,
    file: &[u8],
    weights: &[&str],
) -> Result<(), SceneError> {
    let mut url = "data:font/ttf,".to_owned();
    for byte in file {
        write!(url, "%{byte:02x}").map_err(failed)?;
    }
    let data = AssetData::new()
        .with("family", family)
        .with("weights", weights.to_vec());
    let _: Rc<FontAsset> = stage
        .load(UnresolvedAsset::new(url).with_data(data))
        .await?;
    Ok(())
}

async fn load_variable(stage: &mut RpixiStage) -> Result<(), SceneError> {
    load_font(stage, LOADED, VARIABLE_FILE, &["normal"]).await
}

async fn load_sans(stage: &mut RpixiStage) -> Result<(), SceneError> {
    load_font(stage, LOADED_SANS, SANS_FILE, &["normal"]).await
}

/// Adds the fonts of the tests of `rpixi-text`, including those with Chinese and a few emoji.
fn add_test_fonts(stage: &mut RpixiStage) -> Result<(), SceneError> {
    let files: [&[u8]; 4] = [
        SANS_FILE,
        VARIABLE_FILE,
        include_bytes!("../../../../crates/rpixi-text/tests/fonts/RpixiTestTC.otf"),
        include_bytes!("../../../../crates/rpixi-text/tests/fonts/RpixiTestEmoji.ttf"),
    ];
    for file in files {
        let add = |fonts: &mut rpixi_text::font::FontLibrary| {
            fonts.add(file.to_vec(), &FontDescriptor::default())
        };
        stage.app.context().with_fonts(add).map_err(failed)?;
    }
    Ok(())
}

/// With a CSS color, or a number as in `0xff0000`.
fn filled(color: impl Into<rpixi_core::color::ColorSource>) -> FillStyle {
    let [red, green, blue, alpha] = Color::new(color).unwrap_or_default().to_array();
    FillStyle {
        color: [red, green, blue],
        alpha,
        ..FillStyle::default()
    }
}

fn stroked(color: &str, width: f32) -> Option<StrokeStyle> {
    Some(StrokeStyle {
        fill: filled(color),
        width,
        ..StrokeStyle::default()
    })
}

/// Of a bitmap text, which is white if nothing else is said.
fn style(family: &str, font_size: f32) -> TextStyle {
    TextStyle {
        font_family: vec![family.to_owned()],
        font_size,
        ..BitmapText::default_style()
    }
}

fn colored(family: &str, font_size: f32, color: &str) -> TextStyle {
    TextStyle {
        fill: filled(color),
        ..style(family, font_size)
    }
}

fn bold(font_size: f32) -> TextStyle {
    TextStyle {
        font_weight: 700,
        ..style(SANS, font_size)
    }
}

fn italic(style: TextStyle) -> TextStyle {
    TextStyle {
        font_style: FontStyle::Italic,
        ..style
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

/// Tags that only have a color.
fn tags<const N: usize>(colors: [(&str, &str); N]) -> Option<Rc<[(String, TagStyle)]>> {
    let tag = |(name, color): (&str, &str)| {
        let style = TagStyle {
            fill: Some(filled(color)),
            ..TagStyle::default()
        };
        (name.to_owned(), style)
    };
    Some(colors.map(tag).into())
}

fn install(stage: &mut RpixiStage, name: &str, style: TextStyle) -> Result<(), SceneError> {
    let options = BitmapFontInstallOptions::new(name, style);
    let installed = stage.app.context().install_bitmap_font(&options);
    installed.map(drop).map_err(failed)
}

/// [`RpixiStage::add`] for nodes that are no [`NodeKind`](rpixi_core::interface::NodeKind) of their own.
fn add_view(
    stage: &mut RpixiStage,
    view: impl View,
    position: [f32; 2],
) -> Result<NodeId, SceneError> {
    let root = stage.root;
    let scene = stage.scene();
    let node = scene.create_view(view);
    scene.add_child(root, node)?;
    scene.set_position(node, position)?;
    Ok(node)
}

fn add_bitmap(
    stage: &mut RpixiStage,
    text: &str,
    style: TextStyle,
    position: [f32; 2],
) -> Result<NodeId, SceneError> {
    add_view(stage, BitmapText::new(text, style), position)
}

fn add_anchored(
    stage: &mut RpixiStage,
    text: &str,
    style: TextStyle,
    [x, y]: [f32; 2],
    position: [f32; 2],
) -> Result<NodeId, SceneError> {
    let text = BitmapText::new(text, style).with_anchor(Point::new(x, y));
    add_view(stage, text, position)
}

/// Draws the bounds of a node, which are returned as x, y, width and height.
fn add_frame(
    stage: &mut RpixiStage,
    node: NodeId,
    color: u32,
    width: f32,
) -> Result<[f32; 4], SceneError> {
    let bounds = stage.scene().global_bounds(node)?;
    let area = [
        bounds.left(),
        bounds.top(),
        bounds.right() - bounds.left(),
        bounds.bottom() - bounds.top(),
    ];
    let frame = Graphics::new();
    let stroke = StrokeStyle {
        fill: filled(color),
        width,
        ..StrokeStyle::default()
    };
    frame
        .rect(area[0], area[1], area[2], area[3])
        .stroke(stroke);
    stage.add(frame)?;
    Ok(area)
}

//! M4: text.
//!
//! The scenes with pictures of their own only use the fonts of the tests of `rpixi-text`, and colors instead of images:
//! nothing that belongs to PixiJS may be in the repository. Those in [`prebuilt`] are compared with upstream and load
//! the same files.

use std::fmt::Write;
use std::rc::Rc;

use rpixi::assets::{AssetData, FontAsset, UnresolvedAsset};
use rpixi_core::color::Color;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeId, StrokeStyle, View};
use rpixi_core::math::Point;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::font::FontDescriptor;
use rpixi_text::style::TextStyle;

use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

mod bitmap;
mod mixed;
mod prebuilt;

pub const SCENES: &[Scene] = &[
    bitmap::INSTALL_FILL,
    bitmap::INSTALL_LAYOUT,
    bitmap::INSTALL_SIZES,
    bitmap::ALIGNMENT,
    bitmap::BASIC,
    bitmap::BOUNDS,
    bitmap::BREAK_ALL,
    bitmap::BREAK_WORD_AT_START,
    bitmap::BREAK_WORD,
    bitmap::DROP_SHADOW_WORD_WRAP,
    bitmap::DROP_SHADOW,
    bitmap::DYNAMIC_DESTROY,
    bitmap::DYNAMIC_UPDATE,
    bitmap::DYNAMIC,
    bitmap::EMOJI,
    bitmap::FILL,
    bitmap::FONT_STYLES,
    bitmap::FONT_WEIGHTS,
    prebuilt::GLYPHLESS_WORD_BREAK,
    bitmap::INSTALL_NUMERIC,
    bitmap::ITALICS_LARGE,
    bitmap::ITALICS,
    bitmap::LETTER_SPACING,
    bitmap::LINE_HEIGHT,
    bitmap::LOAD_TTF,
    prebuilt::NO_BASE_XML,
    prebuilt::NO_BASE,
    bitmap::STROKE_ALPHA,
    bitmap::STROKE_ANCHOR,
    bitmap::STROKE_LINE_JOIN,
    bitmap::STROKE_SHADOW,
    bitmap::WHITE_SPACE,
    bitmap::WORD_WRAP_LONG,
    bitmap::WORD_WRAP,
    bitmap::WRAP,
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
    let position = stage.scene().position(node);
    let bounds = stage.scene().local_bounds(node)?;
    let area = [
        bounds.left() + position.x,
        bounds.top() + position.y,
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

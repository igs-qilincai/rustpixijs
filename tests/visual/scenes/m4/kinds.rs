//! The same text as one node or as a node for each character, drawn with either kind of font.

use rpixi_core::interface::NodeId;
use rpixi_core::math::Point;
use rpixi_core::scene::Scene as Nodes;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::split_text::{Split, SplitBitmapText, SplitOptions, SplitPart, SplitText};
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;

use super::{add_test_fonts, failed, load_variable};
use crate::engine::SceneError;
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bitmap,
    Text,
    Split,
    SplitBitmap,
}

/// A text on the stage.
pub enum Shown {
    Bitmap(NodeId),
    Text(NodeId),
    Split(SplitText),
    SplitBitmap(SplitBitmapText),
}

/// A scene with each kind of text. Those that upstream has as well are in the list of scenes.
pub struct Kinds {
    pub bitmap: Scene,
    pub text: Scene,
    pub split: Scene,
    pub split_bitmap: Scene,
}

impl Kind {
    /// The color is white for bitmap texts and black for others, as upstream.
    pub fn style(self, family: &str, font_size: f32) -> TextStyle {
        let default = match self {
            Self::Bitmap | Self::SplitBitmap => BitmapText::default_style(),
            Self::Text | Self::Split => TextStyle::default(),
        };
        TextStyle {
            font_family: vec![family.to_owned()],
            font_size,
            ..default
        }
    }

    pub fn show(
        self,
        stage: &mut RpixiStage,
        text: &str,
        style: TextStyle,
        position: [f32; 2],
    ) -> Result<Shown, SceneError> {
        self.show_anchored(stage, text, style, [0.0; 2], position)
    }

    /// The anchor of a text that is cut becomes its pivot.
    pub fn show_anchored(
        self,
        stage: &mut RpixiStage,
        text: &str,
        style: TextStyle,
        [x, y]: [f32; 2],
        position: [f32; 2],
    ) -> Result<Shown, SceneError> {
        let anchor = Point::new(x, y);
        let root = stage.root;
        let scene = stage.scene();
        let text = match self {
            Self::Bitmap | Self::SplitBitmap => {
                scene.create_view(BitmapText::new(text, style).with_anchor(anchor))
            }
            Self::Text | Self::Split => {
                scene.create_view(Text::new(text, style).with_anchor(anchor))
            }
        };
        let shown = match self {
            Self::Bitmap => Shown::Bitmap(text),
            Self::Text => Shown::Text(text),
            Self::Split => Shown::Split(cut(scene, text)?),
            Self::SplitBitmap => Shown::SplitBitmap(cut(scene, text)?),
        };
        scene.add_child(root, shown.node())?;
        scene.set_position(shown.node(), position)?;
        Ok(shown)
    }
}

fn cut<T: SplitPart>(scene: &mut Nodes, text: NodeId) -> Result<Split<T>, SceneError> {
    let split = Split::from_text(scene, text, SplitOptions::default()).map_err(failed)?;
    scene.destroy(text)?;
    Ok(split)
}

impl Shown {
    pub fn node(&self) -> NodeId {
        match self {
            Self::Bitmap(node) | Self::Text(node) => *node,
            Self::Split(split) => split.node(),
            Self::SplitBitmap(split) => split.node(),
        }
    }

    /// None if the text is one node.
    pub fn chars(&self) -> &[NodeId] {
        match self {
            Self::Bitmap(_) | Self::Text(_) => &[],
            Self::Split(split) => split.chars(),
            Self::SplitBitmap(split) => split.chars(),
        }
    }

    pub fn change_style(
        &mut self,
        stage: &mut RpixiStage,
        change: impl FnOnce(&mut TextStyle),
    ) -> Result<(), SceneError> {
        let scene = stage.scene();
        match self {
            Self::Bitmap(node) => {
                if let Some(text) = scene.view_mut::<BitmapText>(*node) {
                    change(text.style_mut());
                }
            }
            Self::Text(node) => {
                if let Some(text) = scene.view_mut::<Text>(*node) {
                    change(text.style_mut());
                }
            }
            Self::Split(split) => split.change_style(scene, change).map_err(failed)?,
            Self::SplitBitmap(split) => split.change_style(scene, change).map_err(failed)?,
        }
        Ok(())
    }

    pub fn set_text(&mut self, stage: &mut RpixiStage, text: &str) -> Result<(), SceneError> {
        let scene = stage.scene();
        match self {
            Self::Bitmap(node) => {
                if let Some(view) = scene.view_mut::<BitmapText>(*node) {
                    view.set_text(text);
                }
            }
            Self::Text(node) => {
                if let Some(view) = scene.view_mut::<Text>(*node) {
                    view.set_text(text);
                }
            }
            Self::Split(split) => split.set_text(scene, text).map_err(failed)?,
            Self::SplitBitmap(split) => split.set_text(scene, text).map_err(failed)?,
        }
        Ok(())
    }
}

/// A text, its style and its position.
pub type Piece = (&'static str, TextStyle, [f32; 2]);

pub async fn load_fonts(stage: &mut RpixiStage) -> Result<(), SceneError> {
    load_variable(stage).await?;
    add_test_fonts(stage)
}

pub async fn show_all(
    stage: &mut RpixiStage,
    kind: Kind,
    pieces: fn(Kind) -> Vec<Piece>,
) -> Result<(), SceneError> {
    load_fonts(stage).await?;
    for (text, style, position) in pieces(kind) {
        kind.show(stage, text, style, position)?;
    }
    Ok(())
}

/// [`Kinds`] of a function that fills the stage, or of a list of texts.
macro_rules! kinds {
    (@one $id:expr, $kind:ident, list $pieces:path, $setup:expr) => {
        Scene::new($id, |cx| Box::pin(show_all(&mut cx.stage, Kind::$kind, $pieces))).setup($setup)
    };
    (@one $id:expr, $kind:ident, build $build:path, $setup:expr) => {
        Scene::new($id, |cx| Box::pin($build(&mut cx.stage, Kind::$kind))).setup($setup)
    };
    ($id:literal, $how:ident $what:path) => {
        kinds!($id, $how $what, Setup::DEFAULT)
    };
    ($id:literal, $how:ident $what:path, $setup:expr) => {
        Kinds {
            bitmap: kinds!(@one concat!("bitmap-", $id), Bitmap, $how $what, $setup),
            text: kinds!(@one concat!("m4-", $id), Text, $how $what, $setup),
            split: kinds!(@one concat!("m4-", $id, "-split"), Split, $how $what, $setup),
            split_bitmap: kinds!(
                @one concat!("m4-bitmap-", $id, "-split"), SplitBitmap, $how $what, $setup
            ),
        }
    };
}
pub(super) use kinds;

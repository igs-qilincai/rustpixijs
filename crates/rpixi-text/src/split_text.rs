// Ported from PixiJS v8.24.0: src/scene/text-split/AbstractSplitText.ts, src/scene/text-split/SplitText.ts,
// src/scene/text-split/SplitBitmapText.ts, and the nodes of src/scene/text/utils/canvasTextSplit.ts and
// src/scene/text-bitmap/utils/bitmapTextSplit.ts
//! Text whose lines, words and characters are nodes of their own, for moving and fading each of them.

use rpixi_core::interface::{NodeId, NodeKind, ResourceError, SceneError, View};
use rpixi_core::math::{Matrix, Point};
use rpixi_core::scene::Scene;

use crate::TextError;
use crate::split::TextSplit;
use crate::style::TextStyle;
#[cfg(feature = "bitmap-text")]
use crate::{bitmap_library::BitmapFontLibrary, bitmap_text::BitmapText};
#[cfg(feature = "text")]
use crate::{font::FontLibrary, text::Text};

/// Text with a [`Text`] for each character.
#[cfg(feature = "text")]
pub type SplitText = Split<Text>;

/// Text with a [`BitmapText`] for each character. Tags in the text do not count.
#[cfg(feature = "bitmap-text")]
pub type SplitBitmapText = Split<BitmapText>;

/// The nodes of a text that was cut into pieces, and what it takes to make them again.
///
/// [`Split::node`] is a container for the lines. The words are children of the lines, and the characters children of the
/// words. Spaces have no node. All of them can be changed like any other node. A new text replaces them; a new style
/// only replaces the lines and words, and puts the characters back to where they belong.
#[derive(Debug)]
pub struct Split<T> {
    node: NodeId,
    text: String,
    style: TextStyle,
    options: SplitOptions,
    chars: Vec<NodeId>,
    words: Vec<NodeId>,
    lines: Vec<NodeId>,
    parts: TextSplit,
    kind: std::marker::PhantomData<T>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitOptions {
    /// Whether a new text or style takes effect at once. Otherwise it waits for [`Split::split`].
    pub auto_split: bool,
    /// The point around which each line turns and grows, as a part of its size.
    pub line_anchor: Point,
    pub word_anchor: Point,
    pub char_anchor: Point,
}

impl Default for SplitOptions {
    fn default() -> Self {
        Self {
            auto_split: true,
            line_anchor: Point::ZERO,
            word_anchor: Point::ZERO,
            char_anchor: Point::ZERO,
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SplitError {
    /// A node is not there, perhaps because it was destroyed with the nodes around it.
    #[error(transparent)]
    Scene(#[from] SceneError),
    /// The library of fonts is not among the resources of the scene.
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error(transparent)]
    Text(#[from] TextError),
}

/// What the characters of a [`Split`] are: [`Text`] or [`BitmapText`].
pub trait SplitPart: View + Sized + sealed::Part {}

mod sealed {
    use super::{SplitError, TextSplit, TextStyle};
    use rpixi_core::interface::NodeId;
    use rpixi_core::math::Point;
    use rpixi_core::scene::Scene;

    pub trait Part {
        /// Whether characters go back to where they belong in every way, and not only horizontally.
        const RESETS: bool;

        fn make(text: &str, style: TextStyle) -> Self;
        fn assign(&mut self, text: &str, style: TextStyle);
        fn parts(&self) -> (&str, &TextStyle, Point);
        /// Cuts the text of a node whose bounds are known.
        fn cut(scene: &Scene, node: NodeId, parts: &mut TextSplit) -> Result<(), SplitError>;
    }
}

#[cfg(feature = "text")]
impl SplitPart for Text {}

#[cfg(feature = "text")]
impl sealed::Part for Text {
    const RESETS: bool = true;

    fn make(text: &str, style: TextStyle) -> Self {
        Self::new(text, style)
    }

    fn assign(&mut self, text: &str, style: TextStyle) {
        self.set_text(text);
        self.set_style(style);
    }

    fn parts(&self) -> (&str, &TextStyle, Point) {
        (self.text(), self.style(), self.anchor())
    }

    fn cut(scene: &Scene, node: NodeId, parts: &mut TextSplit) -> Result<(), SplitError> {
        let mut fonts = scene.resources.get_mut::<FontLibrary>()?;
        let text = scene.view::<Self>(node);
        let text = text.ok_or(SceneError::UnknownNode(node))?;
        Ok(parts.update(&mut fonts, text.layout())?)
    }
}

#[cfg(feature = "bitmap-text")]
impl SplitPart for BitmapText {}

#[cfg(feature = "bitmap-text")]
impl sealed::Part for BitmapText {
    const RESETS: bool = false;

    fn make(text: &str, style: TextStyle) -> Self {
        Self::new(text, style)
    }

    fn assign(&mut self, text: &str, style: TextStyle) {
        self.set_text(text);
        self.set_style(style);
    }

    fn parts(&self) -> (&str, &TextStyle, Point) {
        (self.text(), self.style(), self.anchor())
    }

    fn cut(scene: &Scene, node: NodeId, parts: &mut TextSplit) -> Result<(), SplitError> {
        let library = scene.resources.get::<BitmapFontLibrary>()?;
        let text = scene.view::<Self>(node);
        let text = text.ok_or(SceneError::UnknownNode(node))?;
        let Some(font) = text.font().and_then(|id| library.get(id)) else {
            let family = text.style().font_family.join(",");
            return Err(TextError::UnknownBitmapFont(family).into());
        };
        parts.update_bitmap(font.face(), text.layout(), text.style());
        Ok(())
    }
}

impl<T: SplitPart> Split<T> {
    /// Makes the nodes. Add [`Split::node`] to the scene to show them.
    pub fn new(
        scene: &mut Scene,
        text: impl Into<String>,
        style: TextStyle,
        options: SplitOptions,
    ) -> Result<Self, SplitError> {
        let mut new = Self {
            node: scene.create(NodeKind::Container),
            text: text.into(),
            style,
            options,
            chars: Vec::new(),
            words: Vec::new(),
            lines: Vec::new(),
            parts: TextSplit::default(),
            kind: std::marker::PhantomData,
        };
        if options.auto_split
            && let Err(error) = new.split(scene)
        {
            new.destroy(scene);
            return Err(error);
        }
        Ok(new)
    }

    /// Takes text, style and anchor of another text, which stays as it is. Its anchor becomes the pivot.
    pub fn from_text(
        scene: &mut Scene,
        source: NodeId,
        options: SplitOptions,
    ) -> Result<Self, SplitError> {
        let view = scene.view::<T>(source);
        let (text, style, anchor) = view.ok_or(SceneError::UnknownNode(source))?.parts();
        let (text, style) = (text.to_owned(), style.clone());
        let new = Self::new(scene, text, style, options)?;
        if anchor != Point::ZERO {
            let size = scene.size(new.node)?;
            scene.set_pivot(new.node, [size.x * anchor.x, size.y * anchor.y])?;
        }
        Ok(new)
    }

    pub const fn node(&self) -> NodeId {
        self.node
    }

    /// In the order of the text.
    pub fn chars(&self) -> &[NodeId] {
        &self.chars
    }

    pub fn words(&self) -> &[NodeId] {
        &self.words
    }

    pub fn lines(&self) -> &[NodeId] {
        &self.lines
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub const fn style(&self) -> &TextStyle {
        &self.style
    }

    pub const fn options(&self) -> &SplitOptions {
        &self.options
    }

    /// Replaces all nodes but [`Split::node`].
    pub fn set_text(
        &mut self,
        scene: &mut Scene,
        text: impl Into<String>,
    ) -> Result<(), SplitError> {
        self.text = text.into();
        self.clear(scene, false);
        self.changed(scene)
    }

    /// Replaces the lines and words. The characters stay, unless there are fewer of them now.
    pub fn set_style(&mut self, scene: &mut Scene, style: TextStyle) -> Result<(), SplitError> {
        self.style = style;
        self.clear(scene, true);
        self.changed(scene)
    }

    /// [`Split::set_style`] for a part of the style.
    pub fn change_style(
        &mut self,
        scene: &mut Scene,
        change: impl FnOnce(&mut TextStyle),
    ) -> Result<(), SplitError> {
        let mut style = self.style.clone();
        change(&mut style);
        self.set_style(scene, style)
    }

    pub fn set_line_anchor(&mut self, scene: &mut Scene, anchor: Point) -> Result<(), SplitError> {
        self.options.line_anchor = anchor;
        set_origins(scene, &self.lines, anchor)
    }

    pub fn set_word_anchor(&mut self, scene: &mut Scene, anchor: Point) -> Result<(), SplitError> {
        self.options.word_anchor = anchor;
        set_origins(scene, &self.words, anchor)
    }

    pub fn set_char_anchor(&mut self, scene: &mut Scene, anchor: Point) -> Result<(), SplitError> {
        self.options.char_anchor = anchor;
        set_origins(scene, &self.chars, anchor)
    }

    /// Takes effect with the next change.
    pub const fn set_auto_split(&mut self, auto_split: bool) {
        self.options.auto_split = auto_split;
    }

    /// Cuts the text into pieces again, for example after another font was loaded.
    pub fn split(&mut self, scene: &mut Scene) -> Result<(), SplitError> {
        // Makes the layout, and loads the letters of bitmap fonts.
        let whole = scene.create_view(T::make(&self.text, self.style.clone()));
        let cut = scene
            .local_bounds(whole)
            .map_err(SplitError::from)
            .and_then(|_| T::cut(scene, whole, &mut self.parts));
        scene.destroy(whole)?;
        cut?;

        self.clear(scene, true);
        let mut old = std::mem::take(&mut self.chars).into_iter();
        let made = self.make_nodes(scene, &mut old);
        for char in old {
            // Somebody else may have destroyed it already.
            _ = scene.destroy(char);
        }
        made?;
        set_origins(scene, &self.chars, self.options.char_anchor)?;
        set_origins(scene, &self.words, self.options.word_anchor)?;
        set_origins(scene, &self.lines, self.options.line_anchor)
    }

    fn make_nodes(
        &mut self,
        scene: &mut Scene,
        old: &mut impl Iterator<Item = NodeId>,
    ) -> Result<(), SplitError> {
        for (index, line) in self.parts.lines.iter().enumerate() {
            let line_node = scene.create(NodeKind::Container);
            self.lines.push(line_node);
            scene.add_child(self.node, line_node)?;
            scene.set_label(line_node, format!("line-{index}"))?;
            scene.set_position(line_node, [0.0, line.y])?;
            for word in &self.parts.words[line.words.clone()] {
                let word_node = scene.create(NodeKind::Container);
                self.words.push(word_node);
                scene.add_child(line_node, word_node)?;
                scene.set_label(word_node, "word")?;
                scene.set_position(word_node, [word.x, 0.0])?;
                for char in &self.parts.chars[word.chars.clone()] {
                    let (text, style) = (self.parts.char_text(char), self.parts.char_style(char));
                    let known = old.find(|node| scene.view::<T>(*node).is_some());
                    let node = match known {
                        Some(node) => {
                            if let Some(view) = scene.view_mut::<T>(node) {
                                view.assign(text, style);
                            }
                            scene.set_origin(node, Point::ZERO)?;
                            if T::RESETS {
                                scene.set_transform(node, Matrix::IDENTITY)?;
                            }
                            node
                        }
                        None => scene.create_view(T::make(text, style)),
                    };
                    self.chars.push(node);
                    scene.add_child(word_node, node)?;
                    let y = scene.position(node).y;
                    scene.set_position(node, [char.x, y])?;
                }
            }
        }
        Ok(())
    }

    /// Destroys all nodes.
    pub fn destroy(mut self, scene: &mut Scene) {
        self.clear(scene, false);
        // Somebody else may have destroyed it already.
        _ = scene.destroy(self.node);
    }

    fn changed(&mut self, scene: &mut Scene) -> Result<(), SplitError> {
        if self.options.auto_split {
            self.split(scene)
        } else {
            Ok(())
        }
    }

    fn clear(&mut self, scene: &mut Scene, keeps_chars: bool) {
        if !keeps_chars {
            for node in self.chars.drain(..) {
                _ = scene.destroy(node);
            }
        }
        // Children that somebody added stay without a parent, as in PixiJS.
        for node in self.words.drain(..).chain(self.lines.drain(..)) {
            _ = scene.destroy_keeping_children(node);
        }
    }
}

fn set_origins(scene: &mut Scene, nodes: &[NodeId], anchor: Point) -> Result<(), SplitError> {
    for node in nodes {
        let bounds = scene.local_bounds(*node)?;
        if bounds.right() < bounds.left() {
            // Nothing is in it.
            continue;
        }
        let (width, height) = (
            bounds.right() - bounds.left(),
            bounds.bottom() - bounds.top(),
        );
        let origin = [
            bounds.left() + width * anchor.x,
            bounds.top() + height * anchor.y,
        ];
        scene.set_origin(*node, origin)?;
    }
    Ok(())
}

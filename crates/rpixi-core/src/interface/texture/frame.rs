// The computation of the texture coordinates is ported from PixiJS v8.24.0
// src/rendering/renderers/shared/texture/Texture.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::cell::Cell;
use std::rc::Rc;

use crate::interface::{ChangeNotifier, Observers, TextureId};
use crate::math::{GroupD8, Point};
use crate::shapes::Rectangle;

/// Which part of a source a [`Texture`] shows. Sizes are in logical units, that is pixels divided by the
/// resolution of the source.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextureFrame {
    /// `None` shows the whole source, whatever its size becomes.
    pub frame: Option<Rectangle>,
    /// Size before transparent borders were trimmed. `None` if nothing was trimmed.
    pub orig: Option<Rectangle>,
    /// Where the trimmed part lies in `orig`.
    pub trim: Option<Rectangle>,
    /// How the part is rotated in the source.
    pub rotate: GroupD8,
}

/// Widths of the borders that a nine-slice sprite does not stretch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextureBorders {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Debug)]
struct Inner {
    source: TextureId,
    frame: Cell<TextureFrame>,
    default_anchor: Option<Point>,
    default_borders: Option<TextureBorders>,
    observers: Observers,
}

/// A part of a texture source, such as one image of a spritesheet. Clones share their frame.
#[derive(Clone, Debug)]
pub struct Texture(Rc<Inner>);

impl Texture {
    pub fn new(source: TextureId, frame: TextureFrame) -> Self {
        Self::with_defaults(source, frame, None, None)
    }

    /// Also sets the anchor and the borders that sprites take over when they get the texture.
    pub fn with_defaults(
        source: TextureId,
        frame: TextureFrame,
        default_anchor: Option<Point>,
        default_borders: Option<TextureBorders>,
    ) -> Self {
        Self(Rc::new(Inner {
            source,
            frame: Cell::new(frame),
            default_anchor,
            default_borders,
            observers: Observers::default(),
        }))
    }

    pub fn source(&self) -> TextureId {
        self.0.source
    }

    pub fn frame(&self) -> TextureFrame {
        self.0.frame.get()
    }

    /// Changes the frame for everyone who uses the texture. Only views that observe it notice.
    pub fn set_frame(&self, frame: TextureFrame) {
        self.0.frame.set(frame);
        self.0.observers.notify();
    }

    pub fn default_anchor(&self) -> Option<Point> {
        self.0.default_anchor
    }

    pub fn default_borders(&self) -> Option<TextureBorders> {
        self.0.default_borders
    }

    pub fn observe(&self, notifier: &ChangeNotifier) {
        self.0.observers.subscribe(notifier);
    }

    pub fn stop_observing(&self, notifier: &ChangeNotifier) {
        self.0.observers.unsubscribe(notifier);
    }

    pub fn same_as(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl From<TextureId> for Texture {
    fn from(source: TextureId) -> Self {
        Self::new(source, TextureFrame::default())
    }
}

/// A [`TextureFrame`] applied to the current size of its source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureLayout {
    /// Texture coordinates of the top left, top right, bottom right and bottom left corner.
    pub uvs: [[f32; 2]; 4],
    pub frame: Rectangle,
    pub orig: Rectangle,
    pub trim: Option<Rectangle>,
}

impl TextureLayout {
    pub(super) fn new(texture: &TextureFrame, width: f32, height: f32) -> Self {
        let frame = texture
            .frame
            .unwrap_or(Rectangle::new(0.0, 0.0, width, height));
        let (x, y) = (frame.x / width, frame.y / height);
        let (w, h) = (frame.width / width, frame.height / height);
        let uvs = if texture.rotate == GroupD8::E {
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
        } else {
            let (half_w, half_h) = (w / 2.0, h / 2.0);
            let mut corner = texture.rotate.after(GroupD8::NW);
            std::array::from_fn(|_| {
                let uv = [
                    x + half_w + half_w * f32::from(corner.u_x()),
                    y + half_h + half_h * f32::from(corner.u_y()),
                ];
                corner = corner.after(GroupD8::S);
                uv
            })
        };
        Self {
            uvs,
            frame,
            orig: texture.orig.unwrap_or(frame),
            trim: texture.trim,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn texture_coordinates_follow_the_frame_and_its_rotation() {
        let mut frame = TextureFrame::default();
        let whole = TextureLayout::new(&frame, 20.0, 10.0);
        assert_eq!(whole.uvs, [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        assert_eq!(whole.orig, Rectangle::new(0.0, 0.0, 20.0, 10.0));

        frame.frame = Some(Rectangle::new(5.0, 0.0, 10.0, 5.0));
        let part = TextureLayout::new(&frame, 20.0, 10.0);
        assert_eq!(
            part.uvs,
            [[0.25, 0.0], [0.75, 0.0], [0.75, 0.5], [0.25, 0.5]]
        );

        // Spritesheets store rotated images turned by 90 degrees clockwise and mark them with `S`.
        frame.rotate = GroupD8::S;
        let rotated = TextureLayout::new(&frame, 20.0, 10.0);
        assert_eq!(
            rotated.uvs,
            [[0.75, 0.0], [0.75, 0.5], [0.25, 0.5], [0.25, 0.0]]
        );
    }
}

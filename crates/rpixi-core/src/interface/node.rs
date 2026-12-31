use super::View;
use crate::graphics::Graphics;
use crate::scene::{RenderLayer, Sprite};

slotmap::new_key_type! {
    /// Identifies a node of a scene. It stays invalid after the node was deleted.
    pub struct NodeId;
    /// Identifies a texture in a [`TextureLibrary`](super::TextureLibrary).
    pub struct TextureId;
    /// Identifies a render group. Renderers keep their own data under it.
    pub struct RenderGroupId;
}

/// What a node is. Nodes from other crates, such as text and Spine, are `Custom`.
#[non_exhaustive]
pub enum NodeKind {
    /// Only groups its children.
    Container,
    Sprite(Sprite),
    Graphics(Graphics),
    /// Draws nodes that have their parent elsewhere.
    RenderLayer(RenderLayer),
    Custom(Box<dyn View>),
}

impl NodeKind {
    pub fn view(&self) -> Option<&dyn View> {
        match self {
            Self::Container | Self::RenderLayer(_) => None,
            Self::Sprite(sprite) => Some(sprite),
            Self::Graphics(graphics) => Some(graphics),
            Self::Custom(view) => Some(&**view),
        }
    }

    pub fn view_mut(&mut self) -> Option<&mut dyn View> {
        match self {
            Self::Container | Self::RenderLayer(_) => None,
            Self::Sprite(sprite) => Some(sprite),
            Self::Graphics(graphics) => Some(graphics),
            Self::Custom(view) => Some(&mut **view),
        }
    }

    /// Whether the node is meant to have children, see [`View::accepts_children`].
    pub fn accepts_children(&self) -> bool {
        match self {
            Self::Container => true,
            Self::RenderLayer(_) => false,
            _ => self.view().is_some_and(View::accepts_children),
        }
    }

    /// Whether the scene returns an error for children, see [`View::refuses_children`].
    pub fn refuses_children(&self) -> bool {
        match self {
            Self::RenderLayer(_) => true,
            _ => self.view().is_some_and(View::refuses_children),
        }
    }
}

impl From<Sprite> for NodeKind {
    fn from(sprite: Sprite) -> Self {
        Self::Sprite(sprite)
    }
}

impl From<Graphics> for NodeKind {
    fn from(graphics: Graphics) -> Self {
        Self::Graphics(graphics)
    }
}

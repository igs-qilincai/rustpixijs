// Ported from PixiJS v8.24.0 src/prepare/{PrepareSystem,PrepareBase,PrepareQueue}.ts
// (MIT, see THIRD_PARTY_NOTICES.md).

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::{poll_fn, ready};
use std::num::NonZeroUsize;
use std::rc::{Rc, Weak};
use std::task::{Poll, Waker};

use rpixi_core::graphics::GraphicsContext;
use rpixi_core::interface::{LocalFuture, NodeId, NodeKind, Texture, TextureId};
use rpixi_core::objects::animated_sprite::AnimatedSprite;
use rpixi_core::objects::{
    Mesh, MeshPlane, MeshRope, NineSliceSprite, PerspectiveMesh, TilingSprite,
};
use rpixi_core::scene::Scene;
use rpixi_render::prepare::{PrepareError, PrepareItem};

use super::{Animations, Context};

/// What to prepare. A node includes its children, even those currently hidden.
#[derive(Clone, Debug)]
pub enum PrepareSource {
    Node(NodeId),
    Texture(TextureId),
    Graphics(GraphicsContext),
}

impl From<NodeId> for PrepareSource {
    fn from(node: NodeId) -> Self {
        Self::Node(node)
    }
}

impl From<TextureId> for PrepareSource {
    fn from(source: TextureId) -> Self {
        Self::Texture(source)
    }
}

impl From<&Texture> for PrepareSource {
    fn from(texture: &Texture) -> Self {
        Self::Texture(texture.source())
    }
}

impl From<Texture> for PrepareSource {
    fn from(texture: Texture) -> Self {
        (&texture).into()
    }
}

impl From<GraphicsContext> for PrepareSource {
    fn from(context: GraphicsContext) -> Self {
        Self::Graphics(context)
    }
}

impl From<&GraphicsContext> for PrepareSource {
    fn from(context: &GraphicsContext) -> Self {
        Self::Graphics(context.clone())
    }
}

type UploadResult = Result<(), PrepareError>;

#[derive(Default)]
struct Waiter {
    result: Option<UploadResult>,
    waker: Option<Waker>,
}

pub(super) struct Queue {
    items: VecDeque<PrepareItem>,
    // Adding a drawing directly keeps it alive. Adding a node does not.
    drawings: HashMap<usize, GraphicsContext>,
    waiters: Vec<Weak<RefCell<Waiter>>>,
    per_frame: NonZeroUsize,
    dirty: bool,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            items: VecDeque::new(),
            drawings: HashMap::new(),
            waiters: Vec::new(),
            per_frame: NonZeroUsize::new(4).unwrap_or(NonZeroUsize::MIN),
            dirty: false,
        }
    }
}

impl Queue {
    fn dedupe(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let mut sources = HashSet::new();
        let mut drawings = HashSet::new();
        let mut views = HashSet::new();
        self.items.retain(|item| match item {
            PrepareItem::Texture(source) => sources.insert(*source),
            PrepareItem::Graphics(context) => drawings.insert(context.id()),
            PrepareItem::View(node) => views.insert(*node),
        });
    }

    pub(super) fn finish(&mut self, result: UploadResult) {
        self.items.clear();
        self.drawings.clear();
        self.dirty = false;
        for waiter in self.waiters.drain(..).filter_map(|weak| weak.upgrade()) {
            let mut state = waiter.borrow_mut();
            state.result = Some(result.clone());
            let waker = state.waker.take();
            drop(state);
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        self.finish(Err(PrepareError::Cancelled));
    }
}

/// A short borrow of the application's upload queue. See [`Context::prepare`].
pub struct Prepare<'a> {
    scene: &'a Scene,
    animations: &'a Animations,
    queue: &'a mut Queue,
    ended: bool,
}

impl Context<'_> {
    /// Schedule uploads while the next scene is still hidden.
    /// Start the batch with [`Prepare::upload`], then keep ticking the app.
    /// Waiting for the result does not need a borrow of the context.
    pub fn prepare(&mut self) -> Prepare<'_> {
        Prepare {
            scene: self.scene,
            animations: &self.app.animations,
            queue: &mut self.app.prepare,
            ended: self.app.has_ended,
        }
    }

    pub(super) fn prepare_next(&mut self) {
        let queue = &mut self.app.prepare;
        if queue.waiters.is_empty() {
            return;
        }
        if self.app.has_ended {
            queue.finish(Err(PrepareError::Cancelled));
            return;
        }
        queue.dedupe();
        for _ in 0..queue.per_frame.get() {
            let Some(item) = self.app.prepare.items.pop_front() else {
                break;
            };
            if let Err(error) = self.upload_item(&item) {
                self.app.prepare.finish(Err(error));
                return;
            }
            if let PrepareItem::Graphics(context) = item {
                self.app.prepare.drawings.remove(&context.id());
            }
        }
        if self.app.prepare.items.is_empty() {
            self.app.prepare.finish(Ok(()));
        }
    }

    fn upload_item(&mut self, item: &PrepareItem) -> UploadResult {
        if let PrepareItem::Texture(id) = *item
            && let Some(renderer) = self.app.wgpu()
        {
            if !self.scene.textures.contains(id) {
                return Ok(());
            }
            // A source can also belong to a custom shader. Uploading it
            // requires neither a 2D view nor a filterable sample type.
            let texture = renderer.texture(&self.scene.textures, id);
            renderer.gpu().check_errors()?;
            return texture.map(|_| ()).ok_or(PrepareError::Texture(id));
        }
        let renderer = self.app.renderer();
        let resolution = renderer.resolution();
        item.upload(renderer, self.scene, resolution)
    }
}

// A custom shader supplies its own resources, even when the mesh also has a texture.
fn mesh_texture(view: &dyn Any) -> Option<&Texture> {
    let mesh = view
        .downcast_ref::<Mesh>()
        .or_else(|| view.downcast_ref::<MeshPlane>().map(|plane| &plane.mesh))
        .or_else(|| view.downcast_ref::<MeshRope>().map(|rope| &rope.mesh))
        .or_else(|| {
            view.downcast_ref::<PerspectiveMesh>()
                .map(|plane| &plane.mesh)
        })
        .filter(|mesh| mesh.shader.is_none())?;
    mesh.texture.as_ref()
}

impl Prepare<'_> {
    /// Adds a source without uploading anything. A sprite registered with
    /// [`Animations`] includes every frame, even when it is paused.
    pub fn add(&mut self, source: impl Into<PrepareSource>) -> &mut Self {
        match source.into() {
            PrepareSource::Texture(source) => self.push(PrepareItem::Texture(source)),
            PrepareSource::Graphics(context) => {
                let weak = context.downgrade();
                self.queue.drawings.insert(weak.id(), context);
                self.push(PrepareItem::Graphics(weak));
            }
            PrepareSource::Node(root) => {
                let mut pending = vec![root];
                while let Some(node) = pending.pop() {
                    self.add_node(node);
                    pending.extend(self.scene.children(node).iter().rev().copied());
                }
            }
        }
        self
    }

    /// For an animation managed outside of the application. Adds the frame
    /// sources in playback order, without changing the current frame.
    pub fn add_animation(&mut self, sprite: &AnimatedSprite) -> &mut Self {
        for texture in sprite.textures() {
            self.push(PrepareItem::Texture(texture.source()));
        }
        self
    }

    fn push(&mut self, item: PrepareItem) {
        self.queue.items.push_back(item);
        self.queue.dirty = true;
    }

    fn add_node(&mut self, node: NodeId) {
        let texture = match self.scene.kind(node) {
            Some(NodeKind::Sprite(sprite)) => {
                if let Some(animation) = self.animations.for_prepare(node) {
                    self.add_animation(animation);
                    return;
                }
                sprite.texture()
            }
            Some(NodeKind::Graphics(graphics)) => {
                self.push(PrepareItem::Graphics(graphics.context().downgrade()));
                return;
            }
            Some(NodeKind::Custom(view)) => {
                let view: &dyn Any = view.as_ref();
                if let Some(tiles) = view.downcast_ref::<TilingSprite>() {
                    tiles.texture()
                } else if let Some(slice) = view.downcast_ref::<NineSliceSprite>() {
                    Some(&slice.texture)
                } else if let Some(texture) = mesh_texture(view) {
                    Some(texture)
                } else {
                    self.push(PrepareItem::View(node));
                    return;
                }
            }
            _ => return,
        };
        if let Some(texture) = texture {
            self.push(PrepareItem::Texture(texture.source()));
        }
    }

    /// Pending items, in upload order.
    pub fn queue(&self) -> &VecDeque<PrepareItem> {
        &self.queue.items
    }

    /// Keeps the first occurrence of each source, drawing and view.
    pub fn dedupe(&mut self) {
        self.queue.dedupe();
    }

    /// The maximum number of items per tick, four by default.
    pub const fn uploads_per_frame(&self) -> NonZeroUsize {
        self.queue.per_frame
    }

    pub const fn set_uploads_per_frame(&mut self, limit: NonZeroUsize) {
        self.queue.per_frame = limit;
    }

    /// Cancels pending work and wakes everyone waiting for it.
    pub fn cancel(&mut self) {
        self.queue.finish(Err(PrepareError::Cancelled));
    }

    /// Starts the queue and resolves when it empties. Items added before
    /// then join the same batch. The first error stops the batch and reaches
    /// all waiters. Dropping a future does not cancel the upload.
    ///
    /// Work advances when the application's ticker runs. Do not await this
    /// inside [`App::settled`](super::App::settled), which pauses the ticker.
    pub fn upload(&mut self) -> LocalFuture<'static, Result<(), PrepareError>> {
        if self.ended {
            self.cancel();
            return Box::pin(ready(Err(PrepareError::Cancelled)));
        }
        if self.queue.items.is_empty() {
            return Box::pin(ready(Ok(())));
        }
        self.dedupe();
        let waiter = Rc::new(RefCell::new(Waiter::default()));
        self.queue.waiters.push(Rc::downgrade(&waiter));
        Box::pin(poll_fn(move |cx| {
            let mut state = waiter.borrow_mut();
            if let Some(result) = state.result.take() {
                return Poll::Ready(result);
            }
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        }))
    }
}

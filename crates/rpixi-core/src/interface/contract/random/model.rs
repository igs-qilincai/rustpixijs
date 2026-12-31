//! What the scene should contain, and random changes of both.

use std::rc::Rc;

use super::collage::{Calls, Collage, Ids, Piece, Plan, SharedIds};
use crate::interface::contract::views::Ruler;
use crate::interface::testing::RecordingRenderer;
use crate::interface::{
    BlendMode, CacheOptions, Effects, Filter, FilterProgram, Mask, MaskMethod, NodeId, NodeKind,
    Payload, PipeId, Placement, Renderer, SceneError, Texture, TextureDescriptor, TextureFrame,
    TextureRegion,
};
use crate::math::{Matrix, Point};
use crate::scene::{Scene, Sprite};
use crate::shapes::Rectangle;

/// A xorshift generator. The same seed gives the same changes on every platform.
pub struct Rng(u64);

impl Rng {
    pub const fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let value = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32;
        (value % limit as u64) as usize
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len())]
    }

    fn position(&mut self) -> f32 {
        self.below(9) as f32 - 4.0
    }
}

#[derive(Clone, Debug)]
enum Kind {
    Container,
    Sprite { image: usize, anchor: f32 },
    Collage { plan: Plan, calls: Rc<Calls> },
}

#[derive(Clone, Copy, Debug)]
struct FilterModel {
    padding: f32,
    enabled: bool,
    follow: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct NodeModel {
    kind: Kind,
    parent: Option<usize>,
    children: Vec<usize>,
    transform: Matrix,
    alpha: f32,
    tint: [u8; 3],
    blend: BlendMode,
    visible: bool,
    round_pixels: bool,
    /// The node, and everything else about the mask.
    mask: Option<(usize, bool, Option<MaskMethod>)>,
    color_mask: Option<[bool; 4]>,
    filters: Vec<FilterModel>,
    filter_area: Option<Rectangle>,
    pub group: bool,
    pub cache: Option<CacheOptions>,
}

impl NodeModel {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            parent: None,
            children: Vec::new(),
            transform: Matrix::IDENTITY,
            alpha: 1.0,
            tint: [255; 3],
            blend: BlendMode::Inherit,
            visible: true,
            round_pixels: false,
            mask: None,
            color_mask: None,
            filters: Vec::new(),
            filter_area: None,
            group: false,
            cache: None,
        }
    }

    /// The view, or an empty container.
    fn build(&self, ids: &SharedIds) -> NodeKind {
        match &self.kind {
            Kind::Container => NodeKind::Container,
            Kind::Sprite { image, anchor } => {
                let mut sprite = Sprite::new(ids.borrow().images[*image].clone());
                sprite.set_anchor(Point::new(*anchor, 0.0));
                sprite.into()
            }
            Kind::Collage { plan, calls } => {
                NodeKind::Custom(Box::new(Collage::new(plan.clone(), ids, calls)))
            }
        }
    }

    fn mask(&self, ids: &Ids) -> Option<Mask> {
        self.mask.map(|(node, inverse, method)| Mask {
            inverse,
            method,
            ..Mask::new(ids.nodes[node])
        })
    }

    fn effects(&self, ids: &Ids) -> Effects {
        let filters = self.filters.iter().map(|model| {
            let program = FilterProgram::Pipe {
                pipe: PipeId("filter"),
                parameters: Payload::new(()),
            };
            Filter {
                padding: model.padding,
                enabled: model.enabled,
                follow: model.follow.map(|node| ids.nodes[node]),
                ..Filter::new(program)
            }
        });
        Effects {
            mask: None,
            color_mask: self.color_mask,
            filters: Some(filters.collect()),
            filter_area: self.filter_area,
        }
    }
}

struct TextureModel {
    descriptor: TextureDescriptor,
    pixels: Vec<u8>,
    exists: bool,
}

struct ImageModel {
    texture: usize,
    frame: TextureFrame,
}

pub struct Model {
    /// `None` was deleted.
    pub nodes: Vec<Option<NodeModel>>,
    textures: Vec<TextureModel>,
    images: Vec<ImageModel>,
    ruler: f32,
    /// Counts from the next frame on.
    next_ruler: Option<f32>,
    /// Of all collages that ever existed.
    calls: Vec<(usize, Rc<Calls>)>,
}

impl Model {
    /// A root and some textures.
    pub fn new() -> Self {
        let textures = (1..4).map(|width| TextureModel {
            descriptor: TextureDescriptor::new(width, 2),
            pixels: vec![width as u8; width as usize * 8],
            exists: true,
        });
        let images = (0..6).map(|index| ImageModel {
            texture: index / 2,
            frame: TextureFrame::default(),
        });
        Self {
            nodes: vec![Some(NodeModel::new(Kind::Container))],
            textures: textures.collect(),
            images: images.collect(),
            ruler: 1.0,
            next_ruler: None,
            calls: Vec::new(),
        }
    }

    pub fn node(&self, index: usize) -> &NodeModel {
        self.nodes[index].as_ref().unwrap()
    }

    fn node_mut(&mut self, index: usize) -> &mut NodeModel {
        self.nodes[index].as_mut().unwrap()
    }

    pub fn existing(&self) -> Vec<usize> {
        let nodes = self.nodes.iter().enumerate();
        nodes
            .filter_map(|(index, node)| node.as_ref().map(|_| index))
            .collect()
    }

    /// Whether drawing `whole` also draws `part`, as a part of it or as a mask.
    fn contains(&self, whole: usize, part: usize) -> bool {
        let mut seen = vec![false; self.nodes.len()];
        let mut stack = vec![whole];
        while let Some(index) = stack.pop() {
            if index == part {
                return true;
            }
            if let Some(node) = &self.nodes[index]
                && !std::mem::replace(&mut seen[index], true)
            {
                stack.extend(&node.children);
                stack.extend(node.mask.map(|(mask, ..)| mask));
            }
        }
        false
    }

    fn unlink(&mut self, index: usize) {
        if let Some(parent) = self.node_mut(index).parent.take() {
            let children = &mut self.node_mut(parent).children;
            children.retain(|child| *child != index);
        }
    }

    fn delete(&mut self, index: usize) {
        if let Some(node) = self.nodes[index].take() {
            for child in node.children {
                self.delete(child);
            }
        }
    }

    /// Makes a scene from nothing that shows the same.
    pub fn build(&self) -> (Scene, SharedIds) {
        let mut scene = Scene::new();
        let ids = SharedIds::default();
        for model in &self.textures {
            let (descriptor, pixels) = (model.descriptor.clone(), model.pixels.clone());
            let id = scene.textures.create(descriptor, pixels).unwrap();
            if !model.exists {
                scene.textures.destroy(id);
            }
            ids.borrow_mut().textures.push(id);
        }
        for image in &self.images {
            let mut ids = ids.borrow_mut();
            let texture = Texture::new(ids.textures[image.texture], image.frame);
            ids.images.push(texture);
        }
        scene
            .resources
            .insert(Ruler::new(&Default::default(), self.ruler));
        for node in &self.nodes {
            let kind = node.as_ref().map(|node| node.build(&ids));
            let id = kind.map_or_else(NodeId::default, |kind| scene.create(kind));
            ids.borrow_mut().nodes.push(id);
        }
        {
            let ids = ids.borrow();
            let nodes = ids.nodes.iter().zip(&self.nodes);
            for (&id, node) in nodes.filter_map(|(id, node)| Some((id, node.as_ref()?))) {
                node.apply(&mut scene, id, &ids).unwrap();
            }
        }
        (scene, ids)
    }

    /// Forgets the calls of the last frame.
    pub fn begin_frame(&self) {
        for (_, calls) in &self.calls {
            calls.prepare.set(0);
            calls.validate.set(0);
        }
    }

    /// Call after a frame. `queried` allows views to run more than once.
    pub fn check_calls(&mut self, queried: bool) -> Result<(), String> {
        self.ruler = self.next_ruler.take().unwrap_or(self.ruler);
        for (index, calls) in &self.calls {
            if !queried && calls.prepare.get().max(calls.validate.get()) > 1 {
                return Err(format!("node {index} ran twice: {calls:?}"));
            }
            if self.nodes[*index].is_none() && calls.in_use.get() {
                return Err(format!("node {index} does not know that it was deleted"));
            }
        }
        Ok(())
    }
}

impl NodeModel {
    fn apply(&self, scene: &mut Scene, id: NodeId, ids: &Ids) -> Result<(), SceneError> {
        for child in &self.children {
            scene.add_child(id, ids.nodes[*child])?;
        }
        scene.set_transform(id, self.transform)?;
        scene.set_alpha(id, self.alpha)?;
        scene.set_tint(id, self.tint)?;
        scene.set_blend(id, self.blend)?;
        scene.set_visible(id, self.visible)?;
        scene.set_round_pixels(id, self.round_pixels)?;
        scene.set_effects(id, self.effects(ids))?;
        if self.mask(ids).is_some_and(|mask| scene.contains(mask.node)) {
            scene.set_mask(id, self.mask(ids))?;
        }
        scene.set_render_group(id, self.group)?;
        if self.cache.is_some() {
            scene.set_cache(id, self.cache)?;
        }
        Ok(())
    }
}

/// Changes a scene and the model of it in the same way.
pub struct Changer {
    pub rng: Rng,
    pub model: Model,
    pub ids: SharedIds,
    /// Whether something has run views outside of the frame.
    pub queried: bool,
    /// What was done, for the message of a failure.
    pub trace: Vec<String>,
    uploader: RecordingRenderer,
}

const BLENDS: [BlendMode; 4] = [
    BlendMode::Inherit,
    BlendMode::Inherit,
    BlendMode::Add,
    BlendMode::Normal,
];
const ALPHAS: [f32; 4] = [1.0, 1.0, 0.5, 0.0];

impl Changer {
    pub fn new(rng: Rng, model: Model, ids: SharedIds) -> Self {
        Self {
            rng,
            model,
            ids,
            queried: false,
            trace: Vec::new(),
            uploader: RecordingRenderer::new(),
        }
    }

    pub fn id(&self, index: usize) -> NodeId {
        self.ids.borrow().nodes[index]
    }

    pub fn change(&mut self, scene: &mut Scene) {
        let existing = self.model.existing();
        let index = self.rng.pick(&existing);
        let other = self.rng.pick(&existing);
        let action = self.rng.below(50);
        let what = match action {
            0..6 => self.create(scene, index),
            6..11 => self.reparent(scene, index, other),
            11 => self.detach(scene, index),
            12..14 => self.destroy(scene, index),
            14..26 => self.set_property(scene, index).unwrap(),
            26..29 => self.set_mask(scene, index, other),
            29..31 => self.set_effects(scene, index, other),
            31..33 => self.set_group(scene, index).unwrap(),
            33..40 => self.change_view(scene, index, other),
            40..44 => self.change_texture(scene),
            44 => self.change_image(),
            45..47 => self.change_ruler(scene),
            47..49 => self.query(scene, index),
            _ => self.preload(scene, index),
        };
        self.trace.push(format!("{what} {index} {other}"));
    }

    fn create(&mut self, scene: &mut Scene, parent: usize) -> &'static str {
        let index = self.model.nodes.len();
        let kind = match self.rng.below(3) {
            0 => Kind::Container,
            1 => Kind::Sprite {
                image: self.rng.below(self.model.images.len()),
                anchor: self.rng.pick(&[0.0, 0.5, 1.0]),
            },
            _ => {
                let calls = Rc::new(Calls::default());
                self.model.calls.push((index, Rc::clone(&calls)));
                let mut plan = Plan::default();
                for key in 0..self.rng.below(4) {
                    plan.pieces.push(self.piece(key as u64));
                }
                for _ in 0..self.rng.below(4) {
                    self.toggle_read(&mut plan);
                }
                Kind::Collage { plan, calls }
            }
        };
        let node = NodeModel::new(kind);
        let id = scene.create(node.build(&self.ids));
        self.ids.borrow_mut().nodes.push(id);
        self.model.nodes.push(Some(node));
        // Some stay without a parent and can be masks.
        if self.rng.chance(95) {
            self.reparent(scene, index, parent);
        }
        "create"
    }

    fn reparent(&mut self, scene: &mut Scene, index: usize, parent: usize) -> &'static str {
        let result = scene.add_child(self.id(parent), self.id(index));
        if matches!(self.model.node(parent).kind, Kind::Sprite { .. }) {
            let parent = self.id(parent);
            assert_eq!(result, Err(SceneError::NoChildrenAllowed(parent)));
            return "refused parent";
        }
        if self.model.contains(index, parent) {
            assert_eq!(result, Err(SceneError::Cycle(self.id(index))));
            return "refused loop";
        }
        assert_eq!(result, Ok(()));
        self.model.unlink(index);
        self.model.node_mut(index).parent = Some(parent);
        self.model.node_mut(parent).children.push(index);
        "parent"
    }

    fn detach(&mut self, scene: &mut Scene, index: usize) -> &'static str {
        scene.detach(self.id(index)).unwrap();
        self.model.unlink(index);
        "detach"
    }

    fn destroy(&mut self, scene: &mut Scene, index: usize) -> &'static str {
        // At least one node has to stay.
        let mut around = Some(0);
        while let Some(node) = around {
            if node == index {
                return "nothing";
            }
            around = self.model.node(node).parent;
        }
        scene.destroy(self.id(index)).unwrap();
        self.model.unlink(index);
        self.model.delete(index);
        "destroy"
    }

    fn set_property(
        &mut self,
        scene: &mut Scene,
        index: usize,
    ) -> Result<&'static str, SceneError> {
        let id = self.id(index);
        let (rng, node) = (&mut self.rng, self.model.node_mut(index));
        match rng.below(12) {
            0..5 => {
                let scale = rng.pick(&[1.0, 1.0, 1.0, 2.0]);
                node.transform = Matrix::new(scale, 0.0, 0.0, 1.0, rng.position(), rng.position());
                scene.set_transform(id, node.transform)?;
                return Ok("transform");
            }
            5 | 6 => {
                node.alpha = rng.pick(&ALPHAS);
                scene.set_alpha(id, node.alpha)?;
            }
            7 => {
                node.tint = [255, rng.pick(&[0, 100, 254]), 200];
                scene.set_tint(id, node.tint)?;
            }
            8 | 9 => {
                node.blend = rng.pick(&BLENDS);
                scene.set_blend(id, node.blend)?;
            }
            10 => {
                node.visible = rng.chance(60);
                scene.set_visible(id, node.visible)?;
            }
            _ => {
                node.round_pixels = rng.chance(50);
                scene.set_round_pixels(id, node.round_pixels)?;
            }
        }
        Ok("property")
    }

    fn set_mask(&mut self, scene: &mut Scene, index: usize, mask: usize) -> &'static str {
        let old = self.model.node_mut(index).mask.take();
        if self.rng.chance(40) {
            scene.set_mask(self.id(index), None).unwrap();
            return "no mask";
        }
        let is_loop = self.model.contains(mask, index);
        let methods = [
            None,
            Some(MaskMethod::Alpha),
            Some(MaskMethod::Scissor),
            Some(MaskMethod::Stencil),
        ];
        let method = self.rng.pick(&methods);
        let node = self.model.node_mut(index);
        node.mask = Some((mask, self.rng.chance(30), method));
        let settings = node.mask(&self.ids.borrow());
        let result = scene.set_mask(self.id(index), settings);
        if is_loop {
            self.model.node_mut(index).mask = old;
            assert_eq!(result, Err(SceneError::Cycle(self.id(mask))));
            return "refused mask";
        }
        assert_eq!(result, Ok(()));
        "mask"
    }

    fn set_effects(&mut self, scene: &mut Scene, index: usize, follow: usize) -> &'static str {
        let id = self.id(index);
        let (rng, node) = (&mut self.rng, self.model.node_mut(index));
        node.color_mask = None;
        if rng.chance(30) {
            node.color_mask = Some([true, false, true, rng.chance(50)]);
        }
        node.filters.clear();
        for _ in 0..rng.below(3) {
            node.filters.push(FilterModel {
                padding: rng.below(4) as f32,
                enabled: rng.chance(80),
                follow: rng.chance(50).then_some(follow),
            });
        }
        node.filter_area = None;
        if rng.chance(30) {
            node.filter_area = Some(Rectangle::new(0.0, 0.0, 3.0 + rng.position(), 3.0));
        }
        let effects = node.effects(&self.ids.borrow());
        scene.set_effects(id, effects).unwrap();
        "effects"
    }

    fn set_group(&mut self, scene: &mut Scene, index: usize) -> Result<&'static str, SceneError> {
        let id = self.id(index);
        let (rng, node) = (&mut self.rng, self.model.node_mut(index));
        if rng.chance(50) {
            let group = rng.chance(60);
            scene.set_render_group(id, group)?;
            node.cache = node.cache.filter(|_| group);
            node.group = group;
            return Ok("group");
        }
        node.cache = rng.chance(60).then(CacheOptions::default);
        node.group = node.cache.is_some();
        scene.set_cache(id, node.cache)?;
        Ok("cache")
    }

    fn piece(&mut self, key: u64) -> Piece {
        let rng = &mut self.rng;
        let texture = rng.below(self.model.textures.len());
        Piece {
            key,
            x: rng.position(),
            texture: rng.chance(60).then_some(texture),
            measured: rng.chance(40),
            color: [1.0, rng.pick(&[0.0, 0.5, 1.0]), 1.0, 1.0],
            blend: rng.pick(&BLENDS),
            triangle: rng.chance(30).then(|| rng.below(256) as u8),
        }
    }

    fn toggle_read(&mut self, plan: &mut Plan) {
        let reads = &mut plan.reads;
        let read = match self.rng.below(5) {
            0 => &mut reads.ruler,
            1 => &mut reads.world_transform,
            2 => &mut reads.resolution,
            3 => &mut reads.alpha,
            _ => &mut reads.blend,
        };
        *read = !*read;
    }

    fn change_view(&mut self, scene: &mut Scene, index: usize, other: usize) -> &'static str {
        let id = self.id(index);
        let mut kind = self.model.node(index).kind.clone();
        match &mut kind {
            Kind::Container => return "nothing",
            Kind::Sprite { image, anchor } => {
                *image = self.rng.below(self.model.images.len());
                *anchor = self.rng.pick(&[0.0, 0.5, 1.0]);
                let sprite = scene.view_mut::<Sprite>(id).unwrap();
                sprite.set_texture(self.ids.borrow().images[*image].clone());
                sprite.set_anchor(Point::new(*anchor, 0.0));
            }
            Kind::Collage { plan, .. } => {
                for _ in 0..1 + self.rng.below(3) {
                    self.change_plan(plan, index, other);
                }
                scene.view_mut::<Collage>(id).unwrap().plan = plan.clone();
            }
        }
        self.model.node_mut(index).kind = kind;
        "view"
    }

    fn change_plan(&mut self, plan: &mut Plan, index: usize, other: usize) {
        let key = self.rng.below(20) as u64;
        let new = self.piece(key);
        let is_new = plan.pieces.iter().all(|piece| piece.key != key);
        let count = plan.pieces.len();
        let at = self.rng.below(count.max(1));
        match self.rng.below(12) {
            0 if is_new => plan.pieces.insert(at, new),
            action @ 1..7 if count > 0 => {
                let piece = &mut plan.pieces[at];
                match action {
                    1 => _ = plan.pieces.remove(at),
                    2 => plan.pieces.swap(0, at),
                    3 => piece.blend = new.blend,
                    4 => (piece.texture, piece.measured) = (new.texture, new.measured),
                    5 => piece.triangle = piece.triangle.map(|_| self.rng.below(256) as u8),
                    _ => (piece.x, piece.color) = (new.x, new.color),
                }
            }
            7 => {
                let corners = self.rng.pick(&[0, 0, 3, 4]);
                let mut corner = |_| Point::new(self.rng.position(), self.rng.position());
                plan.mask = (0..corners).map(&mut corner).collect();
            }
            8 => plan.custom = Some(self.rng.below(100) as u32).filter(|data| *data > 30),
            9 => {
                let children = &self.model.node(index).children;
                plan.child = match self.rng.below(10) {
                    0..3 => None,
                    // Not even a child in most cases.
                    3 => Some(other),
                    _ if children.is_empty() => None,
                    _ => Some(self.rng.pick(children)),
                };
            }
            10 => {
                plan.placement = Placement {
                    transform: Matrix::new(1.0, 0.0, 0.0, 1.0, self.rng.position(), 0.0),
                    alpha: self.rng.pick(&ALPHAS),
                    visible: self.rng.chance(80),
                }
            }
            _ => self.toggle_read(plan),
        }
    }

    fn change_texture(&mut self, scene: &mut Scene) -> &'static str {
        let index = self.rng.below(self.model.textures.len());
        let id = self.ids.borrow().textures[index];
        let (rng, model) = (&mut self.rng, &mut self.model.textures[index]);
        let TextureDescriptor { width, height, .. } = model.descriptor;
        if !model.exists {
            if self.model.textures.len() < 6 {
                self.add_texture(scene);
            }
            return "new texture";
        }
        match rng.below(8) {
            0 | 1 => {
                let (width, height) = (1 + rng.below(4) as u32, 1 + rng.below(4) as u32);
                (model.descriptor.width, model.descriptor.height) = (width, height);
                model.pixels = vec![rng.below(256) as u8; (width * height * 4) as usize];
                let pixels = model.pixels.clone();
                scene.textures.replace(id, width, height, pixels).unwrap();
            }
            2..5 => {
                // Sometimes more than the list of changes can hold.
                for _ in 0..rng.pick(&[1, 1, 1, 2, 3, 200]) {
                    let pixel = [rng.below(256) as u8; 4];
                    let region = TextureRegion {
                        x: rng.below(width as usize) as u32,
                        y: rng.below(height as usize) as u32,
                        width: 1,
                        height: 1,
                        ..TextureRegion::default()
                    };
                    scene.textures.write(id, region, &pixel).unwrap();
                    let first = ((region.y * width + region.x) * 4) as usize;
                    model.pixels[first..first + 4].copy_from_slice(&pixel);
                }
            }
            5 => {
                model.descriptor.resolution = rng.pick(&[1.0, 2.0]);
                let resolution = model.descriptor.resolution;
                scene.textures.set_resolution(id, resolution).unwrap();
            }
            6 => scene.textures.unload(id).unwrap(),
            _ if rng.chance(30) => {
                scene.textures.destroy(id);
                model.exists = false;
            }
            _ => {}
        }
        "texture"
    }

    fn add_texture(&mut self, scene: &mut Scene) {
        let model = TextureModel {
            descriptor: TextureDescriptor::new(2, 2),
            pixels: vec![9; 16],
            exists: true,
        };
        let (descriptor, pixels) = (model.descriptor.clone(), model.pixels.clone());
        let id = scene.textures.create(descriptor, pixels).unwrap();
        let mut ids = self.ids.borrow_mut();
        ids.textures.push(id);
        ids.images.push(id.into());
        self.model.images.push(ImageModel {
            texture: self.model.textures.len(),
            frame: TextureFrame::default(),
        });
        self.model.textures.push(model);
    }

    fn change_image(&mut self) -> &'static str {
        let index = self.rng.below(self.model.images.len());
        let mut frame = TextureFrame::default();
        if self.rng.chance(60) {
            let (x, width) = (self.rng.below(2) as f32, 1.0 + self.rng.below(2) as f32);
            frame.frame = Some(Rectangle::new(x, 0.0, width, 1.0));
        }
        if self.rng.chance(30) {
            frame.orig = Some(Rectangle::new(0.0, 0.0, 6.0, 6.0));
            frame.trim = Some(Rectangle::new(1.0, 2.0, 3.0, 3.0));
        }
        self.model.images[index].frame = frame;
        self.ids.borrow().images[index].set_frame(frame);
        "image"
    }

    fn change_ruler(&mut self, scene: &mut Scene) -> &'static str {
        let width = 1.0 + self.rng.below(4) as f32;
        match self.rng.below(3) {
            0 => {
                let mut ruler = scene.resources.get_mut::<Ruler>().unwrap();
                ruler.width = width;
                ruler.version += 1;
                self.model.ruler = width;
            }
            1 => {
                let mut ruler = scene.resources.get_mut::<Ruler>().unwrap();
                ruler.next_width = Some(width);
                self.model.next_ruler = Some(width);
            }
            _ => {
                let ruler = Ruler::new(&Default::default(), width);
                scene.resources.insert(ruler);
                self.model.ruler = width;
                self.model.next_ruler = None;
            }
        }
        "ruler"
    }

    fn query(&mut self, scene: &mut Scene, index: usize) -> &'static str {
        self.queried = true;
        scene.local_bounds(self.id(index)).unwrap();
        let point = Point::new(1.0, 1.0);
        scene.view_contains(self.id(index), point).unwrap();
        "query"
    }

    fn preload(&mut self, scene: &mut Scene, index: usize) -> &'static str {
        self.queried = true;
        let preload = scene.preload(self.id(index)).unwrap();
        let mut frame = preload.frame(&mut scene.textures);
        self.uploader.upload(&mut frame).unwrap();
        "preload"
    }
}

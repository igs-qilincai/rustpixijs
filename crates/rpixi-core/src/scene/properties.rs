// The behavior of the methods follows PixiJS v8.24.0 src/scene/container/Container.ts, src/scene/sprite/Sprite.ts and
// src/scene/container/container-mixins (MIT, see THIRD_PARTY_NOTICES.md).

use std::any::Any;

use slotmap::Key;

use super::Scene;
use super::lifecycle::NodeEvent;
use super::node::{Axes, Callback, Flags, Node, Parts, Pose};
use super::sprite::scale_for;
use crate::interface::{
    BlendMode, CacheOptions, Effects, EventMode, HitArea, Mask, NodeId, NodeKind, OnRender,
    RenderGroups, Revision, SceneError,
};
use crate::math::{Matrix, Point, Transform};

const ONE: Point = Point::splat(1.0);

impl Parts {
    /// What a matrix is made of. `pivot` and `origin` are not in it, so they stay.
    fn of(matrix: &Matrix, pivot: Point, origin: Point) -> Self {
        let mut transform = Transform {
            pivot: Point::new(pivot.x + origin.x, pivot.y + origin.y),
            ..Transform::default()
        };
        transform.set_from_matrix(matrix);
        let position = transform.position;
        Self {
            position: Point::new(position.x - origin.x, position.y - origin.y),
            scale: transform.scale,
            pivot,
            skew: transform.skew,
            origin,
            rotation: transform.rotation,
        }
    }

    fn is_simple(&self) -> bool {
        self.scale == ONE
            && self.rotation == 0.0
            && [self.pivot, self.skew, self.origin] == [Point::ZERO; 3]
    }

    fn matrix(&self, axes: &Axes) -> Matrix {
        let (scale_x, scale_y) = (f64::from(self.scale.x), f64::from(self.scale.y));
        let (a, b) = (axes.cos_y * scale_x, axes.sin_y * scale_x);
        let (c, d) = (-axes.sin_x * scale_y, axes.cos_x * scale_y);
        let (pivot_x, pivot_y) = (f64::from(self.pivot.x), f64::from(self.pivot.y));
        let (origin_x, origin_y) = (-f64::from(self.origin.x), -f64::from(self.origin.y));
        let x = f64::from(self.position.x) - (pivot_x * a + pivot_y * c)
            + (origin_x * a + origin_y * c)
            - origin_x;
        let y = f64::from(self.position.y) - (pivot_x * b + pivot_y * d)
            + (origin_x * b + origin_y * d)
            - origin_y;
        let [a, b, c, d, x, y] = [a, b, c, d, x, y].map(|value| value as f32);
        Matrix::new(a, b, c, d, x, y)
    }
}

/// In browsers, the standard library uses this crate as well, but computes one after the other, which takes longer.
#[inline]
fn sin_cos(angle: f64) -> (f64, f64) {
    // Most nodes are not turned.
    if angle == 0.0 {
        return (angle, 1.0);
    }
    #[cfg(target_arch = "wasm32")]
    return libm::sincos(angle);
    #[cfg(not(target_arch = "wasm32"))]
    angle.sin_cos()
}

impl Axes {
    fn of(parts: &Parts) -> Self {
        let rotation = f64::from(parts.rotation);
        let angle_x = rotation - f64::from(parts.skew.x);
        let angle_y = rotation + f64::from(parts.skew.y);
        let (sin_y, cos_y) = sin_cos(angle_y);
        // Most of the others are not skewed. Zeros can have different signs.
        let (sin_x, cos_x) = if angle_x == angle_y && angle_x != 0.0 {
            (sin_y, cos_y)
        } else {
            sin_cos(angle_x)
        };
        Self {
            sin_x,
            cos_x,
            sin_y,
            cos_y,
        }
    }
}

/// Returns whether the value is a new one. Zeros are the same with any sign.
#[inline]
fn put<T: PartialEq>(place: &mut T, value: T) -> bool {
    let is_new = *place != value;
    if is_new {
        *place = value;
    }
    is_new
}

/// Those that change something return whether they did.
impl Node {
    fn parts(&self) -> Parts {
        if let Some(pose) = &self.pose {
            return pose.parts;
        }
        let Matrix { a, b, c, d, tx, ty } = self.local;
        if [a, b, c, d] == [1.0, 0.0, 0.0, 1.0] {
            Parts {
                position: Point::new(tx, ty),
                scale: ONE,
                pivot: Point::ZERO,
                skew: Point::ZERO,
                origin: Point::ZERO,
                rotation: 0.0,
            }
        } else {
            Parts::of(&self.local, Point::ZERO, Point::ZERO)
        }
    }

    fn scale(&self) -> Point {
        match &self.pose {
            Some(pose) => pose.parts.scale,
            None => self.parts().scale,
        }
    }

    fn set_position(&mut self, position: Point) -> bool {
        let Some(pose) = &mut self.pose else {
            let local = &mut self.local;
            let is_new = (local.tx, local.ty) != (position.x, position.y);
            if is_new {
                (local.tx, local.ty) = (position.x, position.y);
            }
            return is_new;
        };
        let is_new = put(&mut pose.parts.position, position);
        if is_new {
            self.local = pose.parts.matrix(&pose.axes);
        }
        is_new
    }

    fn set_scale(&mut self, scale: Point) -> bool {
        self.change_parts(|parts| put(&mut parts.scale, scale))
    }

    /// `change` returns whether it changed something as well.
    #[inline]
    fn change_parts(&mut self, change: impl FnOnce(&mut Parts) -> bool) -> bool {
        let Some(pose) = &mut self.pose else {
            let mut parts = self.parts();
            let is_new = change(&mut parts);
            if is_new {
                self.take_parts(parts);
            }
            return is_new;
        };
        let parts = &mut pose.parts;
        let old = (parts.rotation, parts.skew);
        if !change(parts) {
            return false;
        }
        if (parts.rotation, parts.skew) != old {
            pose.axes = Axes::of(parts);
        }
        if parts.is_simple() {
            let parts = *parts;
            self.take_parts(parts);
        } else {
            self.local = parts.matrix(&pose.axes);
        }
        true
    }

    /// Starts over with other parts.
    fn take_parts(&mut self, parts: Parts) {
        if parts.is_simple() {
            self.pose = None;
            self.local = Matrix::new(1.0, 0.0, 0.0, 1.0, parts.position.x, parts.position.y);
        } else {
            let axes = Axes::of(&parts);
            self.local = parts.matrix(&axes);
            self.pose = Some(Box::new(Pose { parts, axes }));
        }
    }

    fn set_transform(&mut self, transform: &Matrix) -> bool {
        if let Some(pose) = &mut self.pose {
            let parts = Parts::of(transform, pose.parts.pivot, pose.parts.origin);
            if parts.pivot == Point::ZERO && parts.origin == Point::ZERO {
                self.pose = None;
            } else {
                let axes = Axes::of(&parts);
                **pose = Pose { parts, axes };
            }
        }
        put(&mut self.local, *transform)
    }
}

/// Transforms. Angles are in radians unless they are called angles.
impl Scene {
    /// Sets the whole transform. The pivot and the origin stay, and the position is what it has to be for that.
    pub fn set_transform(&mut self, node: NodeId, transform: Matrix) -> Result<(), SceneError> {
        self.fit_sprites(false);
        self.change_transform(node, |node| node.set_transform(&transform))
    }

    /// From the coordinates of a node to those of its parent, without what the view of the parent adds.
    pub fn transform(&self, node: NodeId) -> Matrix {
        if !self.unfitted.is_empty()
            && self.fitting_scale(node).is_some()
            && let Some(parts) = self.parts(node)
        {
            return parts.matrix(&Axes::of(&parts));
        }
        self.nodes
            .get(node)
            .map_or(Matrix::IDENTITY, |node| node.local)
    }

    /// Passes it on if `change` changed the transform of a node.
    #[inline]
    fn change_transform(
        &mut self,
        node: NodeId,
        change: impl FnOnce(&mut Node) -> bool,
    ) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if change(entry) {
            let parent = entry.parent;
            self.state_changed(node);
            self.bounds_changed(parent);
        }
        Ok(())
    }

    #[inline]
    fn change_parts(
        &mut self,
        node: NodeId,
        change: impl FnOnce(&mut Parts) -> bool,
    ) -> Result<(), SceneError> {
        self.change_transform(node, |node| node.change_parts(change))
    }

    fn part<T>(&self, node: NodeId, get: impl FnOnce(&Parts) -> T, default: T) -> T {
        self.parts(node).map_or(default, |parts| get(&parts))
    }

    pub fn set_position(
        &mut self,
        node: NodeId,
        position: impl Into<Point>,
    ) -> Result<(), SceneError> {
        self.set_position_to(node, position.into())
    }

    /// What is generic is compiled with the caller, which can be optimized for size, and nothing is called more often.
    fn set_position_to(&mut self, node: NodeId, position: Point) -> Result<(), SceneError> {
        self.change_transform(node, |node| node.set_position(position))
    }

    pub fn position(&self, node: NodeId) -> Point {
        self.part(node, |parts| parts.position, Point::ZERO)
    }

    pub fn set_scale(&mut self, node: NodeId, scale: impl Into<Point>) -> Result<(), SceneError> {
        let scale = scale.into();
        self.fit_sprites(false);
        self.change_transform(node, |node| node.set_scale(scale))
    }

    pub fn scale(&self, node: NodeId) -> Point {
        self.part(node, |parts| parts.scale, ONE)
    }

    pub fn set_rotation(&mut self, node: NodeId, rotation: f32) -> Result<(), SceneError> {
        self.change_parts(node, |parts| put(&mut parts.rotation, rotation))
    }

    pub fn rotation(&self, node: NodeId) -> f32 {
        self.part(node, |parts| parts.rotation, 0.0)
    }

    /// Sets the rotation in degrees.
    pub fn set_angle(&mut self, node: NodeId, degrees: f32) -> Result<(), SceneError> {
        self.set_rotation(node, degrees.to_radians())
    }

    /// The rotation in degrees.
    pub fn angle(&self, node: NodeId) -> f32 {
        self.rotation(node).to_degrees()
    }

    pub fn set_skew(&mut self, node: NodeId, skew: impl Into<Point>) -> Result<(), SceneError> {
        let skew = skew.into();
        self.change_parts(node, |parts| put(&mut parts.skew, skew))
    }

    pub fn skew(&self, node: NodeId) -> Point {
        self.part(node, |parts| parts.skew, Point::ZERO)
    }

    /// Sets the point in local coordinates that lies at the position. The node also rotates and scales around it.
    pub fn set_pivot(&mut self, node: NodeId, pivot: impl Into<Point>) -> Result<(), SceneError> {
        let pivot = pivot.into();
        self.change_parts(node, |parts| put(&mut parts.pivot, pivot))
    }

    pub fn pivot(&self, node: NodeId) -> Point {
        self.part(node, |parts| parts.pivot, Point::ZERO)
    }

    /// Sets the point in local coordinates around which the node rotates and scales, without moving it.
    pub fn set_origin(&mut self, node: NodeId, origin: impl Into<Point>) -> Result<(), SceneError> {
        let origin = origin.into();
        self.change_parts(node, |parts| put(&mut parts.origin, origin))
    }

    pub fn origin(&self, node: NodeId) -> Point {
        self.part(node, |parts| parts.origin, Point::ZERO)
    }

    /// The size of a node in the coordinates of its parent, without its rotation. Views that changed are prepared
    /// before.
    pub fn size(&mut self, node: NodeId) -> Result<Point, SceneError> {
        let size = self.unscaled_size(node)?;
        let scale = self.scale(node);
        Ok(Point::new(
            (scale.x * size.x).abs(),
            (scale.y * size.y).abs(),
        ))
    }

    pub fn width(&mut self, node: NodeId) -> Result<f32, SceneError> {
        Ok(self.size(node)?.x)
    }

    pub fn height(&mut self, node: NodeId) -> Result<f32, SceneError> {
        Ok(self.size(node)?.y)
    }

    /// Scales a node so that it has a size.
    pub fn set_size(&mut self, node: NodeId, size: impl Into<Point>) -> Result<(), SceneError> {
        let size = size.into();
        self.scale_to(node, Some(size.x), Some(size.y))
    }

    /// Scales a node horizontally so that it has a width. Sprites have it again when they get another texture.
    pub fn set_width(&mut self, node: NodeId, width: f32) -> Result<(), SceneError> {
        self.scale_to(node, Some(width), None)?;
        if let NodeKind::Sprite(sprite) = &mut self.node_mut(node)?.kind {
            sprite.want_width(width);
        }
        Ok(())
    }

    /// Scales a node vertically so that it has a height. Sprites have it again when they get another texture.
    pub fn set_height(&mut self, node: NodeId, height: f32) -> Result<(), SceneError> {
        self.scale_to(node, None, Some(height))?;
        if let NodeKind::Sprite(sprite) = &mut self.node_mut(node)?.kind {
            sprite.want_height(height);
        }
        Ok(())
    }

    fn unscaled_size(&mut self, node: NodeId) -> Result<Point, SceneError> {
        if let NodeKind::Sprite(sprite) = &self.node(node)?.kind {
            return Ok(sprite.unscaled_size(&self.textures));
        }
        let bounds = self.local_bounds(node)?.rectangle();
        Ok(Point::new(bounds.width, bounds.height))
    }

    fn scale_to(
        &mut self,
        node: NodeId,
        width: Option<f32>,
        height: Option<f32>,
    ) -> Result<(), SceneError> {
        let size = self.unscaled_size(node)?;
        let mut scale = self.scale(node);
        if let Some(width) = width {
            scale.x = scale_for(width, size.x, scale.x);
        }
        if let Some(height) = height {
            scale.y = scale_for(height, size.y, scale.y);
        }
        self.set_scale(node, scale)
    }

    /// Gives sprites with another texture the size again that the application asked for. PixiJS does this as soon as
    /// they get the texture, so nobody must see or change a transform before this.
    ///
    /// `in_frame` settles their states at once. If something around them has changed as well, they follow it later.
    pub(super) fn fit_sprites(&mut self, in_frame: bool) {
        while let Some(id) = self.unfitted.pop() {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let old = node.scale();
            let NodeKind::Sprite(sprite) = &mut node.kind else {
                continue;
            };
            let scale = sprite.fitting_scale(old, &self.textures);
            sprite.take_off_list();
            if let Some(scale) = scale
                && scale != old
            {
                node.set_scale(scale);
                if in_frame {
                    // Those who measured it heard of it in `view_mut`.
                    if node.children.is_empty()
                        && node.has(Flags::ENTERED | Flags::SHOWN | Flags::QUEUED)
                        && !node
                            .flags
                            .intersects(Flags::OWNER | Flags::NEW | Flags::DIRTY)
                        && let Some(parent) = node.parent
                    {
                        self.refresh_fitted_leaf(id, parent);
                        continue;
                    }
                    node.flags.insert(Flags::DIRTY);
                    let (space, depth) = (node.space, node.depth);
                    self.refresh_dirty(id, space, depth);
                } else {
                    _ = self.change_transform(id, |_| true);
                }
            }
        }
    }

    /// The scale that a node will have after [`Scene::fit_sprites`], if it is another one.
    fn fitting_scale(&self, node: NodeId) -> Option<Point> {
        let node = self.nodes.get(node)?;
        let NodeKind::Sprite(sprite) = &node.kind else {
            return None;
        };
        sprite.fitting_scale(node.parts().scale, &self.textures)
    }

    /// What the transform of a node is made of.
    fn parts(&self, node: NodeId) -> Option<Parts> {
        let mut parts = self.nodes.get(node)?.parts();
        if !self.unfitted.is_empty()
            && let Some(scale) = self.fitting_scale(node)
        {
            parts.scale = scale;
        }
        Some(parts)
    }
}

/// Appearance.
impl Scene {
    pub fn set_alpha(&mut self, node: NodeId, alpha: f32) -> Result<(), SceneError> {
        let paint = &mut self.node_mut(node)?.paint;
        if paint.alpha != alpha {
            paint.alpha = alpha;
            self.state_changed(node);
        }
        Ok(())
    }

    pub fn alpha(&self, node: NodeId) -> f32 {
        self.nodes.get(node).map_or(1.0, |node| node.paint.alpha)
    }

    /// Multiplies the colors of the node and everything below it.
    pub fn set_tint(&mut self, node: NodeId, tint: [u8; 3]) -> Result<(), SceneError> {
        let paint = &mut self.node_mut(node)?.paint;
        if paint.tint != tint {
            paint.tint = tint;
            self.state_changed(node);
        }
        Ok(())
    }

    pub fn tint(&self, node: NodeId) -> [u8; 3] {
        self.nodes
            .get(node)
            .map_or([255; 3], |node| node.paint.tint)
    }

    pub fn set_blend(&mut self, node: NodeId, blend: BlendMode) -> Result<(), SceneError> {
        let paint = &mut self.node_mut(node)?.paint;
        if paint.blend != blend {
            paint.blend = blend;
            self.state_changed(node);
        }
        Ok(())
    }

    /// The own blend mode, which may be [`BlendMode::Inherit`].
    pub fn blend(&self, node: NodeId) -> BlendMode {
        self.nodes
            .get(node)
            .map_or(BlendMode::Inherit, |node| node.paint.blend)
    }

    pub fn set_round_pixels(&mut self, node: NodeId, round: bool) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if entry.has(Flags::ROUND_PIXELS) != round {
            entry.flags.set(Flags::ROUND_PIXELS, round);
            // Its state is the same for everything below it, but the instructions are not.
            self.rounding_changed(node);
        }
        Ok(())
    }

    fn rounding_changed(&mut self, node: NodeId) {
        self.work = true;
        if let Some(entry) = self.nodes.get_mut(node)
            && entry.has(Flags::ENTERED | Flags::SHOWN)
            && !entry.has(Flags::MOVED)
            && let Some(space) = self.spaces.get_mut(entry.space)
        {
            entry.flags.insert(Flags::MOVED);
            space.moved.push(node);
        }
    }

    pub fn round_pixels(&self, node: NodeId) -> bool {
        self.has(node, Flags::ROUND_PIXELS)
    }

    /// Hides a node with everything below it, or shows it again. Hidden nodes have no bounds.
    pub fn set_visible(&mut self, node: NodeId, visible: bool) -> Result<(), SceneError> {
        if self.node(node)?.has(Flags::VISIBLE) != visible {
            self.set_display_flag(node, Flags::VISIBLE, visible);
            if self.has_listeners() {
                self.notify(node, &NodeEvent::VisibleChanged { visible });
            }
        }
        Ok(())
    }

    pub fn visible(&self, node: NodeId) -> bool {
        self.has(node, Flags::VISIBLE)
    }

    /// Whether a node with everything below it is drawn. Its bounds count in any case.
    pub fn set_renderable(&mut self, node: NodeId, renderable: bool) -> Result<(), SceneError> {
        if self.node(node)?.has(Flags::RENDERABLE) != renderable {
            self.set_display_flag(node, Flags::RENDERABLE, renderable);
        }
        Ok(())
    }

    pub fn renderable(&self, node: NodeId) -> bool {
        self.has(node, Flags::RENDERABLE)
    }

    /// Leaves out a node because it is outside of the target. This is up to whoever does the culling.
    pub fn set_culled(&mut self, node: NodeId, culled: bool) -> Result<(), SceneError> {
        if self.node(node)?.has(Flags::CULLED) != culled {
            self.set_display_flag(node, Flags::CULLED, culled);
        }
        Ok(())
    }

    pub fn culled(&self, node: NodeId) -> bool {
        self.has(node, Flags::CULLED)
    }

    fn has(&self, node: NodeId, flag: Flags) -> bool {
        self.nodes.get(node).is_some_and(|node| node.has(flag))
    }

    fn set_display_flag(&mut self, node: NodeId, flag: Flags, value: bool) {
        let Some(entry) = self.nodes.get_mut(node) else {
            return;
        };
        let was_shown = entry.shows_content();
        entry.flags.set(flag, value);
        if entry.shows_content() != was_shown {
            self.culling.set_hidden(node, was_shown);
            self.state_changed(node);
            self.appearance_changed(node);
        }
        // Filters measure only what is displayed. The root of a frame is drawn if it is visible, whatever else is set.
        self.work = true;
        let parent = self.parent(node);
        self.bounds_changed(parent);
    }

    /// Whether the node would be drawn if everything around it was: it is visible, renderable, not culled and not
    /// transparent.
    pub fn is_renderable(&self, node: NodeId) -> bool {
        let Some(node) = self.nodes.get(node) else {
            return false;
        };
        node.is_displayed() && node.paint.alpha > 0.0
    }
}

/// Effects.
impl Scene {
    pub fn set_mask(&mut self, node: NodeId, mask: Option<Mask>) -> Result<(), SceneError> {
        self.node(node)?;
        if let Some(mask) = &mask {
            self.node(mask.node)?;
            if self.is_part_of(node, mask.node) {
                return Err(SceneError::Cycle(mask.node));
            }
            self.reserve_mask_depth(node, mask.node)?;
            self.reserve_nesting(node)?;
        }
        let old = self.mask(node);
        if old == mask {
            return Ok(());
        }
        let is_new = old.map(|mask| mask.node) != mask.map(|mask| mask.node);
        if is_new {
            self.release_mask(node);
        }
        let Some(entry) = self.nodes.get_mut(node) else {
            return Ok(());
        };
        entry.extras_mut().effects.mask = mask;
        update_effect_flags(entry);
        if let Some(mask) = mask {
            if !entry.has(Flags::MASKED) {
                entry.flags.insert(Flags::MASKED);
                self.masked_nodes.push(node);
            }
            let mask_id = mask.node;
            if is_new && let Some(mask) = self.nodes.get_mut(mask_id) {
                let masked = &mut mask.extras_mut().masked;
                let position = masked.len() as u32;
                masked.push(node);
                if !mask.has(Flags::IS_MASK) {
                    mask.flags.insert(Flags::IS_MASK);
                    // It is not drawn at its own place or in its layer any more, and does not count for bounds.
                    let parent = mask.parent;
                    self.appearance_changed(mask_id);
                    self.bounds_changed(parent);
                    self.create_loose_space(mask_id);
                }
                if let Some(user) = self.nodes.get_mut(node) {
                    user.extras_mut().mask_position = position;
                }
            }
        }
        self.effects_changed(node);
        Ok(())
    }

    fn effects_changed(&mut self, node: NodeId) {
        self.reach_changed = true;
        self.restructure(node);
        self.remeasure(node);
    }

    fn remeasure(&mut self, node: NodeId) {
        self.work = true;
        if let Some(entry) = self.nodes.get_mut(node) {
            entry.flags.remove(Flags::HAS_BOUNDS);
            if !entry.has(Flags::REMEASURE) {
                entry.flags.insert(Flags::REMEASURE);
                self.remeasured.push(node);
            }
        }
        self.bounds_changed(Some(node));
    }

    /// The mask that the node uses.
    pub fn mask(&self, node: NodeId) -> Option<Mask> {
        self.nodes.get(node)?.extras.as_ref()?.effects.mask
    }

    /// Without another user, the mask is drawn like any other node.
    pub(super) fn release_mask(&mut self, user: NodeId) {
        self.lists_outdated = true;
        self.heights_exact = false;
        let Some(entry) = self.nodes.get_mut(user) else {
            return;
        };
        entry.flags.remove(Flags::MASKED);
        let Some(extras) = &mut entry.extras else {
            return;
        };
        let position = extras.mask_position;
        let Some(Mask { node: mask, .. }) = extras.effects.mask.take() else {
            return;
        };
        update_effect_flags(entry);
        let Some(entry) = self.nodes.get_mut(mask) else {
            return;
        };
        let masked = &mut entry.extras_mut().masked;
        if masked.get(position as usize) == Some(&user) {
            masked.swap_remove(position as usize);
        }
        if let Some(&moved) = masked.get(position as usize) {
            if let Some(moved) = self.nodes.get_mut(moved) {
                moved.extras_mut().mask_position = position;
            }
            return;
        }
        if !masked.is_empty() {
            return;
        }
        entry.flags.remove(Flags::IS_MASK);
        let parent = entry.parent;
        self.appearance_changed(mask);
        self.bounds_changed(parent);
        if parent.is_none() {
            // It was only in the scene because of its user.
            self.drop_loose_space(mask);
            self.leave(mask);
        }
    }

    /// Replaces the filters, the filter area and the color mask, but not the mask.
    pub fn set_effects(&mut self, node: NodeId, effects: Effects) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        let current = &mut entry.extras_mut().effects;
        let sections = |effects: &Effects| (effects.has_filters(), effects.color_mask);
        let changed = sections(current) != sections(&effects);
        let follows = effects.filters.as_deref().is_some_and(|filters| {
            let mut filters = filters.iter();
            filters.any(|filter| filter.follow.is_some())
        });
        *current = Effects {
            mask: current.mask,
            ..effects
        };
        update_effect_flags(entry);
        if !follows {
            self.lists_outdated |= entry.extras_mut().is_following;
        } else if !std::mem::replace(&mut entry.extras_mut().is_following, true) {
            self.following.push(node);
        }
        self.remeasure(node);
        if changed {
            self.restructure(node);
        }
        Ok(())
    }

    /// The mask, the color mask and the filters of a node.
    pub fn effects(&self, node: NodeId) -> Option<&Effects> {
        self.nodes.get(node)?.effects()
    }

    pub fn set_on_render(
        &mut self,
        node: NodeId,
        callback: Option<OnRender>,
    ) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if callback.is_some() && !entry.has(Flags::CALLED) {
            entry.flags.insert(Flags::CALLED);
            self.callbacks.push(node);
            self.callback_revision += 1;
        } else if callback.is_none() && entry.extras.is_none() {
            return Ok(());
        }
        self.node_mut(node)?.extras_mut().on_render =
            callback.map_or(Callback::None, Callback::Set);
        Ok(())
    }

    /// Lets the renderer draw the node with everything below it from a texture, or ends that together with
    /// the render group. Every call with options asks for a new texture, whatever their revision is. Like
    /// [`Scene::set_render_group`], this does nothing for layers.
    pub fn set_cache(
        &mut self,
        node: NodeId,
        options: Option<CacheOptions>,
    ) -> Result<(), SceneError> {
        self.set_render_group(node, options.is_some())?;
        if self.node(node)?.is_layer() {
            return Ok(());
        }
        self.work = true;
        if let Some(group) = self.render_group(node)
            && let Some(group) = self.groups.get_mut(group)
        {
            let is_new = group.cache.is_none();
            group.cache = options.map(|options| CacheOptions {
                revision: Revision::next(),
                ..options
            });
            if is_new {
                self.remeasure(node);
            }
        }
        Ok(())
    }

    /// How the node is kept as a texture, if it is.
    pub fn cache(&self, node: NodeId) -> Option<CacheOptions> {
        self.groups.get(self.render_group(node)?)?.cache
    }

    /// Asks for new textures of a cached node and of all cached nodes around it, because they do not follow
    /// their content. Does nothing for nodes without a render group.
    pub fn update_cache(&mut self, node: NodeId) -> Result<(), SceneError> {
        self.node(node)?;
        if self.render_group(node).is_none() {
            return Ok(());
        }
        let revision = Revision::next();
        let mut next = Some(node);
        while let Some(id) = next {
            if let Some(group) = self.render_group(id)
                && let Some(group) = self.groups.get_mut(group)
                && let Some(cache) = &mut group.cache
            {
                cache.revision = revision;
            }
            next = self.parent(id);
        }
        Ok(())
    }

    pub const fn render_groups(&self) -> &RenderGroups {
        &self.groups
    }
}

fn update_effect_flags(node: &mut Node) {
    let has_effects = node.effects().is_some_and(|effects| {
        effects.mask.is_some() || effects.color_mask.is_some() || effects.has_filters()
    });
    node.flags.set(Flags::EFFECTS, has_effects);
}

/// What events look at.
impl Scene {
    /// What nodes have that were not given a mode with [`Scene::set_event_mode`], which is [`EventMode::Passive`] at
    /// first. As in PixiJS, this includes those that exist already.
    pub const fn set_default_event_mode(&mut self, mode: EventMode) {
        self.default_event_mode = mode;
    }

    pub const fn default_event_mode(&self) -> EventMode {
        self.default_event_mode
    }

    pub fn set_event_mode(&mut self, node: NodeId, mode: EventMode) -> Result<(), SceneError> {
        // Also if it is the default, which may be another one later.
        self.node_mut(node)?.extras_mut().event_mode = Some(mode);
        Ok(())
    }

    pub fn event_mode(&self, node: NodeId) -> EventMode {
        let node = self.nodes.get(node);
        node.map_or_else(EventMode::default, |node| {
            node.event_mode(self.default_event_mode)
        })
    }

    /// Whether a node can be the target of events itself.
    pub fn is_interactive(&self, node: NodeId) -> bool {
        self.event_mode(node).is_interactive()
    }

    /// Replaces the shape of a node in hit tests. Nothing below it is hit outside of this area.
    pub fn set_hit_area(&mut self, node: NodeId, area: Option<HitArea>) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if area.is_some() || entry.extras.is_some() {
            entry.extras_mut().hit_area = area;
        }
        Ok(())
    }

    pub fn hit_area(&self, node: NodeId) -> Option<&HitArea> {
        self.nodes.get(node)?.extras.as_ref()?.hit_area.as_ref()
    }

    /// Whether hit tests look at the children of a node. They do at first.
    pub fn set_interactive_children(
        &mut self,
        node: NodeId,
        interactive: bool,
    ) -> Result<(), SceneError> {
        let entry = self.node_mut(node)?;
        if !interactive || entry.extras.is_some() {
            entry.extras_mut().ignores_children = !interactive;
        }
        Ok(())
    }

    pub fn interactive_children(&self, node: NodeId) -> bool {
        let extras = self.nodes.get(node).and_then(|node| node.extras.as_ref());
        extras.is_none_or(|extras| !extras.ignores_children)
    }
}

/// Views.
impl Scene {
    /// The view of a node, if it has this type.
    pub fn view<T: crate::interface::View>(&self, node: NodeId) -> Option<&T> {
        let view: &dyn Any = match &self.nodes.get(node)?.kind {
            NodeKind::Sprite(sprite) => sprite,
            kind => kind.view()?,
        };
        view.downcast_ref()
    }

    /// The view of a node, if it has this type. It runs again in the next frame.
    pub fn view_mut<T: crate::interface::View>(&mut self, node: NodeId) -> Option<&mut T> {
        self.view::<T>(node)?;
        self.view_changed(node);
        let view: &mut dyn Any = match &mut self.nodes.get_mut(node)?.kind {
            // Not through `dyn View`, because animations do this for many sprites.
            NodeKind::Sprite(sprite) => {
                if sprite.put_on_list() {
                    self.unfitted.push(node);
                }
                sprite
            }
            kind => kind.view_mut()?,
        };
        view.downcast_mut()
    }

    /// Makes the view of a node run again in the next frame.
    pub fn mark_changed(&mut self, node: NodeId) -> Result<(), SceneError> {
        self.node(node)?;
        self.view_changed(node);
        Ok(())
    }

    /// Whether a node is a sprite, a container and so on.
    pub fn kind(&self, node: NodeId) -> Option<&NodeKind> {
        self.nodes.get(node).map(|node| &node.kind)
    }

    /// Drops entries of nodes that are gone or do not belong there any more.
    pub(super) fn clean_lists(&mut self) {
        if !std::mem::take(&mut self.lists_outdated) {
            return;
        }
        let nodes = &mut self.nodes;
        for (list, flag) in [
            (&mut self.masked_nodes, Flags::MASKED),
            (&mut self.layered_nodes, Flags::LAYERED),
            (&mut self.readers, Flags::READER),
            (&mut self.callbacks, Flags::CALLED),
        ] {
            // The flag is taken away in the meantime to find those that are there twice.
            list.retain(|id| match nodes.get_mut(*id) {
                Some(node) if node.has(flag) => {
                    node.flags.remove(flag);
                    true
                }
                _ => false,
            });
            for id in list {
                if let Some(node) = nodes.get_mut(*id) {
                    node.flags.insert(flag);
                }
            }
        }
        self.following.retain(|id| {
            let node = nodes.get_mut(*id);
            let Some(extras) = node.and_then(|node| node.extras.as_mut()) else {
                return false;
            };
            let mut filters = extras.effects.filters.iter().flat_map(|filters| &**filters);
            extras.is_following = filters.any(|filter| filter.follow.is_some());
            extras.is_following
        });
        self.layers
            .retain(|id| match nodes.get_mut(*id).map(|node| &mut node.kind) {
                Some(NodeKind::RenderLayer(layer)) => layer.stays_listed(),
                _ => false,
            });
        debug_assert!(!self.callbacks.iter().any(|id| id.is_null()));
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use std::f64::consts::{FRAC_PI_4, SQRT_2};

    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::sin_cos;

    #[track_caller]
    fn check(angle: f64) {
        let bits = |(sin, cos): (f64, f64)| {
            // Any of them will do.
            [sin, cos].map(|value| (!value.is_nan()).then_some(value.to_bits()))
        };
        assert_eq!(bits(sin_cos(angle)), bits(angle.sin_cos()), "{angle:?}");
    }

    /// Otherwise the same scene could look different from what the rest of the crate computes.
    #[test]
    fn sines_and_cosines_are_those_of_the_standard_library() {
        let limits = [
            0.0,
            1.0,
            f64::MIN_POSITIVE,
            f64::MAX,
            f64::INFINITY,
            f64::NAN,
        ];
        let small =
            (-30..-20).flat_map(|power| [1.0, SQRT_2].map(|value| value * 2_f64.powi(power)));
        // Where another part of the circle begins, and where much of the angle cancels out.
        let turns = (1..1000).map(|count| f64::from(count) * FRAC_PI_4);
        for angle in limits.into_iter().chain(small).chain(turns) {
            for angle in [angle.next_down(), angle, angle.next_up()] {
                check(angle);
                check(-angle);
                check(f64::from(angle as f32));
            }
        }

        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u32
        };
        for _ in 0..20_000 {
            for range in [0.1, 3.2, 7.0, 1000.0] {
                let mut angle = || (random() as f32 / u32::MAX as f32 * 2.0 - 1.0) * range;
                let (rotation, skew) = (f64::from(angle()), f64::from(angle()));
                check(rotation);
                check(rotation + skew);
            }
            check(f64::from(f32::from_bits(random())));
        }
    }
}

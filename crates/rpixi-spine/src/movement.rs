// Follows Spine Runtimes 4.3.17 spine-ts/spine-core/src/SkeletonPhysicsMovement.ts and
// spine-ts/spine-pixi-v8/src/Spine.ts (see LICENSE).

use rpixi_core::interface::NodeId;
use rpixi_core::math::{Matrix, Point};
use rpixi_core::scene::Scene;
use spine2d::Skeleton;

use crate::{Spine, SpineError};

#[derive(Default)]
pub(crate) struct Movement {
    translation: Point,
    rotation: f32,
    previous_position: Option<Point>,
    previous_angle: Option<f32>,
}

pub(crate) struct Host {
    world: Matrix,
    angle: f32,
}

impl Spine {
    /// Sets how much motion of the node drives physics. All three factors start at zero. With `(1, 1, 1)` physics
    /// follows both axes of translation in skeleton space and the shortest turn about the skeleton origin.
    ///
    /// [`Self::update_in_scene`] (also used by [`crate::auto_update`]) records the first position or angle after
    /// enabling it. Subsequent updates apply the differences before solving the constraints.
    pub fn set_physics_inheritance(
        &mut self,
        x: f32,
        y: f32,
        rotation: f32,
    ) -> Result<(), SpineError> {
        if ![x, y, rotation].into_iter().all(f32::is_finite) {
            return Err(SpineError::InvalidArgument(
                "non-finite physics inheritance".into(),
            ));
        }
        self.movement.translation = Point::new(x, y);
        self.movement.rotation = rotation;
        if x == 0.0 && y == 0.0 {
            self.movement.previous_position = None;
        }
        if rotation == 0.0 {
            self.movement.previous_angle = None;
        }
        Ok(())
    }

    /// Forgets the previous transform, for instance after teleporting the node.
    pub fn reset_physics_transform(&mut self) {
        self.movement.previous_position = None;
        self.movement.previous_angle = None;
    }

    /// Advances the node's skeleton once, accounting for [`Self::set_physics_inheritance`].
    pub fn update_in_scene(
        scene: &mut Scene,
        node: NodeId,
        seconds: f32,
    ) -> Result<(), SpineError> {
        let missing = || SpineError::InvalidArgument(format!("{node:?} has no skeleton"));
        let movement = &scene.view::<Self>(node).ok_or_else(missing)?.movement;
        let host = if movement.rotation == 0.0 && movement.translation == Point::default() {
            None
        } else {
            // Summing local angles avoids a false turn when a rotated child of a non-uniformly scaled node moves.
            let mut angle = 0.0;
            if movement.rotation != 0.0 {
                let mut current = Some(node);
                while let Some(id) = current {
                    let skew = scene.skew(id);
                    angle += scene.rotation(id) + (skew.y - skew.x) * 0.5;
                    current = scene.parent(id);
                }
            }
            Some(Host {
                world: scene.global_transform(node)?,
                angle: angle.to_degrees(),
            })
        };
        scene
            .view_mut::<Self>(node)
            .ok_or_else(missing)?
            .advance(seconds, host);
        Ok(())
    }

    /// Applies a turn manually to all physics constraints. The pivot is in skeleton space and the angle in degrees.
    pub fn physics_rotate(&mut self, x: f32, y: f32, degrees: f32) {
        self.skeleton.physics_rotate(x, y, degrees);
    }
}

impl Movement {
    pub(crate) fn apply(&mut self, skeleton: &mut Skeleton, host: Option<Host>) {
        let Some(Host { world, angle }) = host else {
            self.previous_position = None;
            self.previous_angle = None;
            return;
        };
        if self.translation != Point::default() {
            let position = Point::new(world.tx, world.ty);
            // Map the difference as a vector through the current inverse. A singular transform (for instance
            // while scaling to zero) cannot supply a baseline.
            let previous = self.previous_position.unwrap_or(position);
            let linear = Matrix::new(world.a, world.b, world.c, world.d, 0.0, 0.0);
            let delta =
                linear.apply_inverse(Point::new(position.x - previous.x, position.y - previous.y));
            let x = delta.x * self.translation.x;
            let y = delta.y * self.translation.y;
            if x.is_finite() && y.is_finite() {
                if self.previous_position.is_some() && (x != 0.0 || y != 0.0) {
                    skeleton.physics_translate(x, y);
                }
                self.previous_position = Some(position);
            } else {
                self.previous_position = None;
            }
        }
        if self.rotation != 0.0 {
            if let Some(last) = self.previous_angle {
                let delta = (angle - last + 180.0).rem_euclid(360.0) - 180.0;
                let degrees = delta * self.rotation;
                if degrees.is_finite() && degrees != 0.0 {
                    skeleton.physics_rotate(0.0, 0.0, degrees);
                }
            }
            self.previous_angle = angle.is_finite().then_some(angle);
        }
    }
}

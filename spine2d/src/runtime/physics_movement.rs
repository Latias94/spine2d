use crate::Skeleton;

/// Host runtime world transform sampled by [`SkeletonPhysicsMovement`].
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PhysicsMovementTransform {
    /// X coordinate in host world units.
    pub x: f32,
    /// Y coordinate in host world units.
    pub y: f32,
    /// Z coordinate in host world units, passed to the adapter's projection.
    pub z: f32,
    /// Rotation around the skeleton plane normal in degrees (Spine physics convention).
    pub rotation: f32,
}

/// Host coordinate adapter for [`SkeletonPhysicsMovement`], matching upstream `spine-ts`
/// `SkeletonPhysicsMovementAdapter`.
pub trait PhysicsMovementAdapter {
    /// Reads the host object's current world position (and rotation when `read_rotation` is true).
    fn read_transform(&self, read_rotation: bool) -> PhysicsMovementTransform;

    /// Converts a point from host world coordinates into skeleton coordinates `(x, y)`.
    fn world_to_skeleton(&self, x: f32, y: f32, z: f32) -> [f32; 2];
}

/// Tracks host-object world movement and injects inherited translation/rotation into a
/// [`Skeleton`]'s physics constraints (aligned with `spine-ts@75a8048c`
/// `SkeletonPhysicsMovement`).
///
/// Key contract guarantees:
/// - Opt-in: inheritance factors default to `0.0` (no-op until enabled).
/// - First observation (and re-enabling after `0.0` or calling `reset_*`) records the baseline
///   without applying a spurious impulse.
/// - Both current and previous host world positions are converted through the *current* adapter's
///   `world_to_skeleton` so parent-transform changes behave consistently.
/// - Rotation deltas wrap cleanly across the ±180° seam.
#[derive(Clone, Debug, Default)]
pub struct SkeletonPhysicsMovement {
    position_inheritance_x: f32,
    position_inheritance_y: f32,
    rotation_inheritance: f32,
    has_last_transform: bool,
    last_x: f32,
    last_y: f32,
    last_z: f32,
    last_rotation: f32,
}

impl SkeletonPhysicsMovement {
    /// Creates a tracker with inheritance disabled and no sampled transform.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a tracker with the supplied translation and rotation multipliers.
    /// The first valid sample establishes the transform baseline.
    pub fn with_inheritance(
        position_inheritance_x: f32,
        position_inheritance_y: f32,
        rotation_inheritance: f32,
    ) -> Self {
        Self {
            position_inheritance_x,
            position_inheritance_y,
            rotation_inheritance,
            ..Self::default()
        }
    }

    /// Returns the multiplier applied to movement along the skeleton's X axis.
    pub fn position_inheritance_x(&self) -> f32 {
        self.position_inheritance_x
    }

    /// Returns the multiplier applied to movement along the skeleton's Y axis.
    pub fn position_inheritance_y(&self) -> f32 {
        self.position_inheritance_y
    }

    /// Returns the multiplier applied to the shortest angular delta from the host.
    pub fn rotation_inheritance(&self) -> f32 {
        self.rotation_inheritance
    }

    /// Updates position inheritance factors; transitioning from `(0, 0)` to active resets the
    /// position baseline via `adapter` so enabling never causes a jump.
    pub fn set_position_inheritance(
        &mut self,
        x: f32,
        y: f32,
        adapter: &impl PhysicsMovementAdapter,
    ) {
        let was_disabled = self.position_inheritance_x == 0.0 && self.position_inheritance_y == 0.0;
        let is_enabled = x != 0.0 || y != 0.0;
        self.position_inheritance_x = x;
        self.position_inheritance_y = y;
        if was_disabled && is_enabled {
            self.reset_position(adapter);
        }
    }

    /// Updates rotation inheritance factor; transitioning from `0` to non-zero resets the rotation
    /// baseline via `adapter` so enabling never causes a jump.
    pub fn set_rotation_inheritance(&mut self, value: f32, adapter: &impl PhysicsMovementAdapter) {
        let was_disabled = self.rotation_inheritance == 0.0;
        self.rotation_inheritance = value;
        if was_disabled && value != 0.0 {
            self.reset_rotation(adapter);
        }
    }

    /// Resamples the host position as the baseline for the next movement update.
    pub fn reset_position(&mut self, adapter: &impl PhysicsMovementAdapter) {
        let read_rotation = !self.has_last_transform && self.rotation_inheritance != 0.0;
        let t = adapter.read_transform(read_rotation);
        if !t.x.is_finite() || !t.y.is_finite() || !t.z.is_finite() {
            self.invalidate_baseline();
            return;
        }
        if read_rotation && !t.rotation.is_finite() {
            self.invalidate_baseline();
            return;
        }
        self.last_x = t.x;
        self.last_y = t.y;
        self.last_z = t.z;
        if read_rotation {
            self.last_rotation = t.rotation;
        }
        self.has_last_transform = true;
    }

    /// Resamples the host rotation as the baseline for the next movement update.
    pub fn reset_rotation(&mut self, adapter: &impl PhysicsMovementAdapter) {
        let t = adapter.read_transform(true);
        if !t.rotation.is_finite() {
            self.invalidate_baseline();
            return;
        }
        self.last_rotation = t.rotation;
        if !self.has_last_transform {
            if !t.x.is_finite() || !t.y.is_finite() || !t.z.is_finite() {
                self.invalidate_baseline();
                return;
            }
            self.last_x = t.x;
            self.last_y = t.y;
            self.last_z = t.z;
        }
        self.has_last_transform = true;
    }

    /// Resamples both position and rotation so the next update measures movement from this point.
    pub fn reset_transform(&mut self, adapter: &impl PhysicsMovementAdapter) {
        let t = adapter.read_transform(true);
        if !t.x.is_finite() || !t.y.is_finite() || !t.z.is_finite() || !t.rotation.is_finite() {
            self.invalidate_baseline();
            return;
        }
        self.set_last_transform(t.x, t.y, t.z, t.rotation);
    }

    /// Clears the stored baseline (for example on skeleton hot-reload) so the next
    /// [`Self::apply_transform_movement`] call establishes a fresh baseline without impulse.
    pub fn invalidate_baseline(&mut self) {
        self.has_last_transform = false;
    }

    /// Applies host transform deltas since the previous call to `skeleton`'s physics constraints.
    pub fn apply_transform_movement(
        &mut self,
        skeleton: &mut Skeleton,
        adapter: &impl PhysicsMovementAdapter,
    ) {
        let inherit_pos = self.position_inheritance_x != 0.0 || self.position_inheritance_y != 0.0;
        let inherit_rot = self.rotation_inheritance != 0.0;
        if !inherit_pos && !inherit_rot {
            return;
        }

        let t = adapter.read_transform(inherit_rot);
        if !t.x.is_finite()
            || !t.y.is_finite()
            || !t.z.is_finite()
            || (inherit_rot && !t.rotation.is_finite())
        {
            self.invalidate_baseline();
            return;
        }
        let current_rot = if inherit_rot {
            t.rotation
        } else {
            self.last_rotation
        };
        let pos_changed = t.x != self.last_x || t.y != self.last_y || t.z != self.last_z;

        if self.has_last_transform {
            if !pos_changed && current_rot == self.last_rotation {
                return;
            }
            if inherit_pos && pos_changed {
                let cur_skel = adapter.world_to_skeleton(t.x, t.y, t.z);
                let last_skel = adapter.world_to_skeleton(self.last_x, self.last_y, self.last_z);
                let dx = (cur_skel[0] - last_skel[0]) * self.position_inheritance_x;
                let dy = (cur_skel[1] - last_skel[1]) * self.position_inheritance_y;
                if dx.is_finite() && dy.is_finite() {
                    skeleton.physics_translate(dx, dy);
                }
            }
            if inherit_rot && current_rot != self.last_rotation {
                let delta = rotation_delta(current_rot, self.last_rotation);
                let rot = delta * self.rotation_inheritance;
                if rot.is_finite() {
                    skeleton.physics_rotate(0.0, 0.0, rot);
                }
            }
        }

        self.set_last_transform(t.x, t.y, t.z, current_rot);
    }

    fn set_last_transform(&mut self, x: f32, y: f32, z: f32, rotation: f32) {
        self.last_x = x;
        self.last_y = y;
        self.last_z = z;
        self.last_rotation = rotation;
        self.has_last_transform = true;
    }
}

#[inline]
fn rotation_delta(current: f32, previous: f32) -> f32 {
    let mut delta = current - previous;
    delta = (delta + 180.0) % 360.0 - 180.0;
    if delta < -180.0 {
        delta += 360.0;
    }
    delta
}

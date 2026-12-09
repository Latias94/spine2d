use crate::{PhysicsConstraintData, ScaleYMode};

use super::posed::Posed;
use super::{Bone, Skeleton};

/// Controls physics evaluation during [`Skeleton::update_world_transform`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum Physics {
    /// Physics are neither updated nor applied.
    None,
    /// Physics state is reset to the current bone pose, then updated.
    Reset,
    /// Physics state is stepped forward and applied.
    #[default]
    Update,
    /// Physics state is not stepped, but existing offsets are applied.
    Pose,
}

/// Keyable force and blend parameters of a bone's physics simulation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PhysicsConstraintPose {
    /// Multiplier for pose motion fed into the simulation as inertia.
    pub inertia: f32,
    /// Spring strength pulling the simulation back toward the pose.
    pub strength: f32,
    /// Fraction of velocity retained per 1/60 of a second.
    pub damping: f32,
    /// Reciprocal of the simulated mass.
    pub mass_inverse: f32,
    /// Multiplier for the skeleton's wind vector.
    pub wind: f32,
    /// Multiplier for the skeleton's gravity vector.
    pub gravity: f32,
    /// Weight of the simulation offsets applied to the pose.
    pub mix: f32,
}

impl PhysicsConstraintPose {
    pub(crate) fn from_data(data: &PhysicsConstraintData) -> Self {
        Self {
            inertia: data.inertia,
            strength: data.strength,
            damping: data.damping,
            mass_inverse: data.mass_inverse,
            wind: data.wind,
            gravity: data.gravity,
            mix: data.mix,
        }
    }
}

/// Runtime simulation state and keyable parameters for secondary motion on one bone.
#[derive(Clone, Debug)]
pub struct PhysicsConstraint {
    pub(crate) data_index: usize,
    pub(crate) bone: usize,
    pub(crate) pose: Posed<PhysicsConstraintPose>,
    pub(crate) scale_y_mode: ScaleYMode,
    pub(crate) reset: bool,
    pub(crate) ux: f32,
    pub(crate) uy: f32,
    pub(crate) cx: f32,
    pub(crate) cy: f32,
    pub(crate) tx: f32,
    pub(crate) ty: f32,
    pub(crate) x_offset: f32,
    pub(crate) x_lag: f32,
    pub(crate) x_velocity: f32,
    pub(crate) y_offset: f32,
    pub(crate) y_lag: f32,
    pub(crate) y_velocity: f32,
    pub(crate) rotate_offset: f32,
    pub(crate) rotate_lag: f32,
    pub(crate) rotate_velocity: f32,
    pub(crate) scale_offset: f32,
    pub(crate) scale_lag: f32,
    pub(crate) scale_velocity: f32,
    pub(crate) active: bool,
    pub(crate) remaining: f32,
    pub(crate) last_time: f32,
}

impl PhysicsConstraint {
    pub(crate) fn from_data(data_index: usize, data: &PhysicsConstraintData) -> Self {
        Self {
            data_index,
            bone: data.bone,
            pose: Posed::new(PhysicsConstraintPose::from_data(data)),
            scale_y_mode: data.scale_y_mode,
            reset: true,
            ux: 0.0,
            uy: 0.0,
            cx: 0.0,
            cy: 0.0,
            tx: 0.0,
            ty: 0.0,
            x_offset: 0.0,
            x_lag: 0.0,
            x_velocity: 0.0,
            y_offset: 0.0,
            y_lag: 0.0,
            y_velocity: 0.0,
            rotate_offset: 0.0,
            rotate_lag: 0.0,
            rotate_velocity: 0.0,
            scale_offset: 0.0,
            scale_lag: 0.0,
            scale_velocity: 0.0,
            active: false,
            remaining: 0.0,
            last_time: 0.0,
        }
    }

    /// Borrows the constraint's setup data from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no physics constraint data at this constraint's index.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a PhysicsConstraintData {
        &skeleton.data.physics_constraints[self.data_index]
    }

    /// Borrows the simulated bone from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if the bone index is out of range for `skeleton`.
    pub fn bone<'a>(&self, skeleton: &'a Skeleton) -> &'a Bone {
        &skeleton.bones[self.bone]
    }

    /// Selects the simulated bone. Call [`Skeleton::update_cache`] to refresh dependencies.
    pub fn set_bone(&mut self, bone: &Bone) {
        self.bone = bone.data_index;
    }

    /// Borrows the raw physics parameters targeted by animation tracks.
    pub fn pose(&self) -> &PhysicsConstraintPose {
        self.pose.raw()
    }

    /// Borrows the raw physics parameters mutably.
    pub fn pose_mut(&mut self) -> &mut PhysicsConstraintPose {
        self.pose.raw_mut()
    }

    /// Borrows the parameters used by the simulation. Aliases [`Self::pose`] when unconstrained.
    pub fn applied(&self) -> &PhysicsConstraintPose {
        self.pose.applied()
    }

    /// Borrows the simulation parameters mutably. Edits the raw pose when unconstrained.
    pub fn applied_mut(&mut self) -> &mut PhysicsConstraintPose {
        self.pose.applied_mut()
    }

    #[inline]
    pub(crate) fn pose_mut_for(&mut self, applied_pose: bool) -> &mut PhysicsConstraintPose {
        self.pose.get_mut(applied_pose)
    }

    #[inline]
    pub(crate) fn set_pose_constrained(&mut self, constrained: bool) {
        self.pose.set_constrained(constrained);
    }

    #[inline]
    pub(crate) fn reset_constrained_pose(&mut self) {
        self.pose.reset_constrained();
    }

    /// Returns the raw multiplier for the bone's pose motion entering the simulation.
    pub fn inertia(&self) -> f32 {
        self.pose.raw().inertia
    }

    /// Sets the raw inertia multiplier.
    pub fn set_inertia(&mut self, v: f32) {
        self.pose.raw_mut().inertia = v;
    }

    /// Returns the raw spring strength toward the bone pose.
    pub fn strength(&self) -> f32 {
        self.pose.raw().strength
    }

    /// Sets the raw spring strength.
    pub fn set_strength(&mut self, v: f32) {
        self.pose.raw_mut().strength = v;
    }

    /// Returns the raw velocity retention factor per 1/60 of a second.
    pub fn damping(&self) -> f32 {
        self.pose.raw().damping
    }

    /// Sets the raw velocity retention factor per 1/60 of a second.
    pub fn set_damping(&mut self, v: f32) {
        self.pose.raw_mut().damping = v;
    }

    /// Returns the reciprocal of the raw simulated mass.
    pub fn mass_inverse(&self) -> f32 {
        self.pose.raw().mass_inverse
    }

    /// Sets the reciprocal of the simulated mass in the raw pose.
    pub fn set_mass_inverse(&mut self, v: f32) {
        self.pose.raw_mut().mass_inverse = v;
    }

    /// Returns the raw multiplier for the skeleton's wind force.
    pub fn wind(&self) -> f32 {
        self.pose.raw().wind
    }

    /// Sets the raw wind multiplier.
    pub fn set_wind(&mut self, v: f32) {
        self.pose.raw_mut().wind = v;
    }

    /// Returns the raw multiplier for the skeleton's gravity force.
    pub fn gravity(&self) -> f32 {
        self.pose.raw().gravity
    }

    /// Sets the raw gravity multiplier.
    pub fn set_gravity(&mut self, v: f32) {
        self.pose.raw_mut().gravity = v;
    }

    /// Returns the raw blend weight of the physics offsets.
    pub fn mix(&self) -> f32 {
        self.pose.raw().mix
    }

    /// Sets the raw weight of the simulated offsets on the bone pose.
    pub fn set_mix(&mut self, v: f32) {
        self.pose.raw_mut().mix = v;
    }

    /// Returns how physics adjustments to X scale affect Y scale.
    pub fn scale_y_mode(&self) -> ScaleYMode {
        self.scale_y_mode
    }

    /// Sets the Y-scale response to simulated X scaling.
    pub fn set_scale_y_mode(&mut self, v: ScaleYMode) {
        self.scale_y_mode = v;
    }

    /// Returns the active flag used when evaluating this constraint.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Overrides the active flag until the next cache rebuild.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// Offsets the simulation's reference positions for an external translation in skeleton units.
    pub fn translate(&mut self, x: f32, y: f32) {
        self.ux -= x;
        self.uy -= y;
        self.cx -= x;
        self.cy -= y;
    }

    /// Offsets the simulation for an external rotation in degrees about the world point `(x, y)`.
    pub fn rotate(&mut self, x: f32, y: f32, degrees: f32) {
        let r = degrees.to_radians();
        let cos = r.cos();
        let sin = r.sin();
        let dx = self.cx - x;
        let dy = self.cy - y;
        self.translate(dx * cos - dy * sin - dx, dx * sin + dy * cos - dy);
    }

    pub(crate) fn reset_with_time(&mut self, time: f32) {
        self.remaining = 0.0;
        self.last_time = time;
        self.reset = true;
        self.x_offset = 0.0;
        self.x_lag = 0.0;
        self.x_velocity = 0.0;
        self.y_offset = 0.0;
        self.y_lag = 0.0;
        self.y_velocity = 0.0;
        self.rotate_offset = 0.0;
        self.rotate_lag = 0.0;
        self.rotate_velocity = 0.0;
        self.scale_offset = 0.0;
        self.scale_lag = 0.0;
        self.scale_velocity = 0.0;
    }
}

const MAX_PHYSICS_SUBSTEPS: usize = 4096;

#[inline]
fn clamp_physics_remaining(remaining: f32, step: f32) -> (f32, bool) {
    if !remaining.is_finite() || remaining < 0.0 {
        return (0.0, true);
    }
    let max_remaining = step * MAX_PHYSICS_SUBSTEPS as f32;
    if remaining > max_remaining {
        (max_remaining, true)
    } else {
        (remaining, false)
    }
}

pub(super) fn apply(skeleton: &mut Skeleton, constraint_index: usize, physics: Physics) -> bool {
    const PI_2: f32 = std::f32::consts::PI * 2.0;
    const INV_PI_2: f32 = 1.0 / PI_2;

    if matches!(physics, Physics::None) {
        return false;
    }

    let (data_index, bone_index, pose, scale_y_mode) = {
        let Some(c) = skeleton.physics_constraints.get(constraint_index) else {
            return false;
        };
        if !c.active {
            return false;
        }
        let pose = *c.applied();
        if pose.mix == 0.0 {
            return false;
        }
        (c.data_index, c.bone, pose, c.scale_y_mode)
    };

    if bone_index >= skeleton.bones.len() {
        return false;
    }

    let (
        data_x,
        data_y,
        data_rotate,
        data_shear_x,
        data_scale_x,
        data_limit,
        data_step,
        l,
        reference_scale,
    ) = {
        let Some(data) = skeleton.data.physics_constraints.get(data_index) else {
            return false;
        };
        if !data.step.is_finite() || data.step <= 0.0 {
            return false;
        }
        let l = skeleton
            .data
            .bones
            .get(bone_index)
            .map_or(0.0, |b| b.length);
        (
            data.x,
            data.y,
            data.rotate,
            data.shear_x,
            data.scale_x,
            data.limit,
            data.step,
            l,
            skeleton.data.reference_scale,
        )
    };

    // Upstream U1 (`b1324d8d8`): call `modifyWorld` right after `Physics::None` check and BEFORE
    // mutating world transform.
    skeleton.bone_modify_world(bone_index);

    let x = data_x > 0.0;
    let y = data_y > 0.0;
    let rotate_or_shear_x = data_rotate > 0.0 || data_shear_x > 0.0;
    let scale_x = data_scale_x > 0.0;
    let mix = pose.mix;
    let skel_time = skeleton.time;
    let skel_scale_x = skeleton.scale_x;
    let skel_scale_y = skeleton.effective_scale_y();
    let y_down_sign = if skeleton.is_y_down() { -1.0 } else { 1.0 };
    let skel_wind_x = skeleton.wind_x;
    let skel_wind_y = skeleton.wind_y;
    let skel_gravity_x = skeleton.gravity_x;
    let skel_gravity_y = skeleton.gravity_y;

    let constraint = &mut skeleton.physics_constraints[constraint_index];
    let bone = &mut skeleton.bones[bone_index];

    let mut z = 0.0f32;
    let mut physics_mode = physics;
    if matches!(physics_mode, Physics::Reset) {
        constraint.reset_with_time(skel_time);
        physics_mode = Physics::Update;
    }

    match physics_mode {
        Physics::None | Physics::Reset => return false,
        Physics::Update => {
            if !skel_time.is_finite() || !data_step.is_finite() || data_step <= 0.0 {
                constraint.reset_with_time(if skel_time.is_finite() {
                    skel_time
                } else {
                    0.0
                });
                return false;
            }
            let raw_delta = skel_time - constraint.last_time;
            let delta = if raw_delta.is_finite() {
                raw_delta.max(0.0)
            } else {
                constraint.reset_with_time(skel_time);
                return false;
            };
            let aa = if constraint.remaining.is_finite() && constraint.remaining >= 0.0 {
                constraint.remaining
            } else {
                0.0
            };
            let (clamped_remaining, remaining_clamped) =
                clamp_physics_remaining(aa + delta, data_step);
            constraint.remaining = clamped_remaining;
            constraint.last_time = skel_time;

            let mut bx = bone.world_x;
            let mut by = bone.world_y;

            if constraint.reset {
                constraint.reset = false;
                constraint.ux = bx;
                constraint.uy = by;
            } else {
                let remaining0 = constraint.remaining;
                let inertia = pose.inertia;
                let step = data_step;

                let mut qx = data_limit * delta;
                let qy = qx * skel_scale_y.abs();
                qx *= skel_scale_x.abs();

                let mut d = -1.0f32;
                let mut m = 0.0f32;
                let mut e = 0.0f32;

                let mut a = remaining0;
                if x || y {
                    if x {
                        let u = (constraint.ux - bx) * inertia;
                        constraint.x_offset += u.clamp(-qx, qx);
                        constraint.ux = bx;
                    }
                    if y {
                        let u = (constraint.uy - by) * inertia;
                        constraint.y_offset += u.clamp(-qy, qy);
                        constraint.uy = by;
                    }

                    if a >= step {
                        let xs = constraint.x_offset;
                        let ys = constraint.y_offset;

                        d = pose.damping.powf(60.0 * step);
                        m = step * pose.mass_inverse;
                        e = pose.strength;

                        let w = reference_scale * pose.wind;
                        let g = reference_scale * pose.gravity;
                        let ax = (w * skel_wind_x + g * skel_gravity_x) * skel_scale_x;
                        let ay = (w * skel_wind_y + g * skel_gravity_y) * skel_scale_y;

                        let mut steps = 0usize;
                        while a >= step {
                            if x {
                                constraint.x_velocity += (ax - constraint.x_offset * e) * m;
                                constraint.x_offset += constraint.x_velocity * step;
                                constraint.x_velocity *= d;
                            }
                            if y {
                                constraint.y_velocity -= (ay + constraint.y_offset * e) * m;
                                constraint.y_offset += constraint.y_velocity * step;
                                constraint.y_velocity *= d;
                            }
                            let next_a = a - step;
                            steps += 1;
                            if !next_a.is_finite() || next_a >= a || steps >= MAX_PHYSICS_SUBSTEPS {
                                a = 0.0;
                                break;
                            }
                            a = next_a;
                        }

                        constraint.x_lag = constraint.x_offset - xs;
                        constraint.y_lag = constraint.y_offset - ys;
                    }

                    z = (1.0 - a / step).max(0.0);
                    if x {
                        bx += (constraint.x_offset - constraint.x_lag * z) * mix * data_x;
                    }
                    if y {
                        by += (constraint.y_offset - constraint.y_lag * z) * mix * data_y;
                    }
                }

                if rotate_or_shear_x || scale_x {
                    let bone_a = bone.a;
                    let bone_c = bone.c;
                    let ca = bone_c.atan2(bone_a);

                    let mut ccos;
                    let mut ssin;
                    let mut mr = 0.0f32;

                    let dx = (constraint.cx - bx).clamp(-qx, qx);
                    let dy = (constraint.cy - by).clamp(-qy, qy);

                    if rotate_or_shear_x {
                        mr = (data_rotate + data_shear_x) * mix;
                        let z0 = constraint.rotate_lag * (1.0 - aa / step).max(0.0);
                        let r = (dy + constraint.ty).atan2(dx + constraint.tx)
                            - ca
                            - (constraint.rotate_offset - z0) * mr;
                        constraint.rotate_offset +=
                            (r - ((r * INV_PI_2 - 0.5).ceil()) * PI_2) * inertia;
                        let r = (constraint.rotate_offset - z0) * mr + ca;
                        ccos = r.cos();
                        ssin = r.sin();
                        if scale_x {
                            let world_scale_x = (bone_a * bone_a + bone_c * bone_c).sqrt();
                            let r = l * world_scale_x;
                            if r > 0.0 {
                                constraint.scale_offset += (dx * ccos + dy * ssin) * inertia / r;
                            }
                        }
                    } else {
                        ccos = ca.cos();
                        ssin = ca.sin();
                        let world_scale_x = (bone_a * bone_a + bone_c * bone_c).sqrt();
                        let r =
                            l * world_scale_x - constraint.scale_lag * (1.0 - aa / step).max(0.0);
                        if r > 0.0 {
                            constraint.scale_offset += (dx * ccos + dy * ssin) * inertia / r;
                        }
                    }

                    let mut a = remaining0;
                    if a >= step {
                        if d < 0.0 {
                            d = pose.damping.powf(60.0 * step);
                            m = step * pose.mass_inverse;
                            e = pose.strength;
                        }

                        let ax = pose.wind * skel_wind_x + pose.gravity * skel_gravity_x;
                        // Upstream U4 (`d6e239975`): Y-down negates rotational/scale Y force.
                        let ay =
                            (pose.wind * skel_wind_y + pose.gravity * skel_gravity_y) * y_down_sign;
                        let h = if reference_scale.abs() > 1.0e-12 {
                            l / reference_scale
                        } else {
                            0.0
                        };
                        let rs = constraint.rotate_offset;
                        let ss = constraint.scale_offset;
                        let mut steps = 0usize;
                        loop {
                            let next_a = a - step;
                            steps += 1;
                            let stalled =
                                !next_a.is_finite() || next_a >= a || steps >= MAX_PHYSICS_SUBSTEPS;
                            a = if stalled { 0.0 } else { next_a };
                            if scale_x {
                                constraint.scale_velocity +=
                                    (ax * ccos - ay * ssin - constraint.scale_offset * e) * m;
                                constraint.scale_offset += constraint.scale_velocity * step;
                                constraint.scale_velocity *= d;
                            }
                            if rotate_or_shear_x {
                                constraint.rotate_velocity -= ((ax * ssin + ay * ccos) * h
                                    + constraint.rotate_offset * e)
                                    * m;
                                constraint.rotate_offset += constraint.rotate_velocity * step;
                                constraint.rotate_velocity *= d;
                                if stalled || a < step {
                                    break;
                                }
                                let r = constraint.rotate_offset * mr + ca;
                                ccos = r.cos();
                                ssin = r.sin();
                            } else if stalled || a < step {
                                break;
                            }
                        }

                        constraint.rotate_lag = constraint.rotate_offset - rs;
                        constraint.scale_lag = constraint.scale_offset - ss;
                    }

                    z = (1.0 - a / step).max(0.0);
                    constraint.remaining = if remaining_clamped { 0.0 } else { a };
                } else {
                    constraint.remaining = if remaining_clamped { 0.0 } else { a };
                }

                bone.world_x = bx;
                bone.world_y = by;
            }

            constraint.cx = bone.world_x;
            constraint.cy = bone.world_y;
        }
        Physics::Pose => {
            z = (1.0 - constraint.remaining / data_step).max(0.0);
            if x {
                bone.world_x += (constraint.x_offset - constraint.x_lag * z) * mix * data_x;
            }
            if y {
                bone.world_y += (constraint.y_offset - constraint.y_lag * z) * mix * data_y;
            }
        }
    }

    if rotate_or_shear_x {
        let mut o = (constraint.rotate_offset - constraint.rotate_lag * z) * mix;
        if data_shear_x > 0.0 {
            let mut r = 0.0;
            if data_rotate > 0.0 {
                r = o * data_rotate;
                let s = r.sin();
                let c = r.cos();
                let b = bone.b;
                let d = bone.d;
                bone.b = c * b - s * d;
                bone.d = s * b + c * d;
            }
            r += o * data_shear_x;
            let s = r.sin();
            let c = r.cos();
            let a = bone.a;
            let c0 = bone.c;
            bone.a = c * a - s * c0;
            bone.c = s * a + c * c0;
        } else {
            o *= data_rotate;
            let s = o.sin();
            let c = o.cos();
            let a = bone.a;
            let c0 = bone.c;
            bone.a = c * a - s * c0;
            bone.c = s * a + c * c0;
            let b = bone.b;
            let d = bone.d;
            bone.b = c * b - s * d;
            bone.d = s * b + c * d;
        }
    }

    if scale_x {
        let s = 1.0 + (constraint.scale_offset - constraint.scale_lag * z) * mix * data_scale_x;
        bone.a *= s;
        bone.c *= s;
        match scale_y_mode {
            ScaleYMode::Uniform => {
                bone.b *= s;
                bone.d *= s;
            }
            ScaleYMode::Volume => {
                let sy = s.abs();
                let sy = if sy >= 0.7 {
                    1.0 / sy
                } else {
                    4.0 - 3.67347 * sy
                };
                bone.b *= sy;
                bone.d *= sy;
            }
            ScaleYMode::None => {}
        }
    }

    if !matches!(physics_mode, Physics::Pose) {
        constraint.tx = l * bone.a;
        constraint.ty = l * bone.c;
    }

    true
}

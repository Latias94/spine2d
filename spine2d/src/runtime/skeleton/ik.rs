use crate::{IkConstraintData, Inherit, ScaleYMode};

use super::posed::Posed;
use super::{Bone, Skeleton, acos_f32, atan2_degrees, atan2_radians, cos_f32, sin_f32, sqrt_f32};

/// Keyable settings of an IK solve on a skeleton instance.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct IkConstraintPose {
    /// Blend weight of the solve, with `0.0` leaving the chain pose unchanged.
    pub mix: f32,
    /// Soft reach distance in skeleton units for two-bone IK near full extension.
    pub softness: f32,
    /// Whether one-bone IK can shorten to reach a nearer target.
    pub compress: bool,
    /// Whether IK can stretch toward a target beyond the chain's reach.
    pub stretch: bool,
    /// Sign selecting the two-bone chain's bend direction.
    pub bend_direction: i32,
    /// Y-scale response to stretching or compression.
    pub scale_y_mode: ScaleYMode,
}

impl IkConstraintPose {
    pub(crate) fn from_data(data: &IkConstraintData) -> Self {
        Self {
            mix: data.mix,
            softness: data.softness,
            compress: data.compress,
            stretch: data.stretch,
            bend_direction: data.bend_direction,
            scale_y_mode: data.scale_y_mode,
        }
    }
}

/// Runtime IK solver targeting the world origin of another bone.
#[derive(Clone, Debug)]
pub struct IkConstraint {
    pub(crate) data_index: usize,
    pub(crate) bones: Vec<usize>,
    pub(crate) target: usize,
    pub(crate) pose: Posed<IkConstraintPose>,
    pub(crate) active: bool,
}

impl IkConstraint {
    pub(crate) fn from_data(data_index: usize, data: &IkConstraintData) -> Self {
        Self {
            data_index,
            bones: data.bones.clone(),
            target: data.target,
            pose: Posed::new(IkConstraintPose::from_data(data)),
            active: true,
        }
    }

    /// Borrows the constraint's setup data from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no IK constraint data at this constraint's index.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a IkConstraintData {
        &skeleton.data.ik_constraints[self.data_index]
    }

    /// Borrows the constrained bone indices in chain order.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Borrows the bone chain mutably. Call [`Skeleton::update_cache`] after changing it.
    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    /// Resolves the goal bone in the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if the target index is out of range for `skeleton`.
    pub fn target<'a>(&self, skeleton: &'a Skeleton) -> &'a Bone {
        &skeleton.bones[self.target]
    }

    /// Changes the goal bone by index. Call [`Skeleton::update_cache`] to refresh dependencies.
    pub fn set_target(&mut self, target: &Bone) {
        self.target = target.data_index;
    }

    /// Borrows the raw IK parameters targeted by animation tracks.
    pub fn pose(&self) -> &IkConstraintPose {
        self.pose.raw()
    }

    /// Borrows the raw IK parameters mutably.
    pub fn pose_mut(&mut self) -> &mut IkConstraintPose {
        self.pose.raw_mut()
    }

    /// Borrows the parameters used by the solver. Aliases [`Self::pose`] when unconstrained.
    pub fn applied(&self) -> &IkConstraintPose {
        self.pose.applied()
    }

    /// Borrows the solver parameters mutably. Edits the raw pose when unconstrained.
    pub fn applied_mut(&mut self) -> &mut IkConstraintPose {
        self.pose.applied_mut()
    }

    #[inline]
    pub(crate) fn pose_mut_for(&mut self, applied_pose: bool) -> &mut IkConstraintPose {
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

    /// Returns the raw weight of the IK solve.
    pub fn mix(&self) -> f32 {
        self.pose.raw().mix
    }

    /// Sets the raw IK weight, with `1.0` applying the full solve.
    pub fn set_mix(&mut self, v: f32) {
        self.pose.raw_mut().mix = v;
    }

    /// Returns the raw soft reach distance in skeleton units.
    pub fn softness(&self) -> f32 {
        self.pose.raw().softness
    }

    /// Sets the raw soft reach distance for two-bone IK in skeleton units.
    pub fn set_softness(&mut self, v: f32) {
        self.pose.raw_mut().softness = v;
    }

    /// Returns whether the raw pose permits one-bone compression.
    pub fn compress(&self) -> bool {
        self.pose.raw().compress
    }

    /// Enables or disables one-bone compression in the raw pose.
    pub fn set_compress(&mut self, v: bool) {
        self.pose.raw_mut().compress = v;
    }

    /// Returns whether the raw pose permits stretching.
    pub fn stretch(&self) -> bool {
        self.pose.raw().stretch
    }

    /// Enables or disables stretching in the raw pose.
    pub fn set_stretch(&mut self, v: bool) {
        self.pose.raw_mut().stretch = v;
    }

    /// Returns the raw bend direction. A negative sign reverses the bend.
    pub fn bend_direction(&self) -> i32 {
        self.pose.raw().bend_direction
    }

    /// Selects the raw two-bone bend direction by sign.
    pub fn set_bend_direction(&mut self, v: i32) {
        self.pose.raw_mut().bend_direction = v;
    }

    /// Returns how the raw pose scales Y when IK changes X scale.
    pub fn scale_y_mode(&self) -> ScaleYMode {
        self.pose.raw().scale_y_mode
    }

    /// Sets the raw Y-scale response to IK stretching or compression.
    pub fn set_scale_y_mode(&mut self, v: ScaleYMode) {
        self.pose.raw_mut().scale_y_mode = v;
    }

    /// Returns the active flag used when evaluating this constraint.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Overrides the active flag until the next cache rebuild.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }
}

pub(super) fn apply(skeleton: &mut Skeleton, constraint_index: usize) -> bool {
    let (pose, target_index, bone_pair) = {
        let Some(ik) = skeleton.ik_constraints.get(constraint_index) else {
            return false;
        };
        let pose = *ik.applied();
        if pose.mix == 0.0 {
            return false;
        }
        let pair = match ik.bones.as_slice() {
            [b0] => (Some(*b0), None),
            [b0, b1] => (Some(*b0), Some(*b1)),
            _ => (None, None),
        };
        (pose, ik.target, pair)
    };

    let Some(target) = skeleton.bones.get(target_index) else {
        return false;
    };
    let target_x = target.world_x;
    let target_y = target.world_y;

    match bone_pair {
        (Some(bone), None) => {
            if bone >= skeleton.bones.len() || skeleton.bones[bone].parent.is_none() {
                return false;
            }
            skeleton.bone_modify_local(bone);
            apply_one(
                skeleton,
                bone,
                target_x,
                target_y,
                pose.compress,
                pose.stretch,
                pose.scale_y_mode,
                pose.mix,
            );
            true
        }
        (Some(parent), Some(child)) => {
            if parent >= skeleton.bones.len() || child >= skeleton.bones.len() {
                return false;
            }
            // Check Inherit::Normal early-out BEFORE calling `bone_modify_local` so a no-op IK
            // never invalidates children's cached world transforms.
            if skeleton.bones[parent].applied().inherit != Inherit::Normal
                || skeleton.bones[child].applied().inherit != Inherit::Normal
            {
                return false;
            }
            if skeleton.bones[parent].parent.is_none() {
                return false;
            }
            skeleton.bone_modify_local(parent);
            skeleton.bone_modify_local(child);
            apply_two(
                skeleton,
                parent,
                child,
                target_x,
                target_y,
                pose.bend_direction,
                pose.softness,
                pose.stretch,
                pose.scale_y_mode,
                pose.mix,
            );
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_one(
    skeleton: &mut Skeleton,
    bone_index: usize,
    target_x: f32,
    target_y: f32,
    compress: bool,
    stretch: bool,
    scale_y_mode: ScaleYMode,
    alpha: f32,
) {
    if bone_index >= skeleton.bones.len() {
        return;
    }
    let Some(parent_index) = skeleton.bones[bone_index].parent else {
        return;
    };
    if parent_index >= skeleton.bones.len() {
        return;
    }

    let (pa, mut pb, pc, mut pd, pwx, pwy) = {
        let p = &skeleton.bones[parent_index];
        (p.a, p.b, p.c, p.d, p.world_x, p.world_y)
    };

    let (bp, world_x, world_y) = {
        let b = &skeleton.bones[bone_index];
        (*b.applied(), b.world_x, b.world_y)
    };
    let mut sx = bp.scale_x;
    let mut sy = bp.scale_y;
    let skeleton_scale_x = skeleton.scale_x;
    let skeleton_scale_y = skeleton.effective_scale_y();

    let mut rotation_ik = -bp.shear_x - bp.rotation;
    let (mut tx, mut ty) = match bp.inherit {
        Inherit::OnlyTranslation => (
            (target_x - world_x) * signum(skeleton_scale_x),
            (target_y - world_y) * signum(skeleton_scale_y),
        ),
        Inherit::NoRotationOrReflection => {
            let denom = (pa * pa + pc * pc).max(1.0e-5);
            let s = (pa * pd - pb * pc).abs() / denom;
            let sa = pa / skeleton_scale_x;
            let sc = pc / skeleton_scale_y;
            pb = -sc * s * skeleton_scale_x;
            pd = sa * s * skeleton_scale_y;
            rotation_ik += atan2_degrees(sc, sa);
            let x = target_x - pwx;
            let y = target_y - pwy;
            let det = pa * pd - pb * pc;
            if det.abs() <= 1.0e-5 {
                (0.0, 0.0)
            } else {
                (
                    (x * pd - y * pb) / det - bp.x,
                    (y * pa - x * pc) / det - bp.y,
                )
            }
        }
        _ => {
            let x = target_x - pwx;
            let y = target_y - pwy;
            let det = pa * pd - pb * pc;
            if det.abs() <= 1.0e-5 {
                (0.0, 0.0)
            } else {
                (
                    (x * pd - y * pb) / det - bp.x,
                    (y * pa - x * pc) / det - bp.y,
                )
            }
        }
    };

    rotation_ik += atan2_degrees(ty, tx);
    if sx < 0.0 {
        rotation_ik += 180.0;
    }
    rotation_ik = shortest_rotation(rotation_ik);

    if compress || stretch {
        if matches!(bp.inherit, Inherit::NoScale | Inherit::NoScaleOrReflection) {
            tx = target_x - world_x;
            ty = target_y - world_y;
        }
        let length = skeleton
            .data
            .bones
            .get(bone_index)
            .map_or(0.0, |d| d.length);
        let b = length * sx;
        if b > 1.0e-5 {
            let dd = tx * tx + ty * ty;
            if (compress && dd < b * b) || (stretch && dd > b * b) {
                let s = (dd.sqrt() / b - 1.0) * alpha + 1.0;
                sx *= s;
                match scale_y_mode {
                    ScaleYMode::Uniform => sy *= s,
                    ScaleYMode::Volume => {
                        sy /= if s < 0.7 { 0.25 + 0.642857 * s } else { s };
                    }
                    ScaleYMode::None => {}
                }
            }
        }
    }

    let applied = skeleton.bones[bone_index].applied_mut();
    applied.x = bp.x;
    applied.y = bp.y;
    applied.rotation = bp.rotation + rotation_ik * alpha;
    applied.scale_x = sx;
    applied.scale_y = sy;
    applied.shear_x = bp.shear_x;
    applied.shear_y = bp.shear_y;
}

#[allow(clippy::too_many_arguments)]
fn apply_two(
    skeleton: &mut Skeleton,
    parent_index: usize,
    child_index: usize,
    target_x: f32,
    target_y: f32,
    bend_direction: i32,
    softness: f32,
    stretch: bool,
    scale_y_mode: ScaleYMode,
    alpha: f32,
) {
    const EPSILON: f32 = 1.0e-5;
    const PI: f32 = std::f32::consts::PI;
    const RAD_DEG: f32 = 180.0 / PI;

    let Some(pp_index) = skeleton.bones[parent_index].parent else {
        return;
    };
    if pp_index >= skeleton.bones.len() {
        return;
    }

    let pp_bone = *skeleton.bones[parent_index].applied();
    let (px, py, parent_rotation, psx0, psy0) = (
        pp_bone.x,
        pp_bone.y,
        pp_bone.rotation,
        pp_bone.scale_x,
        pp_bone.scale_y,
    );
    let mut psx = psx0;
    let mut psy = psy0;
    let mut os1 = 0.0f32;
    let mut s2 = 1.0f32;
    if psx < 0.0 {
        psx = -psx;
        os1 = 180.0;
        s2 = -1.0;
    }
    if psy < 0.0 {
        psy = -psy;
        s2 = -s2;
    }

    let cp_bone = *skeleton.bones[child_index].applied();
    let (cx, child_ay, child_rotation, csx0, csy0, child_shear_x, child_shear_y) = (
        cp_bone.x,
        cp_bone.y,
        cp_bone.rotation,
        cp_bone.scale_x,
        cp_bone.scale_y,
        cp_bone.shear_x,
        cp_bone.shear_y,
    );
    let mut csx = csx0;
    let mut os2 = 0.0f32;
    if csx < 0.0 {
        csx = -csx;
        os2 = 180.0;
    }

    let (pa, pb, pc, pd, pwx, pwy) = {
        let p = &skeleton.bones[parent_index];
        (p.a, p.b, p.c, p.d, p.world_x, p.world_y)
    };

    let u = (psx - psy).abs() <= EPSILON;
    let (cy, cwx, cwy) = if !u || stretch {
        (0.0f32, pa * cx + pwx, pc * cx + pwy)
    } else {
        (
            child_ay,
            pa * cx + pb * child_ay + pwx,
            pc * cx + pd * child_ay + pwy,
        )
    };

    let (pp_a, pp_b, pp_c, pp_d, pp_wx, pp_wy) = {
        let pp = &skeleton.bones[pp_index];
        (pp.a, pp.b, pp.c, pp.d, pp.world_x, pp.world_y)
    };

    let mut id = pp_a * pp_d - pp_b * pp_c;
    let x = cwx - pp_wx;
    let y = cwy - pp_wy;
    id = if id.abs() <= EPSILON { 0.0 } else { 1.0 / id };
    let dx = (x * pp_d - y * pp_b) * id - px;
    let dy = (y * pp_a - x * pp_c) * id - py;

    let l1 = sqrt_f32(dx * dx + dy * dy);
    if l1 < EPSILON {
        apply_one(
            skeleton,
            parent_index,
            target_x,
            target_y,
            false,
            stretch,
            ScaleYMode::None,
            alpha,
        );
        let child = skeleton.bones[child_index].applied_mut();
        child.x = cx;
        child.y = cy;
        child.rotation = 0.0;
        child.scale_x = csx0;
        child.scale_y = csy0;
        child.shear_x = child_shear_x;
        child.shear_y = child_shear_y;
        return;
    }

    let l2 = skeleton
        .data
        .bones
        .get(child_index)
        .map_or(0.0, |d| d.length)
        * csx;

    let x = target_x - pp_wx;
    let y = target_y - pp_wy;
    let mut tx = (x * pp_d - y * pp_b) * id - px;
    let mut ty = (y * pp_a - x * pp_c) * id - py;
    let mut dd = tx * tx + ty * ty;

    if softness != 0.0 {
        let softness = softness * psx * (csx + 1.0) * 0.5;
        let td = sqrt_f32(dd);
        let sd = td - l1 - l2 * psx + softness;
        if sd > 0.0 {
            let mut p = (sd / (softness * 2.0)).min(1.0) - 1.0;
            p = (sd - softness * (1.0 - p * p)) / td;
            tx -= p * tx;
            ty -= p * ty;
            dd = tx * tx + ty * ty;
        }
    }

    let bend_dir = if bend_direction >= 0 { 1.0 } else { -1.0 };
    let mut a1 = 0.0f32;
    let mut a2 = 0.0f32;
    let mut solved = false;

    if u {
        let l2u = l2 * psx;
        let mut cos = (dd - l1 * l1 - l2u * l2u) / (2.0 * l1 * l2u);
        if cos < -1.0 {
            cos = -1.0;
            a2 = PI * bend_dir;
        } else if cos > 1.0 {
            cos = 1.0;
            a2 = 0.0;
            if stretch {
                let s = (sqrt_f32(dd) / (l1 + l2u) - 1.0) * alpha + 1.0;
                let parent = skeleton.bones[parent_index].applied_mut();
                parent.scale_x *= s;
                match scale_y_mode {
                    ScaleYMode::Uniform => parent.scale_y *= s,
                    ScaleYMode::Volume => {
                        parent.scale_y /= if s < 0.7 { 0.25 + 0.642857 * s } else { s };
                    }
                    ScaleYMode::None => {}
                }
            }
        } else {
            a2 = acos_f32(cos) * bend_dir;
        }
        let aa = l1 + l2u * cos;
        let bb = l2u * sin_f32(a2);
        a1 = atan2_radians(ty * aa - tx * bb, tx * aa + ty * bb);
    } else {
        let a = psx * l2;
        let b = psy * l2;
        let aa = a * a;
        let bb = b * b;
        let ta = atan2_radians(ty, tx);
        let mut c = bb * l1 * l1 + aa * dd - aa * bb;
        let c1 = -2.0 * bb * l1;
        let c2 = bb - aa;
        let disc = c1 * c1 - 4.0 * c2 * c;

        if disc >= 0.0 {
            let mut q = sqrt_f32(disc);
            if c1 < 0.0 {
                q = -q;
            }
            q = -(c1 + q) * 0.5;
            let r0 = q / c2;
            let r1 = c / q;
            let r = if r0.abs() < r1.abs() { r0 } else { r1 };
            let r0 = dd - r * r;
            if r0 >= 0.0 {
                let y = sqrt_f32(r0) * bend_dir;
                a1 = ta - atan2_radians(y, r);
                a2 = atan2_radians(y / psy, (r - l1) / psx);
                solved = true;
            }
        }

        if !solved {
            let mut min_angle = PI;
            let mut min_x = l1 - a;
            let mut min_dist = min_x * min_x;
            let mut min_y = 0.0f32;
            let mut max_angle = 0.0f32;
            let mut max_x = l1 + a;
            let mut max_dist = max_x * max_x;
            let mut max_y = 0.0f32;
            c = -a * l1 / (aa - bb);
            if (-1.0..=1.0).contains(&c) {
                let c = acos_f32(c);
                let x = a * cos_f32(c) + l1;
                let y = b * sin_f32(c);
                let d = x * x + y * y;
                if d < min_dist {
                    min_angle = c;
                    min_dist = d;
                    min_x = x;
                    min_y = y;
                }
                if d > max_dist {
                    max_angle = c;
                    max_dist = d;
                    max_x = x;
                    max_y = y;
                }
            }
            if dd <= (min_dist + max_dist) * 0.5 {
                a1 = ta - atan2_radians(min_y * bend_dir, min_x);
                a2 = min_angle * bend_dir;
            } else {
                a1 = ta - atan2_radians(max_y * bend_dir, max_x);
                a2 = max_angle * bend_dir;
            }
        }
    }

    let os = atan2_radians(cy, cx) * s2;

    a1 = shortest_rotation((a1 - os) * RAD_DEG + os1 - parent_rotation);
    a2 = shortest_rotation(((a2 + os) * RAD_DEG - child_shear_x) * s2 + os2 - child_rotation);

    let parent = skeleton.bones[parent_index].applied_mut();
    parent.x = px;
    parent.y = py;
    parent.rotation = parent_rotation + a1 * alpha;

    let child = skeleton.bones[child_index].applied_mut();
    child.x = cx;
    child.y = cy;
    child.rotation = child_rotation + a2 * alpha;
    child.scale_x = csx0;
    child.scale_y = csy0;
    child.shear_x = child_shear_x;
    child.shear_y = child_shear_y;
}

#[inline]
fn signum(v: f32) -> f32 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

#[inline]
fn shortest_rotation(mut degrees: f32) -> f32 {
    if degrees > 180.0 {
        degrees -= 360.0;
    } else if degrees <= -180.0 {
        degrees += 360.0;
    }
    degrees
}

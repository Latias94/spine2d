use std::sync::Arc;

use crate::{TransformConstraintData, TransformProperty};

use super::posed::Posed;
use super::{Bone, Skeleton, atan2_degrees};

/// Keyable blend weights for the channels in a transform constraint mapping.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TransformConstraintPose {
    /// Weight of the mapped rotation.
    pub mix_rotate: f32,
    /// Weight of the mapped X translation.
    pub mix_x: f32,
    /// Weight of the mapped Y translation.
    pub mix_y: f32,
    /// Weight of the mapped X scale.
    pub mix_scale_x: f32,
    /// Weight of the mapped Y scale.
    pub mix_scale_y: f32,
    /// Weight of the mapped Y-axis shear.
    pub mix_shear_y: f32,
}

impl TransformConstraintPose {
    pub(crate) fn from_data(data: &TransformConstraintData) -> Self {
        Self {
            mix_rotate: data.mix_rotate,
            mix_x: data.mix_x,
            mix_y: data.mix_y,
            mix_scale_x: data.mix_scale_x,
            mix_scale_y: data.mix_scale_y,
            mix_shear_y: data.mix_shear_y,
        }
    }
}

/// Runtime constraint that maps a source bone's transform onto other bones.
#[derive(Clone, Debug)]
pub struct TransformConstraint {
    pub(crate) data_index: usize,
    pub(crate) bones: Vec<usize>,
    pub(crate) source: usize,
    pub(crate) pose: Posed<TransformConstraintPose>,
    pub(crate) active: bool,
}

impl TransformConstraint {
    pub(crate) fn from_data(data_index: usize, data: &TransformConstraintData) -> Self {
        Self {
            data_index,
            bones: data.bones.clone(),
            source: data.source,
            pose: Posed::new(TransformConstraintPose::from_data(data)),
            active: true,
        }
    }

    /// Borrows the constraint's setup data from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no transform constraint data at this constraint's index.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a TransformConstraintData {
        &skeleton.data.transform_constraints[self.data_index]
    }

    /// Returns indices of the bones modified by the constraint.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Borrows the target bone list mutably. Call [`Skeleton::update_cache`] after editing it.
    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    /// Borrows the bone whose transform drives the mappings.
    ///
    /// # Panics
    ///
    /// Panics if the source bone index is out of range for `skeleton`.
    pub fn source<'a>(&self, skeleton: &'a Skeleton) -> &'a Bone {
        &skeleton.bones[self.source]
    }

    /// Selects the source bone by index. Call [`Skeleton::update_cache`] to refresh dependencies.
    pub fn set_source(&mut self, source: &Bone) {
        self.source = source.data_index;
    }

    /// Borrows the raw blend weights targeted by animation tracks.
    pub fn pose(&self) -> &TransformConstraintPose {
        self.pose.raw()
    }

    /// Borrows the raw blend weights mutably.
    pub fn pose_mut(&mut self) -> &mut TransformConstraintPose {
        self.pose.raw_mut()
    }

    /// Borrows the blend weights used by the solver. Aliases [`Self::pose`] when unconstrained.
    pub fn applied(&self) -> &TransformConstraintPose {
        self.pose.applied()
    }

    /// Borrows the applied blend weights mutably. Edits the raw pose when unconstrained.
    pub fn applied_mut(&mut self) -> &mut TransformConstraintPose {
        self.pose.applied_mut()
    }

    #[inline]
    pub(crate) fn pose_mut_for(&mut self, applied_pose: bool) -> &mut TransformConstraintPose {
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

    /// Returns the raw rotation blend weight.
    pub fn mix_rotate(&self) -> f32 {
        self.pose.raw().mix_rotate
    }

    /// Sets the raw rotation blend weight.
    pub fn set_mix_rotate(&mut self, v: f32) {
        self.pose.raw_mut().mix_rotate = v;
    }

    /// Returns the raw X translation blend weight.
    pub fn mix_x(&self) -> f32 {
        self.pose.raw().mix_x
    }

    /// Sets the raw X translation blend weight.
    pub fn set_mix_x(&mut self, v: f32) {
        self.pose.raw_mut().mix_x = v;
    }

    /// Returns the raw Y translation blend weight.
    pub fn mix_y(&self) -> f32 {
        self.pose.raw().mix_y
    }

    /// Sets the raw Y translation blend weight.
    pub fn set_mix_y(&mut self, v: f32) {
        self.pose.raw_mut().mix_y = v;
    }

    /// Returns the raw X scale blend weight.
    pub fn mix_scale_x(&self) -> f32 {
        self.pose.raw().mix_scale_x
    }

    /// Sets the raw X scale blend weight.
    pub fn set_mix_scale_x(&mut self, v: f32) {
        self.pose.raw_mut().mix_scale_x = v;
    }

    /// Returns the raw Y scale blend weight.
    pub fn mix_scale_y(&self) -> f32 {
        self.pose.raw().mix_scale_y
    }

    /// Sets the raw Y scale blend weight.
    pub fn set_mix_scale_y(&mut self, v: f32) {
        self.pose.raw_mut().mix_scale_y = v;
    }

    /// Returns the raw Y shear blend weight.
    pub fn mix_shear_y(&self) -> f32 {
        self.pose.raw().mix_shear_y
    }

    /// Sets the raw Y shear blend weight.
    pub fn set_mix_shear_y(&mut self, v: f32) {
        self.pose.raw_mut().mix_shear_y = v;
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
    const PI: f32 = std::f32::consts::PI;
    const PI2: f32 = 2.0 * std::f32::consts::PI;
    const DEG_RAD: f32 = std::f32::consts::PI / 180.0;

    let (data_index, source_index, pose) = {
        let Some(c) = skeleton.transform_constraints.get(constraint_index) else {
            return false;
        };
        (c.data_index, c.source, *c.applied())
    };

    if pose.mix_rotate == 0.0
        && pose.mix_x == 0.0
        && pose.mix_y == 0.0
        && pose.mix_scale_x == 0.0
        && pose.mix_scale_y == 0.0
        && pose.mix_shear_y == 0.0
    {
        return false;
    }

    if source_index >= skeleton.bones.len() {
        return false;
    }

    // Hold Arc clone so we borrow `data.properties` with zero Vec allocation.
    let skeleton_data = Arc::clone(&skeleton.data);
    let Some(data) = skeleton_data.transform_constraints.get(data_index) else {
        return false;
    };
    if data.properties.is_empty() {
        return false;
    }

    let local_source = data.local_source;
    let local_target = data.local_target;
    let additive = data.additive;
    let clamp = data.clamp;
    let offsets = data.offsets;

    if local_source && skeleton.bones[source_index].local_epoch == skeleton.update_epoch {
        skeleton.update_applied_transform(source_index);
        skeleton.bones[source_index].local_epoch = 0;
    }

    let sx = skeleton.scale_x;
    let sy = skeleton.effective_scale_y();

    let bones = std::mem::take(&mut skeleton.transform_constraints[constraint_index].bones);

    if local_target {
        for &bone_index in &bones {
            if bone_index < skeleton.bones.len() && skeleton.bones[bone_index].active {
                skeleton.bone_modify_local(bone_index);
            }
        }
    }

    let mut applied = false;
    for &bone_index in &bones {
        if bone_index >= skeleton.bones.len() || !skeleton.bones[bone_index].active {
            continue;
        }
        if !local_target {
            skeleton.bone_modify_world(bone_index);
        }

        for from in &data.properties {
            // Read live source inside the loop so self-referencing constraints (`source == target`,
            // e.g. additive X->X) observe mutations identically to upstream `TransformConstraint`.
            let from_value = {
                let src = &skeleton.bones[source_index];
                let sp = src.applied();
                match from.property {
                    TransformProperty::Rotate => {
                        if local_source {
                            sp.rotation + offsets[TransformProperty::Rotate.index()]
                        } else {
                            let value = atan2_degrees(src.c / sy, src.a / sx);
                            let det = src.a * src.d - src.b * src.c;
                            let sign = if det * sx * sy > 0.0 { 1.0 } else { -1.0 };
                            let mut v = value + offsets[TransformProperty::Rotate.index()] * sign;
                            if v < 0.0 {
                                v += 360.0;
                            }
                            v
                        }
                    }
                    TransformProperty::X => {
                        if local_source {
                            sp.x + offsets[TransformProperty::X.index()]
                        } else {
                            (offsets[TransformProperty::X.index()] * src.a
                                + offsets[TransformProperty::Y.index()] * src.b
                                + src.world_x)
                                / sx
                        }
                    }
                    TransformProperty::Y => {
                        if local_source {
                            sp.y + offsets[TransformProperty::Y.index()]
                        } else {
                            (offsets[TransformProperty::X.index()] * src.c
                                + offsets[TransformProperty::Y.index()] * src.d
                                + src.world_y)
                                / sy
                        }
                    }
                    TransformProperty::ScaleX => {
                        if local_source {
                            sp.scale_x + offsets[TransformProperty::ScaleX.index()]
                        } else {
                            let a = src.a / sx;
                            let c0 = src.c / sy;
                            (a * a + c0 * c0).sqrt() + offsets[TransformProperty::ScaleX.index()]
                        }
                    }
                    TransformProperty::ScaleY => {
                        if local_source {
                            sp.scale_y + offsets[TransformProperty::ScaleY.index()]
                        } else {
                            let b = src.b / sx;
                            let d = src.d / sy;
                            (b * b + d * d).sqrt() + offsets[TransformProperty::ScaleY.index()]
                        }
                    }
                    TransformProperty::ShearY => {
                        if local_source {
                            sp.shear_y + offsets[TransformProperty::ShearY.index()]
                        } else {
                            let ix = 1.0 / sx;
                            let iy = 1.0 / sy;
                            ((src.d * iy).atan2(src.b * ix) - (src.c * iy).atan2(src.a * ix))
                                .to_degrees()
                                - 90.0
                                + offsets[TransformProperty::ShearY.index()]
                        }
                    }
                }
            } - from.offset;

            for to in &from.to {
                let mix = match to.property {
                    TransformProperty::Rotate => pose.mix_rotate,
                    TransformProperty::X => pose.mix_x,
                    TransformProperty::Y => pose.mix_y,
                    TransformProperty::ScaleX => pose.mix_scale_x,
                    TransformProperty::ScaleY => pose.mix_scale_y,
                    TransformProperty::ShearY => pose.mix_shear_y,
                };
                if mix == 0.0 {
                    continue;
                }

                let mut value = to.offset + from_value * to.scale;
                if clamp {
                    value = clamp_value(value, to.offset, to.max);
                }

                if local_target {
                    let tp = skeleton.bones[bone_index].applied_mut();
                    match to.property {
                        TransformProperty::Rotate => {
                            tp.rotation +=
                                (if additive { value } else { value - tp.rotation }) * mix;
                        }
                        TransformProperty::X => {
                            tp.x += (if additive { value } else { value - tp.x }) * mix;
                        }
                        TransformProperty::Y => {
                            tp.y += (if additive { value } else { value - tp.y }) * mix;
                        }
                        TransformProperty::ScaleX => {
                            if additive {
                                tp.scale_x *= 1.0 + (value - 1.0) * mix;
                            } else if tp.scale_x != 0.0 {
                                tp.scale_x += (value - tp.scale_x) * mix;
                            }
                        }
                        TransformProperty::ScaleY => {
                            if additive {
                                tp.scale_y *= 1.0 + (value - 1.0) * mix;
                            } else if tp.scale_y != 0.0 {
                                tp.scale_y += (value - tp.scale_y) * mix;
                            }
                        }
                        TransformProperty::ShearY => {
                            if !additive {
                                value -= tp.shear_y;
                            }
                            tp.shear_y += value * mix;
                        }
                    }
                } else {
                    let bone = &mut skeleton.bones[bone_index];
                    match to.property {
                        TransformProperty::Rotate => {
                            let ix = 1.0 / sx;
                            let iy = 1.0 / sy;
                            let a = bone.a * ix;
                            let b = bone.b * ix;
                            let c0 = bone.c * iy;
                            let d = bone.d * iy;
                            let mut r = value * DEG_RAD;
                            if !additive {
                                r -= c0.atan2(a);
                            }
                            if r > PI {
                                r -= PI2;
                            } else if r < -PI {
                                r += PI2;
                            }
                            r *= mix;
                            let cos = r.cos();
                            let sin = r.sin();
                            bone.a = (cos * a - sin * c0) * sx;
                            bone.b = (cos * b - sin * d) * sx;
                            bone.c = (sin * a + cos * c0) * sy;
                            bone.d = (sin * b + cos * d) * sy;
                        }
                        TransformProperty::X => {
                            if !additive {
                                value -= bone.world_x / sx;
                            }
                            bone.world_x += value * mix * sx;
                        }
                        TransformProperty::Y => {
                            if !additive {
                                value -= bone.world_y / sy;
                            }
                            bone.world_y += value * mix * sy;
                        }
                        TransformProperty::ScaleX => {
                            if additive {
                                let s = 1.0 + (value - 1.0) * mix;
                                bone.a *= s;
                                bone.c *= s;
                            } else {
                                let a = bone.a / sx;
                                let c0 = bone.c / sy;
                                let s = (a * a + c0 * c0).sqrt();
                                if s != 0.0 {
                                    let s = 1.0 + (value - s) * mix / s;
                                    bone.a *= s;
                                    bone.c *= s;
                                }
                            }
                        }
                        TransformProperty::ScaleY => {
                            if additive {
                                let s = 1.0 + (value - 1.0) * mix;
                                bone.b *= s;
                                bone.d *= s;
                            } else {
                                let b = bone.b / sx;
                                let d = bone.d / sy;
                                let s = (b * b + d * d).sqrt();
                                if s != 0.0 {
                                    let s = 1.0 + (value - s) * mix / s;
                                    bone.b *= s;
                                    bone.d *= s;
                                }
                            }
                        }
                        TransformProperty::ShearY => {
                            let b0 = bone.b / sx;
                            let d0 = bone.d / sy;
                            let by = d0.atan2(b0);
                            let mut r = (value + 90.0) * DEG_RAD;
                            if additive {
                                r -= PI / 2.0;
                            } else {
                                r -= by - (bone.c / sy).atan2(bone.a / sx);
                                if r > PI {
                                    r -= PI2;
                                } else if r < -PI {
                                    r += PI2;
                                }
                            }
                            r = by + r * mix;
                            let s = (b0 * b0 + d0 * d0).sqrt();
                            bone.b = r.cos() * s * sx;
                            bone.d = r.sin() * s * sy;
                        }
                    }
                }
                applied = true;
            }
        }
    }

    skeleton.transform_constraints[constraint_index].bones = bones;
    applied
}

#[inline]
fn clamp_value(v: f32, a: f32, b: f32) -> f32 {
    let (min, max) = if a <= b { (a, b) } else { (b, a) };
    v.clamp(min, max)
}

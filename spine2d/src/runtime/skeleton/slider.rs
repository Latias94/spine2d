use std::sync::Arc;

use crate::runtime::MixFrom;
use crate::{SkeletonData, SliderConstraintData, TransformProperty};

use super::posed::Posed;
use super::{Bone, Skeleton, atan2_degrees};

/// Keyable inputs to sampling and blending the slider's driven animation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SliderConstraintPose {
    /// Animation sample time in seconds. A bone-driven slider can replace the applied value.
    pub time: f32,
    /// Weight of the sampled pose on the skeleton.
    pub mix: f32,
}

impl SliderConstraintPose {
    pub(crate) fn from_data(data: &SliderConstraintData) -> Self {
        Self {
            time: data.setup_time,
            mix: data.setup_mix,
        }
    }
}

/// Runtime constraint that samples an animation at a time controlled by its pose or a driver bone.
#[derive(Clone, Debug)]
pub struct SliderConstraint {
    pub(crate) data_index: usize,
    pub(crate) bone: Option<usize>,
    pub(crate) pose: Posed<SliderConstraintPose>,
    pub(crate) active: bool,
    pub(super) animation_bones: Vec<usize>,
}

impl SliderConstraint {
    pub(crate) fn from_data(
        data_index: usize,
        data: &SliderConstraintData,
        skeleton_data: &SkeletonData,
    ) -> Self {
        let animation_bones = data
            .animation(skeleton_data)
            .map(|a| a.bones().to_vec())
            .unwrap_or_default();
        Self {
            data_index,
            bone: data.bone,
            pose: Posed::new(SliderConstraintPose::from_data(data)),
            active: true,
            animation_bones,
        }
    }

    /// Borrows the constraint's setup data from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no slider constraint data at this constraint's index.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a SliderConstraintData {
        &skeleton.data.slider_constraints[self.data_index]
    }

    /// Resolves the driver bone in the supplied skeleton, if present.
    pub fn bone<'a>(&self, skeleton: &'a Skeleton) -> Option<&'a Bone> {
        self.bone.and_then(|index| skeleton.bones.get(index))
    }

    /// Selects the driver bone by index, or uses the pose time with `None`. Call
    /// [`Skeleton::update_cache`] to refresh dependencies.
    pub fn set_bone(&mut self, bone: Option<&Bone>) {
        self.bone = bone.map(|b| b.data_index);
    }

    /// Borrows the raw sample time and blend weight targeted by animation tracks.
    pub fn pose(&self) -> &SliderConstraintPose {
        self.pose.raw()
    }

    /// Borrows the raw slider parameters mutably.
    pub fn pose_mut(&mut self) -> &mut SliderConstraintPose {
        self.pose.raw_mut()
    }

    /// Borrows the slider parameters as applied during constraint evaluation.
    pub fn applied(&self) -> &SliderConstraintPose {
        self.pose.applied()
    }

    /// Borrows the applied slider parameters mutably. Edits the raw pose when unconstrained.
    pub fn applied_mut(&mut self) -> &mut SliderConstraintPose {
        self.pose.applied_mut()
    }

    #[inline]
    pub(crate) fn pose_mut_for(&mut self, applied_pose: bool) -> &mut SliderConstraintPose {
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

    /// Returns the raw animation sample time in seconds.
    pub fn time(&self) -> f32 {
        self.pose.raw().time
    }

    /// Sets the raw animation sample time in seconds for a slider driven by its pose.
    pub fn set_time(&mut self, time: f32) {
        self.pose.raw_mut().time = time;
    }

    /// Returns the applied sample time in seconds, including bone-driven time mapping.
    pub fn applied_time(&self) -> f32 {
        self.pose.applied().time
    }

    /// Returns the raw weight of the sampled pose.
    pub fn mix(&self) -> f32 {
        self.pose.raw().mix
    }

    /// Sets the raw weight of the sampled pose.
    pub fn set_mix(&mut self, mix: f32) {
        self.pose.raw_mut().mix = mix;
    }

    /// Returns the applied weight of the sampled pose.
    pub fn applied_mix(&self) -> f32 {
        self.pose.applied().mix
    }

    /// Returns the active flag used when evaluating this constraint.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Overrides the active flag until the next cache rebuild.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    pub(crate) fn setup_pose(&mut self, data: &SkeletonData) {
        let Some(d) = data.slider_constraints.get(self.data_index) else {
            self.pose.raw_mut().time = 0.0;
            self.pose.raw_mut().mix = 0.0;
            self.pose.reset_constrained();
            return;
        };
        let p = self.pose.raw_mut();
        p.time = d.setup_time;
        p.mix = d.setup_mix;
        self.pose.reset_constrained();
    }
}

pub(super) fn apply(skeleton: &mut Skeleton, constraint_index: usize) -> bool {
    if constraint_index >= skeleton.slider_constraints.len() {
        return false;
    }

    let (data_index, bone, pose) = {
        let c = &skeleton.slider_constraints[constraint_index];
        (c.data_index, c.bone, *c.applied())
    };
    if pose.mix == 0.0 {
        return false;
    }

    let skeleton_data = Arc::clone(&skeleton.data);
    let (looped, additive, local, property, property_offset, offset, scale, animation) = {
        let Some(data) = skeleton_data.slider_constraints.get(data_index) else {
            return false;
        };
        let Some(animation) = data.animation(skeleton_data.as_ref()) else {
            return false;
        };
        (
            data.looped,
            data.additive,
            data.local,
            data.property,
            data.property_offset,
            data.offset,
            data.scale,
            Arc::clone(animation),
        )
    };
    let animation_duration = animation.duration();

    let mut time_to_apply = pose.time;
    if let (Some(bone_index), Some(property)) = (bone, property) {
        let Some(b) = skeleton.bones.get(bone_index) else {
            return false;
        };
        if !b.active {
            return false;
        }

        if local && b.local_epoch == skeleton.update_epoch {
            skeleton.update_applied_transform(bone_index);
            skeleton.bones[bone_index].local_epoch = 0;
        }

        let sx = skeleton.scale_x;
        let sy = skeleton.effective_scale_y();
        let b = &skeleton.bones[bone_index];
        let bp = b.applied();

        let property_value = match property {
            TransformProperty::Rotate => {
                if local {
                    bp.rotation
                } else {
                    let mut value = atan2_degrees(b.c / sy, b.a / sx);
                    if value < 0.0 {
                        value += 360.0;
                    }
                    value
                }
            }
            TransformProperty::X => {
                if local {
                    bp.x
                } else {
                    b.world_x / sx
                }
            }
            TransformProperty::Y => {
                if local {
                    bp.y
                } else {
                    b.world_y / sy
                }
            }
            TransformProperty::ScaleX => {
                if local {
                    bp.scale_x
                } else {
                    let a = b.a / sx;
                    let c = b.c / sy;
                    (a * a + c * c).sqrt()
                }
            }
            TransformProperty::ScaleY => {
                if local {
                    bp.scale_y
                } else {
                    let bb = b.b / sx;
                    let d = b.d / sy;
                    (bb * bb + d * d).sqrt()
                }
            }
            TransformProperty::ShearY => {
                if local {
                    bp.shear_y
                } else {
                    ((b.d / sy).atan2(b.b / sx) - (b.c / sy).atan2(b.a / sx)).to_degrees() - 90.0
                }
            }
        };

        // Match upstream `Slider.cpp:118-124`:
        // - Looped uses signed remainder `duration + (t % duration)` (so `-0.25 % 1.0 + 1.0 = 0.75`).
        // - Zero duration clamps looped time cleanly to `0.0` instead of `NaN`.
        // - Writes computed time back to `applied().time` so callers & oracles observe it.
        time_to_apply = offset + (property_value - property_offset) * scale;
        if looped {
            if animation_duration > 0.0 {
                time_to_apply = animation_duration + (time_to_apply % animation_duration);
            } else {
                time_to_apply = 0.0;
            }
        } else if time_to_apply < 0.0 {
            time_to_apply = 0.0;
        }
        skeleton.slider_constraints[constraint_index]
            .applied_mut()
            .time = time_to_apply;
    }

    let animation_bones =
        std::mem::take(&mut skeleton.slider_constraints[constraint_index].animation_bones);
    for &bone_index in &animation_bones {
        skeleton.bone_modify_local(bone_index);
    }

    animation.apply(
        skeleton,
        time_to_apply,
        time_to_apply,
        looped,
        None,
        pose.mix,
        MixFrom::Current,
        additive,
        false,
        true,
    );

    skeleton.slider_constraints[constraint_index].animation_bones = animation_bones;
    true
}

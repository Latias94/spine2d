use crate::{BoneData, Inherit};

use super::posed::Posed;
use super::{Skeleton, atan2_degrees, cos_f32, degrees_to_radians, sin_f32, sqrt_f32};

/// Parent-relative transform of a [`Bone`], used for both its raw and applied poses.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BoneLocalPose {
    /// X translation relative to the parent in skeleton units.
    pub x: f32,
    /// Y translation relative to the parent in skeleton units.
    pub y: f32,
    /// Local rotation in degrees.
    pub rotation: f32,
    /// Local X scale multiplier.
    pub scale_x: f32,
    /// Local Y scale multiplier.
    pub scale_y: f32,
    /// X-axis shear angle in degrees.
    pub shear_x: f32,
    /// Y-axis shear angle in degrees.
    pub shear_y: f32,
    /// Inheritance rule for the parent transform.
    pub inherit: Inherit,
}

impl BoneLocalPose {
    pub(crate) fn from_data(data: &BoneData) -> Self {
        Self {
            x: data.x,
            y: data.y,
            rotation: data.rotation,
            scale_x: data.scale_x,
            scale_y: data.scale_y,
            shear_x: data.shear_x,
            shear_y: data.shear_y,
            inherit: data.inherit,
        }
    }
}

/// Runtime bone with a local pose and a cached affine world transform.
///
/// For a local point `(x, y)`, the world transform yields `(a*x + b*y + world_x, c*x + d*y +
/// world_y)`.
#[derive(Clone, Debug)]
pub struct Bone {
    pub(crate) data_index: usize,
    pub(crate) parent: Option<usize>,
    pub(crate) active: bool,
    pub(crate) local: Posed<BoneLocalPose>,
    pub(crate) a: f32,
    pub(crate) b: f32,
    pub(crate) c: f32,
    pub(crate) d: f32,
    pub(crate) world_x: f32,
    pub(crate) world_y: f32,
    pub(super) world_epoch: u32,
    pub(super) local_epoch: u32,
}

impl Bone {
    pub(crate) fn from_data(data_index: usize, data: &BoneData) -> Self {
        Self {
            data_index,
            parent: data.parent,
            active: !data.skin_required,
            local: Posed::new(BoneLocalPose::from_data(data)),
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            world_x: 0.0,
            world_y: 0.0,
            world_epoch: 0,
            local_epoch: 0,
        }
    }

    /// Returns the index of the corresponding setup bone in [`crate::SkeletonData::bones`].
    pub fn data_index(&self) -> usize {
        self.data_index
    }

    /// Returns the parent bone's index, or `None` for a root bone.
    pub fn parent_index(&self) -> Option<usize> {
        self.parent
    }

    /// Borrows the parent from the supplied skeleton, if present.
    pub fn parent<'a>(&self, skeleton: &'a Skeleton) -> Option<&'a Bone> {
        self.parent.and_then(|index| skeleton.bones.get(index))
    }

    /// Borrows the setup bone from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no setup bone at this bone's data index.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a BoneData {
        &skeleton.data.bones[self.data_index]
    }

    /// Iterates over direct children of this bone in skeleton order.
    pub fn children<'a>(&self, skeleton: &'a Skeleton) -> impl Iterator<Item = &'a Bone> + 'a {
        skeleton
            .bone_children
            .get(self.data_index)
            .into_iter()
            .flat_map(|children| children.iter().filter_map(|&i| skeleton.bones.get(i)))
    }

    /// Returns the active flag used by animation, constraints, and rendering.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Overrides the active flag until the next [`Skeleton::update_cache`].
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// Raw (unconstrained) local pose.
    pub fn pose(&self) -> &BoneLocalPose {
        self.local.raw()
    }

    /// Mutable access to the raw (unconstrained) local pose.
    pub fn pose_mut(&mut self) -> &mut BoneLocalPose {
        self.local.raw_mut()
    }

    /// Applied local pose (aliases [`Self::pose`] when unconstrained, matching upstream `Posed`).
    pub fn applied(&self) -> &BoneLocalPose {
        self.local.applied()
    }

    /// Mutable access to the applied local pose (mutates raw pose when unconstrained).
    pub fn applied_mut(&mut self) -> &mut BoneLocalPose {
        self.local.applied_mut()
    }

    #[inline]
    pub(crate) fn local_mut_for(&mut self, applied_pose: bool) -> &mut BoneLocalPose {
        self.local.get_mut(applied_pose)
    }

    #[inline]
    pub(crate) fn set_pose_constrained(&mut self, constrained: bool) {
        self.local.set_constrained(constrained);
    }

    #[inline]
    pub(crate) fn reset_constrained_pose(&mut self) {
        self.local.reset_constrained();
        self.local_epoch = 0;
    }

    // Ergonomic raw pose shortcuts
    /// Returns the raw pose's parent transform inheritance rule.
    pub fn inherit(&self) -> Inherit {
        self.local.raw().inherit
    }

    /// Sets the raw inheritance rule used on subsequent transform updates.
    pub fn set_inherit(&mut self, inherit: Inherit) {
        self.local.raw_mut().inherit = inherit;
    }

    /// Returns the raw local X translation in skeleton units.
    pub fn x(&self) -> f32 {
        self.local.raw().x
    }

    /// Sets the raw local X translation in skeleton units.
    pub fn set_x(&mut self, x: f32) {
        self.local.raw_mut().x = x;
    }

    /// Returns the raw local Y translation in skeleton units.
    pub fn y(&self) -> f32 {
        self.local.raw().y
    }

    /// Sets the raw local Y translation in skeleton units.
    pub fn set_y(&mut self, y: f32) {
        self.local.raw_mut().y = y;
    }

    /// Sets both raw local translations in skeleton units.
    pub fn set_position(&mut self, x: f32, y: f32) {
        let p = self.local.raw_mut();
        p.x = x;
        p.y = y;
    }

    /// Returns the raw local rotation in degrees.
    pub fn rotation(&self) -> f32 {
        self.local.raw().rotation
    }

    /// Sets the raw local rotation in degrees.
    pub fn set_rotation(&mut self, rotation: f32) {
        self.local.raw_mut().rotation = rotation;
    }

    /// Returns the raw local X scale multiplier.
    pub fn scale_x(&self) -> f32 {
        self.local.raw().scale_x
    }

    /// Sets the raw local X scale multiplier.
    pub fn set_scale_x(&mut self, scale_x: f32) {
        self.local.raw_mut().scale_x = scale_x;
    }

    /// Returns the raw local Y scale multiplier.
    pub fn scale_y(&self) -> f32 {
        self.local.raw().scale_y
    }

    /// Sets the raw local Y scale multiplier.
    pub fn set_scale_y(&mut self, scale_y: f32) {
        self.local.raw_mut().scale_y = scale_y;
    }

    /// Sets both raw local scales to the same multiplier.
    pub fn set_scale(&mut self, scale: f32) {
        let p = self.local.raw_mut();
        p.scale_x = scale;
        p.scale_y = scale;
    }

    /// Sets independent X and Y scales in the raw local pose.
    pub fn set_scale_xy(&mut self, scale_x: f32, scale_y: f32) {
        let p = self.local.raw_mut();
        p.scale_x = scale_x;
        p.scale_y = scale_y;
    }

    /// Returns the raw X-axis shear angle in degrees.
    pub fn shear_x(&self) -> f32 {
        self.local.raw().shear_x
    }

    /// Sets the raw X-axis shear angle in degrees.
    pub fn set_shear_x(&mut self, shear_x: f32) {
        self.local.raw_mut().shear_x = shear_x;
    }

    /// Returns the raw Y-axis shear angle in degrees.
    pub fn shear_y(&self) -> f32 {
        self.local.raw().shear_y
    }

    /// Sets the raw Y-axis shear angle in degrees.
    pub fn set_shear_y(&mut self, shear_y: f32) {
        self.local.raw_mut().shear_y = shear_y;
    }

    // World matrix getters/setters
    /// Returns the world X component of the local X axis.
    pub fn a(&self) -> f32 {
        self.a
    }

    /// Directly sets the world X component of the local X axis.
    pub fn set_a(&mut self, a: f32) {
        self.a = a;
    }

    /// Returns the world X component of the local Y axis.
    pub fn b(&self) -> f32 {
        self.b
    }

    /// Directly sets the world X component of the local Y axis.
    pub fn set_b(&mut self, b: f32) {
        self.b = b;
    }

    /// Returns the world Y component of the local X axis.
    pub fn c(&self) -> f32 {
        self.c
    }

    /// Directly sets the world Y component of the local X axis.
    pub fn set_c(&mut self, c: f32) {
        self.c = c;
    }

    /// Returns the world Y component of the local Y axis.
    pub fn d(&self) -> f32 {
        self.d
    }

    /// Directly sets the world Y component of the local Y axis.
    pub fn set_d(&mut self, d: f32) {
        self.d = d;
    }

    /// Returns the bone origin's world X coordinate.
    pub fn world_x(&self) -> f32 {
        self.world_x
    }

    /// Directly sets the bone origin's world X coordinate.
    pub fn set_world_x(&mut self, world_x: f32) {
        self.world_x = world_x;
    }

    /// Returns the bone origin's world Y coordinate.
    pub fn world_y(&self) -> f32 {
        self.world_y
    }

    /// Directly sets the bone origin's world Y coordinate.
    pub fn set_world_y(&mut self, world_y: f32) {
        self.world_y = world_y;
    }

    /// Returns the world angle of the transformed X axis in degrees.
    pub fn world_rotation_x(&self) -> f32 {
        atan2_degrees(self.c, self.a)
    }

    /// Returns the world angle of the transformed Y axis in degrees.
    pub fn world_rotation_y(&self) -> f32 {
        atan2_degrees(self.d, self.b)
    }

    /// Returns the length of the transformed X axis, including inherited scale.
    pub fn world_scale_x(&self) -> f32 {
        sqrt_f32(self.a * self.a + self.c * self.c)
    }

    /// Returns the length of the transformed Y axis, including inherited scale.
    pub fn world_scale_y(&self) -> f32 {
        sqrt_f32(self.b * self.b + self.d * self.d)
    }

    /// Converts a world point to bone-local coordinates using the inverse world transform.
    /// Requires a nonsingular transform for finite results.
    pub fn world_to_local(&self, world_x: f32, world_y: f32) -> (f32, f32) {
        let det = self.a * self.d - self.b * self.c;
        let x = world_x - self.world_x;
        let y = world_y - self.world_y;
        (
            (x * self.d - y * self.b) / det,
            (y * self.a - x * self.c) / det,
        )
    }

    /// Transforms a bone-local point into world coordinates.
    pub fn local_to_world(&self, local_x: f32, local_y: f32) -> (f32, f32) {
        (
            local_x * self.a + local_y * self.b + self.world_x,
            local_x * self.c + local_y * self.d + self.world_y,
        )
    }

    /// Converts a world point into the parent's local space. For a root bone, returns the input
    /// point.
    pub fn world_to_parent(&self, skeleton: &Skeleton, world_x: f32, world_y: f32) -> (f32, f32) {
        match self.parent.and_then(|index| skeleton.bones.get(index)) {
            Some(parent) => parent.world_to_local(world_x, world_y),
            None => (world_x, world_y),
        }
    }

    /// Transforms a point from the parent's local space. For a root bone, returns the input point.
    pub fn parent_to_world(&self, skeleton: &Skeleton, parent_x: f32, parent_y: f32) -> (f32, f32) {
        match self.parent.and_then(|index| skeleton.bones.get(index)) {
            Some(parent) => parent.local_to_world(parent_x, parent_y),
            None => (parent_x, parent_y),
        }
    }

    /// Converts a world rotation angle to local rotation in degrees using the applied pose and
    /// basis.
    pub fn world_to_local_rotation(&self, world_rotation: f32) -> f32 {
        let applied = self.applied();
        let world_rotation = degrees_to_radians(world_rotation);
        let sin_rot = sin_f32(world_rotation);
        let cos_rot = cos_f32(world_rotation);
        atan2_degrees(
            self.a * sin_rot - self.c * cos_rot,
            self.d * cos_rot - self.b * sin_rot,
        ) + applied.rotation
            - applied.shear_x
    }

    /// Converts a local rotation angle to world rotation in degrees using the applied pose and
    /// basis.
    pub fn local_to_world_rotation(&self, local_rotation: f32) -> f32 {
        let applied = self.applied();
        let local_rotation =
            degrees_to_radians(local_rotation - applied.rotation - applied.shear_x);
        let sin_rot = sin_f32(local_rotation);
        let cos_rot = cos_f32(local_rotation);
        atan2_degrees(
            cos_rot * self.c + sin_rot * self.d,
            cos_rot * self.a + sin_rot * self.b,
        )
    }

    /// Rotates the cached world axes by `degrees` around the bone origin. The local pose is
    /// preserved.
    pub fn rotate_world(&mut self, degrees: f32) {
        let degrees = degrees_to_radians(degrees);
        let sin_rot = sin_f32(degrees);
        let cos_rot = cos_f32(degrees);
        let ra = self.a;
        let rb = self.b;
        self.a = cos_rot * ra - sin_rot * self.c;
        self.b = cos_rot * rb - sin_rot * self.d;
        self.c = sin_rot * ra + cos_rot * self.c;
        self.d = sin_rot * rb + cos_rot * self.d;
    }
}

#[derive(Copy, Clone, Debug)]
struct ParentTransform {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    world_x: f32,
    world_y: f32,
}

impl ParentTransform {
    fn from_bone(bone: &Bone) -> Self {
        Self {
            a: bone.a,
            b: bone.b,
            c: bone.c,
            d: bone.d,
            world_x: bone.world_x,
            world_y: bone.world_y,
        }
    }
}

fn update_world_transform_root(bone: &mut Bone, x: f32, y: f32, scale_x: f32, scale_y: f32) {
    let p = *bone.applied();
    let rotation_x = degrees_to_radians(p.rotation + p.shear_x);
    let rotation_y = degrees_to_radians(p.rotation + 90.0 + p.shear_y);
    let la = cos_f32(rotation_x) * p.scale_x;
    let lb = cos_f32(rotation_y) * p.scale_y;
    let lc = sin_f32(rotation_x) * p.scale_x;
    let ld = sin_f32(rotation_y) * p.scale_y;

    bone.a = la * scale_x;
    bone.b = lb * scale_x;
    bone.c = lc * scale_y;
    bone.d = ld * scale_y;
    bone.world_x = p.x * scale_x + x;
    bone.world_y = p.y * scale_y + y;
}

fn update_world_transform_child(
    bone: &mut Bone,
    skeleton_scale_x: f32,
    skeleton_scale_y: f32,
    parent: &ParentTransform,
) {
    let p = *bone.applied();
    let mut pa = parent.a;
    let mut pb = parent.b;
    let mut pc = parent.c;
    let mut pd = parent.d;

    bone.world_x = pa.mul_add(p.x, pb * p.y) + parent.world_x;
    bone.world_y = pc.mul_add(p.x, pd * p.y) + parent.world_y;

    match p.inherit {
        Inherit::Normal => {
            let rotation_x = degrees_to_radians(p.rotation + p.shear_x);
            let rotation_y = degrees_to_radians(p.rotation + 90.0 + p.shear_y);
            let la = cos_f32(rotation_x) * p.scale_x;
            let lb = cos_f32(rotation_y) * p.scale_y;
            let lc = sin_f32(rotation_x) * p.scale_x;
            let ld = sin_f32(rotation_y) * p.scale_y;

            bone.a = pa.mul_add(la, pb * lc);
            bone.b = pa.mul_add(lb, pb * ld);
            bone.c = pc.mul_add(la, pd * lc);
            bone.d = pc.mul_add(lb, pd * ld);
        }
        Inherit::OnlyTranslation => {
            let rotation_x = degrees_to_radians(p.rotation + p.shear_x);
            let rotation_y = degrees_to_radians(p.rotation + 90.0 + p.shear_y);
            bone.a = cos_f32(rotation_x) * p.scale_x * skeleton_scale_x;
            bone.b = cos_f32(rotation_y) * p.scale_y * skeleton_scale_x;
            bone.c = sin_f32(rotation_x) * p.scale_x * skeleton_scale_y;
            bone.d = sin_f32(rotation_y) * p.scale_y * skeleton_scale_y;
        }
        Inherit::NoRotationOrReflection => {
            let sx = if skeleton_scale_x.abs() > 1.0e-12 {
                1.0 / skeleton_scale_x
            } else {
                0.0
            };
            let sy = if skeleton_scale_y.abs() > 1.0e-12 {
                1.0 / skeleton_scale_y
            } else {
                0.0
            };
            pa *= sx;
            pc *= sy;

            let mut s = pa * pa + pc * pc;
            let prx;
            if s > 1.0e-10 {
                s = (pa * pd * sy - pb * sx * pc).abs() / s;
                pb = pc * s;
                pd = pa * s;
                prx = atan2_degrees(pc, pa);
            } else {
                pa = 0.0;
                pc = 0.0;
                prx = 90.0 - atan2_degrees(pd, pb);
            }

            let rotation_x = degrees_to_radians(p.rotation + p.shear_x - prx);
            let rotation_y = degrees_to_radians(p.rotation + p.shear_y - prx + 90.0);
            let la = cos_f32(rotation_x) * p.scale_x;
            let lb = cos_f32(rotation_y) * p.scale_y;
            let lc = sin_f32(rotation_x) * p.scale_x;
            let ld = sin_f32(rotation_y) * p.scale_y;

            bone.a = pa.mul_add(la, -(pb * lc)) * skeleton_scale_x;
            bone.b = pa.mul_add(lb, -(pb * ld)) * skeleton_scale_x;
            bone.c = pc.mul_add(la, pd * lc) * skeleton_scale_y;
            bone.d = pc.mul_add(lb, pd * ld) * skeleton_scale_y;
        }
        Inherit::NoScale | Inherit::NoScaleOrReflection => {
            let rotation = degrees_to_radians(p.rotation);
            let cos = cos_f32(rotation);
            let sin = sin_f32(rotation);

            let (za, zc) = if skeleton_scale_x == 0.0 || skeleton_scale_y == 0.0 {
                (cos, sin)
            } else {
                let raw_za = (pa * cos + pb * sin) / skeleton_scale_x;
                let raw_zc = (pc * cos + pd * sin) / skeleton_scale_y;
                let len_sq = raw_za * raw_za + raw_zc * raw_zc;
                if len_sq.is_finite() && len_sq > 1.0e-24 {
                    let s = 1.0 / sqrt_f32(len_sq);
                    (raw_za * s, raw_zc * s)
                } else {
                    (cos, sin)
                }
            };

            let mut zb = -zc;
            let mut zd = za;
            if matches!(p.inherit, Inherit::NoScale) {
                let det = pa * pd - pb * pc;
                let flip = (det < 0.0) != ((skeleton_scale_x < 0.0) != (skeleton_scale_y < 0.0));
                if flip {
                    zb = -zb;
                    zd = -zd;
                }
            }

            let shear_x = degrees_to_radians(p.shear_x);
            let shear_y = degrees_to_radians(90.0 + p.shear_y);
            let la = cos_f32(shear_x) * p.scale_x;
            let lb = cos_f32(shear_y) * p.scale_y;
            let lc = sin_f32(shear_x) * p.scale_x;
            let ld = sin_f32(shear_y) * p.scale_y;

            bone.a = za.mul_add(la, zb * lc) * skeleton_scale_x;
            bone.b = za.mul_add(lb, zb * ld) * skeleton_scale_x;
            bone.c = zc.mul_add(la, zd * lc) * skeleton_scale_y;
            bone.d = zc.mul_add(lb, zd * ld) * skeleton_scale_y;
        }
    }
}

pub(super) fn modify_world(skeleton: &mut Skeleton, bone_index: usize) {
    if bone_index >= skeleton.bones.len() {
        return;
    }
    let epoch = skeleton.update_epoch;
    skeleton.bones[bone_index].world_epoch = epoch;
    skeleton.bones[bone_index].local_epoch = epoch;
    reset_world_children_if_updated(skeleton, bone_index, epoch);
}

pub(super) fn update_world_transform(skeleton: &mut Skeleton, bone_index: usize) {
    if bone_index >= skeleton.bones.len() {
        return;
    }
    if !skeleton.bones[bone_index].active {
        return;
    }
    if skeleton.bones[bone_index].world_epoch == skeleton.update_epoch {
        return;
    }
    if skeleton.bones[bone_index].local_epoch == skeleton.update_epoch {
        update_applied_transform(skeleton, bone_index);
        skeleton.bones[bone_index].local_epoch = 0;
    }

    let parent_index = skeleton.bones[bone_index].parent;
    let skeleton_scale_y = skeleton.effective_scale_y();
    if let Some(parent_index) = parent_index {
        if parent_index >= skeleton.bones.len() || !skeleton.bones[parent_index].active {
            return;
        }
        let parent = ParentTransform::from_bone(&skeleton.bones[parent_index]);
        update_world_transform_child(
            &mut skeleton.bones[bone_index],
            skeleton.scale_x,
            skeleton_scale_y,
            &parent,
        );
    } else {
        update_world_transform_root(
            &mut skeleton.bones[bone_index],
            skeleton.x,
            skeleton.y,
            skeleton.scale_x,
            skeleton_scale_y,
        );
    }

    skeleton.bones[bone_index].world_epoch = skeleton.update_epoch;
}

pub(super) fn modify_local(skeleton: &mut Skeleton, bone_index: usize) {
    if bone_index >= skeleton.bones.len() {
        return;
    }
    let epoch = skeleton.update_epoch;
    if skeleton.bones[bone_index].local_epoch == epoch {
        update_applied_transform(skeleton, bone_index);
    }
    skeleton.bones[bone_index].local_epoch = 0;
    skeleton.bones[bone_index].world_epoch = 0;
    reset_world_children_if_updated(skeleton, bone_index, epoch);
}

pub(super) fn update_applied_transform(skeleton: &mut Skeleton, bone_index: usize) {
    if bone_index >= skeleton.bones.len() {
        return;
    }

    let (a, b, c0, d, wx, wy, parent, inherit) = {
        let bone = &skeleton.bones[bone_index];
        (
            bone.a,
            bone.b,
            bone.c,
            bone.d,
            bone.world_x,
            bone.world_y,
            bone.parent,
            bone.applied().inherit,
        )
    };
    let skeleton_scale_y = skeleton.effective_scale_y();

    if parent.is_none() {
        let sxi = 1.0 / skeleton.scale_x;
        let syi = 1.0 / skeleton_scale_y;
        let (arotation, ascale_x, ascale_y, ashear_x, ashear_y) =
            decompose_local_with_rotation(a * sxi, b * sxi, c0 * syi, d * syi, 0.0);
        let bone = &mut skeleton.bones[bone_index];
        let applied = bone.applied_mut();
        applied.x = (wx - skeleton.x) * sxi;
        applied.y = (wy - skeleton.y) * syi;
        applied.rotation = arotation;
        applied.scale_x = ascale_x;
        applied.scale_y = ascale_y;
        applied.shear_x = ashear_x;
        applied.shear_y = ashear_y;
        bone.local_epoch = 0;
        bone.world_epoch = skeleton.update_epoch;
        return;
    }

    let parent_index = parent.unwrap();
    let (mut pa, pb, mut pc, pd, pwx, pwy) = {
        let p = &skeleton.bones[parent_index];
        (p.a, p.b, p.c, p.d, p.world_x, p.world_y)
    };
    let pad = pa * pd - pb * pc;
    let pid = 1.0 / pad;
    let ia = pd * pid;
    let ib = pb * pid;
    let ic = pc * pid;
    let id = pa * pid;

    let dx = wx - pwx;
    let dy = wy - pwy;
    let ax = dx * ia - dy * ib;
    let ay = dy * id - dx * ic;

    let (arotation, ascale_x, ascale_y, ashear_x, ashear_y) = match inherit {
        Inherit::Normal => {
            let ra = ia * a - ib * c0;
            let rb = ia * b - ib * d;
            let rc = id * c0 - ic * a;
            let rd = id * d - ic * b;
            decompose_local_with_rotation(ra, rb, rc, rd, 0.0)
        }
        Inherit::OnlyTranslation => {
            let sxi = 1.0 / skeleton.scale_x;
            let syi = 1.0 / skeleton_scale_y;
            decompose_local_with_rotation(a * sxi, b * sxi, c0 * syi, d * syi, 0.0)
        }
        Inherit::NoRotationOrReflection => {
            let sxi = 1.0 / skeleton.scale_x;
            let syi = 1.0 / skeleton_scale_y;
            pa *= sxi;
            pc *= syi;
            let wa = a * sxi;
            let wb = b * sxi;
            let wc = c0 * syi;
            let wd = d * syi;
            let s = 1.0 / (pa * pa + pc * pc);
            let det = 1.0 / (pad * sxi * syi).abs();
            decompose_local_with_rotation(
                (pa * wa + pc * wc) * s,
                (pa * wb + pc * wd) * s,
                (pa * wc - pc * wa) * det,
                (pa * wd - pc * wb) * det,
                atan2_degrees(pc, pa),
            )
        }
        Inherit::NoScale | Inherit::NoScaleOrReflection => {
            let sxi = 1.0 / skeleton.scale_x;
            let syi = 1.0 / skeleton_scale_y;
            let wa = a * sxi;
            let wb = b * sxi;
            let wc = c0 * syi;
            let wd = d * syi;
            let mut tx = pd * a - pb * c0;
            let mut ty = pa * c0 - pc * a;
            if pad < 0.0 {
                tx = -tx;
                ty = -ty;
            }
            let rotation = atan2_degrees(ty, tx);
            let r = degrees_to_radians(rotation);
            let cos_r = cos_f32(r);
            let sin_r = sin_f32(r);
            let (za, zc) = if skeleton.scale_x == 0.0 || skeleton_scale_y == 0.0 {
                (cos_r, sin_r)
            } else {
                let raw_za = (pa * cos_r + pb * sin_r) * sxi;
                let raw_zc = (pc * cos_r + pd * sin_r) * syi;
                let len_sq = raw_za * raw_za + raw_zc * raw_zc;
                if len_sq.is_finite() && len_sq > 1.0e-24 {
                    let s = 1.0 / sqrt_f32(len_sq);
                    (raw_za * s, raw_zc * s)
                } else {
                    (cos_r, sin_r)
                }
            };
            let si = if inherit == Inherit::NoScale
                && (pad < 0.0) != ((skeleton.scale_x < 0.0) != (skeleton_scale_y < 0.0))
            {
                -1.0
            } else {
                1.0
            };
            let (shear_x, scale_x, scale_y, shear_y) = decompose_local(
                za * wa + zc * wc,
                za * wb + zc * wd,
                (za * wc - zc * wa) * si,
                (za * wd - zc * wb) * si,
            );
            (rotation, scale_x, scale_y, shear_x, shear_y)
        }
    };

    let bone = &mut skeleton.bones[bone_index];
    let applied = bone.applied_mut();
    applied.x = ax;
    applied.y = ay;
    applied.rotation = arotation;
    applied.scale_x = ascale_x;
    applied.scale_y = ascale_y;
    applied.shear_x = ashear_x;
    applied.shear_y = ashear_y;
    bone.local_epoch = 0;
    bone.world_epoch = skeleton.update_epoch;
}

/// Aligns with upstream U1 (`b1324d8d8` `BonePose::resetWorld`) iteratively with zero steady-state
/// heap allocation and zero stack-overflow risk on deep bone chains: preserves world-modified
/// child transforms into local pose before clearing `world_epoch`.
fn reset_world_children_if_updated(skeleton: &mut Skeleton, bone_index: usize, epoch: u32) {
    let mut stack = std::mem::take(&mut skeleton.world_reset_stack);
    stack.clear();
    if let Some(children) = skeleton.bone_children.get(bone_index) {
        stack.extend(children.iter().rev().copied());
    }
    while let Some(child) = stack.pop() {
        if child >= skeleton.bones.len() {
            continue;
        }
        if skeleton.bones[child].world_epoch == epoch {
            if skeleton.bones[child].local_epoch == epoch {
                update_applied_transform(skeleton, child);
            }
            skeleton.bones[child].world_epoch = 0;
            if let Some(grandchildren) = skeleton.bone_children.get(child) {
                stack.extend(grandchildren.iter().rev().copied());
            }
        }
    }
    skeleton.world_reset_stack = stack;
}

fn decompose_local(ra: f32, rb: f32, rc: f32, rd: f32) -> (f32, f32, f32, f32) {
    let x = ra * ra + rc * rc;
    let y = rb * rb + rd * rd;
    let (shear_x, scale_x) = if x > 1.0e-10 {
        (atan2_degrees(rc, ra), sqrt_f32(x))
    } else {
        (0.0, 0.0)
    };
    let mut scale_y = sqrt_f32(y);
    let shear_y = if y > 1.0e-10 {
        let mut value = atan2_degrees(rd, rb);
        if ra * rd - rb * rc < 0.0 {
            scale_y = -scale_y;
            value += 90.0;
        } else {
            value -= 90.0;
        }
        if value > 180.0 {
            value -= 360.0;
        } else if value <= -180.0 {
            value += 360.0;
        }
        value
    } else {
        0.0
    };
    (shear_x, scale_x, scale_y, shear_y)
}

fn decompose_local_with_rotation(
    ra: f32,
    rb: f32,
    rc: f32,
    rd: f32,
    rotation_offset: f32,
) -> (f32, f32, f32, f32, f32) {
    let x = ra * ra + rc * rc;
    let y = rb * rb + rd * rd;
    if x > 1.0e-10 {
        let r = atan2_degrees(rc, ra);
        let rotation = r + rotation_offset;
        let scale_x = sqrt_f32(x);
        let mut scale_y = sqrt_f32(y);
        let shear_y = if y > 1.0e-10 {
            let mut value = atan2_degrees(rd, rb);
            if ra * rd - rb * rc < 0.0 {
                scale_y = -scale_y;
                value += 90.0 - r;
            } else {
                value -= 90.0 + r;
            }
            if value > 180.0 {
                value -= 360.0;
            } else if value <= -180.0 {
                value += 360.0;
            }
            value
        } else {
            0.0
        };
        (rotation, scale_x, scale_y, 0.0, shear_y)
    } else {
        let scale_y = sqrt_f32(y);
        let rotation = if y > 1.0e-10 {
            atan2_degrees(rd, rb) - 90.0 + rotation_offset
        } else {
            rotation_offset
        };
        (rotation, 0.0, scale_y, 0.0, 0.0)
    }
}

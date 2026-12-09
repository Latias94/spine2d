use crate::{
    AttachmentData, MeshVertices, PathAttachmentData, PathConstraintData, PositionMode, RotateMode,
    SkeletonData, SpacingMode,
};

use super::posed::Posed;
use super::{Skeleton, Slot, vertices::compute_attachment_world_vertices, wrap_pi};

/// Keyable position, spacing, and blend weights of an active path constraint.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PathConstraintPose {
    /// Starting distance or fraction along the path, in the configured position mode's units.
    pub position: f32,
    /// Distance or fraction between samples, in the configured spacing mode's units.
    pub spacing: f32,
    /// Blend weight of the rotations derived from the path.
    pub mix_rotate: f32,
    /// Blend weight of the X translations derived from the path.
    pub mix_x: f32,
    /// Blend weight of the Y translations derived from the path.
    pub mix_y: f32,
}

impl PathConstraintPose {
    pub(crate) fn from_data(data: &PathConstraintData) -> Self {
        Self {
            position: data.position,
            spacing: data.spacing,
            mix_rotate: data.mix_rotate,
            mix_x: data.mix_x,
            mix_y: data.mix_y,
        }
    }
}

/// Runtime solver that poses a bone chain along an attachment path.
#[derive(Clone, Debug)]
pub struct PathConstraint {
    pub(crate) data_index: usize,
    pub(crate) bones: Vec<usize>,
    pub(crate) target: usize,
    pub(crate) pose: Posed<PathConstraintPose>,
    pub(crate) active: bool,
}

impl PathConstraint {
    pub(crate) fn from_data(data_index: usize, data: &PathConstraintData) -> Self {
        Self {
            data_index,
            bones: data.bones.clone(),
            target: data.target,
            pose: Posed::new(PathConstraintPose::from_data(data)),
            active: true,
        }
    }

    /// Borrows the constraint's setup data from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if `skeleton` has no path constraint data at this constraint's index.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> &'a PathConstraintData {
        &skeleton.data.path_constraints[self.data_index]
    }

    /// Returns the bone indices in the order they follow the path.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Borrows the bone chain mutably. Call [`Skeleton::update_cache`] after changing it.
    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    /// Borrows the slot whose current attachment supplies the path.
    ///
    /// # Panics
    ///
    /// Panics if the target slot index is out of range for `skeleton`.
    pub fn slot<'a>(&self, skeleton: &'a Skeleton) -> &'a Slot {
        &skeleton.slots[self.target]
    }

    /// Selects the slot supplying the path. Call [`Skeleton::update_cache`] to refresh
    /// dependencies.
    pub fn set_slot(&mut self, slot: &Slot) {
        self.target = slot.data_index;
    }

    /// Borrows the raw path parameters targeted by animation tracks.
    pub fn pose(&self) -> &PathConstraintPose {
        self.pose.raw()
    }

    /// Borrows the raw path parameters mutably.
    pub fn pose_mut(&mut self) -> &mut PathConstraintPose {
        self.pose.raw_mut()
    }

    /// Borrows the parameters used by the solver. Aliases [`Self::pose`] when unconstrained.
    pub fn applied(&self) -> &PathConstraintPose {
        self.pose.applied()
    }

    /// Borrows the solver parameters mutably. Edits the raw pose when unconstrained.
    pub fn applied_mut(&mut self) -> &mut PathConstraintPose {
        self.pose.applied_mut()
    }

    #[inline]
    pub(crate) fn pose_mut_for(&mut self, applied_pose: bool) -> &mut PathConstraintPose {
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

    /// Returns the raw starting position in the units selected by
    /// [`PathConstraintData::position_mode`].
    pub fn position(&self) -> f32 {
        self.pose.raw().position
    }

    /// Sets the raw starting position in the configured position mode's units.
    pub fn set_position(&mut self, v: f32) {
        self.pose.raw_mut().position = v;
    }

    /// Returns the raw spacing in the units selected by [`PathConstraintData::spacing_mode`].
    pub fn spacing(&self) -> f32 {
        self.pose.raw().spacing
    }

    /// Sets the raw spacing in the configured spacing mode's units.
    pub fn set_spacing(&mut self, v: f32) {
        self.pose.raw_mut().spacing = v;
    }

    /// Returns the raw weight for applying the path's rotation.
    pub fn mix_rotate(&self) -> f32 {
        self.pose.raw().mix_rotate
    }

    /// Sets the raw rotation weight.
    pub fn set_mix_rotate(&mut self, v: f32) {
        self.pose.raw_mut().mix_rotate = v;
    }

    /// Returns the raw weight for following the path along X.
    pub fn mix_x(&self) -> f32 {
        self.pose.raw().mix_x
    }

    /// Sets the raw X translation weight.
    pub fn set_mix_x(&mut self, v: f32) {
        self.pose.raw_mut().mix_x = v;
    }

    /// Returns the raw weight for following the path along Y.
    pub fn mix_y(&self) -> f32 {
        self.pose.raw().mix_y
    }

    /// Sets the raw Y translation weight.
    pub fn set_mix_y(&mut self, v: f32) {
        self.pose.raw_mut().mix_y = v;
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

#[derive(Clone, Debug, Default)]
pub(super) struct PathConstraintScratch {
    pub(super) spaces: Vec<f32>,
    pub(super) positions: Vec<f32>,
    pub(super) world: Vec<f32>,
    pub(super) curves: Vec<f32>,
    pub(super) lengths: Vec<f32>,
}

pub(super) fn estimate_path_attachment_scratch_capacities(
    data: &SkeletonData,
    target_slot_index: usize,
) -> (usize, usize) {
    let mut max_world_floats = 8usize;
    let mut max_curves = 0usize;

    for skin in &data.skins {
        let Some(slot_map) = skin.attachments.get(&target_slot_index) else {
            continue;
        };
        for attachment in slot_map.values() {
            let AttachmentData::Path(path) = attachment.as_ref() else {
                continue;
            };
            let vertices_length = path.vertices.world_vertices_len();
            if vertices_length < 6 {
                continue;
            }
            if path.constant_speed {
                let world_floats = if path.closed {
                    vertices_length + 2
                } else {
                    vertices_length.saturating_sub(4)
                };
                max_world_floats = max_world_floats.max(world_floats);
                let curves = if path.closed {
                    vertices_length / 6
                } else {
                    (vertices_length / 6).saturating_sub(1)
                };
                max_curves = max_curves.max(curves);
            } else {
                max_world_floats = max_world_floats.max(8);
            }
        }
    }

    (max_world_floats, max_curves)
}

pub(super) fn apply(skeleton: &mut Skeleton, constraint_index: usize) -> bool {
    const EPSILON: f32 = 1.0e-5;

    if constraint_index >= skeleton.path_constraints.len()
        || constraint_index >= skeleton.path_constraint_scratch.len()
    {
        return false;
    }

    let (data_index, target, pose, bone_count) = {
        let c = &skeleton.path_constraints[constraint_index];
        (c.data_index, c.target, *c.applied(), c.bones.len())
    };

    if pose.mix_rotate == 0.0 && pose.mix_x == 0.0 && pose.mix_y == 0.0 {
        return false;
    }
    if bone_count == 0 {
        return false;
    }

    let (rotate_mode, spacing_mode, position_mode, data_offset_rotation) = {
        let Some(data) = skeleton.data.path_constraints.get(data_index) else {
            return false;
        };
        (
            data.rotate_mode,
            data.spacing_mode,
            data.position_mode,
            data.offset_rotation,
        )
    };

    let tangents = rotate_mode == RotateMode::Tangent;
    let scale = rotate_mode == RotateMode::ChainScale;
    let spaces_count = if tangents { bone_count } else { bone_count + 1 };

    let bones = std::mem::take(&mut skeleton.path_constraints[constraint_index].bones);
    let mut scratch = std::mem::take(&mut skeleton.path_constraint_scratch[constraint_index]);

    // Hold Arc<AttachmentData> clone so we can mutate skeleton bones freely during the loop.
    let path_arc = skeleton
        .slots
        .get(target)
        .and_then(|s| s.applied().attachment_arc().cloned());

    let applied = 'applied: {
        let Some(att_arc) = path_arc.as_ref() else {
            break 'applied false;
        };
        let AttachmentData::Path(path) = att_arc.as_ref() else {
            break 'applied false;
        };

        scratch.spaces.resize(spaces_count, 0.0);
        scratch.spaces.fill(0.0);
        scratch.lengths.clear();
        if scale {
            scratch.lengths.resize(bone_count, 0.0);
        }
        let spaces = scratch.spaces.as_mut_slice();
        let lengths = scratch.lengths.as_mut_slice();

        match spacing_mode {
            SpacingMode::Percent => {
                if scale {
                    for i in 0..spaces_count.saturating_sub(1) {
                        let Some(&bone_index) = bones.get(i) else {
                            continue;
                        };
                        let setup_length = skeleton
                            .data
                            .bones
                            .get(bone_index)
                            .map_or(0.0, |b| b.length);
                        let Some(bone) = skeleton.bones.get(bone_index) else {
                            continue;
                        };
                        let x = setup_length * bone.a;
                        let y = setup_length * bone.c;
                        if let Some(out) = lengths.get_mut(i) {
                            *out = (x * x + y * y).sqrt();
                        }
                    }
                }
                for space in spaces.iter_mut().take(spaces_count).skip(1) {
                    *space = pose.spacing;
                }
            }
            SpacingMode::Proportional => {
                let mut sum = 0.0f32;
                let mut i = 0usize;
                let n = spaces_count.saturating_sub(1);
                while i < n {
                    let Some(&bone_index) = bones.get(i) else {
                        i += 1;
                        continue;
                    };
                    let setup_length = skeleton
                        .data
                        .bones
                        .get(bone_index)
                        .map_or(0.0, |b| b.length);
                    if setup_length < EPSILON {
                        if scale && let Some(out) = lengths.get_mut(i) {
                            *out = 0.0;
                        }
                        i += 1;
                        spaces[i] = pose.spacing;
                        continue;
                    }
                    let Some(bone) = skeleton.bones.get(bone_index) else {
                        i += 1;
                        continue;
                    };
                    let x = setup_length * bone.a;
                    let y = setup_length * bone.c;
                    let length = (x * x + y * y).sqrt();
                    if scale && let Some(out) = lengths.get_mut(i) {
                        *out = length;
                    }
                    i += 1;
                    spaces[i] = length;
                    sum += length;
                }
                if sum > 0.0 {
                    let scale_factor = spaces_count as f32 / sum * pose.spacing;
                    for space in spaces.iter_mut().take(spaces_count).skip(1) {
                        *space *= scale_factor;
                    }
                }
            }
            mode => {
                let length_spacing = mode == SpacingMode::Length;
                let mut i = 0usize;
                let n = spaces_count.saturating_sub(1);
                while i < n {
                    let Some(&bone_index) = bones.get(i) else {
                        i += 1;
                        continue;
                    };
                    let setup_length = skeleton
                        .data
                        .bones
                        .get(bone_index)
                        .map_or(0.0, |b| b.length);
                    if setup_length < EPSILON {
                        if scale && let Some(out) = lengths.get_mut(i) {
                            *out = 0.0;
                        }
                        i += 1;
                        spaces[i] = pose.spacing;
                        continue;
                    }
                    let Some(bone) = skeleton.bones.get(bone_index) else {
                        i += 1;
                        continue;
                    };
                    let x = setup_length * bone.a;
                    let y = setup_length * bone.c;
                    let length = (x * x + y * y).sqrt();
                    if scale && let Some(out) = lengths.get_mut(i) {
                        *out = length;
                    }
                    i += 1;
                    spaces[i] = (if length_spacing {
                        setup_length + pose.spacing
                    } else {
                        pose.spacing
                    }) * length
                        / setup_length;
                }
            }
        }

        let positions = compute_path_world_positions(
            skeleton,
            &mut scratch.positions,
            &mut scratch.world,
            &mut scratch.curves,
            target,
            path,
            position_mode,
            spacing_mode,
            spaces_count,
            tangents,
            spaces,
            pose.position,
        );
        if positions.len() < 2 {
            break 'applied false;
        }

        let mut bone_x = positions[0];
        let mut bone_y = positions[1];
        let mut offset_rotation = data_offset_rotation;
        let tip = if offset_rotation == 0.0 {
            rotate_mode == RotateMode::Chain
        } else {
            let deg_rad_reflect = {
                let Some(target_slot) = skeleton.slots.get(target) else {
                    break 'applied false;
                };
                let Some(parent) = skeleton.bones.get(target_slot.bone) else {
                    break 'applied false;
                };
                if parent.a * parent.d - parent.b * parent.c > 0.0 {
                    std::f32::consts::PI / 180.0
                } else {
                    -std::f32::consts::PI / 180.0
                }
            };
            offset_rotation *= deg_rad_reflect;
            false
        };

        let mut applied = false;
        let mut p = 3usize;
        for i in 0..bone_count {
            let Some(&bone_index) = bones.get(i) else {
                p = p.saturating_add(3);
                continue;
            };
            if bone_index >= skeleton.bones.len() {
                p = p.saturating_add(3);
                continue;
            }

            // Upstream U1 (`b1324d8d8`): call `modifyWorld` BEFORE mutating world transform so
            // child bones that already computed world transforms can decompose local transforms
            // against the previous parent matrix.
            skeleton.bone_modify_world(bone_index);

            let (mut a, mut b, mut c0, mut d, world_x, world_y) = {
                let bone = &skeleton.bones[bone_index];
                (bone.a, bone.b, bone.c, bone.d, bone.world_x, bone.world_y)
            };
            let new_world_x = world_x + (bone_x - world_x) * pose.mix_x;
            let new_world_y = world_y + (bone_y - world_y) * pose.mix_y;

            let x = *positions.get(p).unwrap_or(&bone_x);
            let y = *positions.get(p + 1).unwrap_or(&bone_y);
            let dx = x - bone_x;
            let dy = y - bone_y;

            if scale {
                let length = *lengths.get(i).unwrap_or(&0.0);
                if length >= EPSILON {
                    let s = (((dx * dx + dy * dy).sqrt() / length) - 1.0) * pose.mix_rotate + 1.0;
                    a *= s;
                    c0 *= s;
                }
            }

            bone_x = x;
            bone_y = y;

            if pose.mix_rotate > 0.0 {
                let mut r = if tangents {
                    *positions.get(p - 1).unwrap_or(&0.0)
                } else if *spaces.get(i + 1).unwrap_or(&0.0) < EPSILON {
                    *positions.get(p + 2).unwrap_or(&0.0)
                } else {
                    dy.atan2(dx)
                };
                r -= c0.atan2(a);
                if tip {
                    let cos = r.cos();
                    let sin = r.sin();
                    let length = skeleton
                        .data
                        .bones
                        .get(bone_index)
                        .map_or(0.0, |b| b.length);
                    bone_x += (length * (cos * a - sin * c0) - dx) * pose.mix_rotate;
                    bone_y += (length * (sin * a + cos * c0) - dy) * pose.mix_rotate;
                } else {
                    r += offset_rotation;
                }

                let r = wrap_pi(r) * pose.mix_rotate;
                let cos = r.cos();
                let sin = r.sin();
                let rotated_a = cos * a - sin * c0;
                let rotated_b = cos * b - sin * d;
                let rotated_c = sin * a + cos * c0;
                let rotated_d = sin * b + cos * d;
                a = rotated_a;
                b = rotated_b;
                c0 = rotated_c;
                d = rotated_d;
            }

            let bone = &mut skeleton.bones[bone_index];
            bone.world_x = new_world_x;
            bone.world_y = new_world_y;
            bone.a = a;
            bone.b = b;
            bone.c = c0;
            bone.d = d;

            applied = true;
            p += 3;
        }

        applied
    };

    skeleton.path_constraint_scratch[constraint_index] = scratch;
    skeleton.path_constraints[constraint_index].bones = bones;
    applied
}

#[allow(clippy::too_many_arguments)]
fn compute_path_world_positions<'a>(
    skeleton: &Skeleton,
    positions: &'a mut Vec<f32>,
    world: &mut Vec<f32>,
    curves: &mut Vec<f32>,
    target_slot_index: usize,
    path: &PathAttachmentData,
    position_mode: PositionMode,
    spacing_mode: SpacingMode,
    spaces_count: usize,
    tangents: bool,
    spaces: &[f32],
    mut position: f32,
) -> &'a [f32] {
    const EPSILON: f32 = 1.0e-5;
    const NONE: i32 = -1;
    const BEFORE: i32 = -2;
    const AFTER: i32 = -3;

    let closed = path.closed;
    let mut vertices_length = match &path.vertices {
        MeshVertices::Unweighted(v) => v.len() * 2,
        MeshVertices::Weighted(v) => v.len() * 2,
    };
    if vertices_length < 6 || spaces_count == 0 {
        positions.clear();
        return positions.as_slice();
    }

    let output_len = spaces_count * 3 + 2;
    positions.resize(output_len, 0.0);
    positions.fill(0.0);
    let output = positions.as_mut_slice();

    if !path.constant_speed {
        let lengths = path.lengths.as_slice();
        if lengths.is_empty() {
            return positions.as_slice();
        }

        let mut curve_count = (vertices_length / 6) as i32;
        curve_count -= if closed { 1 } else { 2 };
        if curve_count < 0 {
            return positions.as_slice();
        }
        let curve_count_usize = curve_count as usize;
        if curve_count_usize >= lengths.len() {
            return positions.as_slice();
        }

        let path_length = lengths[curve_count_usize];
        if position_mode == PositionMode::Percent {
            position *= path_length;
        }
        let multiplier = match spacing_mode {
            SpacingMode::Percent => path_length,
            SpacingMode::Proportional => path_length / spaces_count as f32,
            _ => 1.0,
        };

        world.resize(8, 0.0);
        world.fill(0.0);
        let mut prev_curve = NONE;
        let mut curve = 0usize;
        for i in 0..spaces_count {
            let space = spaces.get(i).copied().unwrap_or(0.0) * multiplier;
            position += space;
            let mut p = position;

            if closed {
                p = p.rem_euclid(path_length);
                curve = 0;
            } else if p < 0.0 {
                if prev_curve != BEFORE {
                    prev_curve = BEFORE;
                    compute_attachment_world_vertices(
                        skeleton,
                        target_slot_index,
                        &path.vertices,
                        2,
                        4,
                        world,
                        0,
                        2,
                    );
                }
                add_before_position(p, world.as_slice(), 0, output, i * 3);
                continue;
            } else if p > path_length {
                if prev_curve != AFTER {
                    prev_curve = AFTER;
                    compute_attachment_world_vertices(
                        skeleton,
                        target_slot_index,
                        &path.vertices,
                        vertices_length.saturating_sub(6),
                        4,
                        world,
                        0,
                        2,
                    );
                }
                add_after_position(p - path_length, world.as_slice(), 0, output, i * 3);
                continue;
            }

            loop {
                if curve >= lengths.len() {
                    break;
                }
                let length = lengths[curve];
                if p > length {
                    curve += 1;
                    continue;
                }
                if curve == 0 {
                    p /= length.max(EPSILON);
                } else {
                    let prev = lengths[curve - 1];
                    p = (p - prev) / (length - prev).max(EPSILON);
                }
                break;
            }

            if curve as i32 != prev_curve {
                prev_curve = curve as i32;
                if closed && curve == curve_count_usize {
                    compute_attachment_world_vertices(
                        skeleton,
                        target_slot_index,
                        &path.vertices,
                        vertices_length.saturating_sub(4),
                        4,
                        world,
                        0,
                        2,
                    );
                    compute_attachment_world_vertices(
                        skeleton,
                        target_slot_index,
                        &path.vertices,
                        0,
                        4,
                        world,
                        4,
                        2,
                    );
                } else {
                    compute_attachment_world_vertices(
                        skeleton,
                        target_slot_index,
                        &path.vertices,
                        curve * 6 + 2,
                        8,
                        world,
                        0,
                        2,
                    );
                }
            }

            let ws = world.as_slice();
            add_curve_position(
                p,
                ws[0],
                ws[1],
                ws[2],
                ws[3],
                ws[4],
                ws[5],
                ws[6],
                ws[7],
                output,
                i * 3,
                tangents || (i > 0 && space.abs() < EPSILON),
            );
        }

        return positions.as_slice();
    }

    let mut curve_count = vertices_length / 6;
    world.clear();
    if closed {
        vertices_length += 2;
        world.resize(vertices_length, 0.0);
        world.fill(0.0);
        compute_attachment_world_vertices(
            skeleton,
            target_slot_index,
            &path.vertices,
            2,
            vertices_length.saturating_sub(4),
            world,
            0,
            2,
        );
        compute_attachment_world_vertices(
            skeleton,
            target_slot_index,
            &path.vertices,
            0,
            2,
            world,
            vertices_length.saturating_sub(4),
            2,
        );
        if vertices_length >= 2 {
            world[vertices_length - 2] = world[0];
            world[vertices_length - 1] = world[1];
        }
    } else {
        curve_count = curve_count.saturating_sub(1);
        vertices_length = vertices_length.saturating_sub(4);
        world.resize(vertices_length, 0.0);
        world.fill(0.0);
        compute_attachment_world_vertices(
            skeleton,
            target_slot_index,
            &path.vertices,
            2,
            vertices_length,
            world,
            0,
            2,
        );
    }

    let world = world.as_slice();
    curves.resize(curve_count, 0.0);
    let curves = curves.as_mut_slice();
    let mut path_length = 0.0f32;
    let mut x1 = world.first().copied().unwrap_or(0.0);
    let mut y1 = world.get(1).copied().unwrap_or(0.0);
    let mut cx1 = 0.0f32;
    let mut cy1 = 0.0f32;
    let mut cx2 = 0.0f32;
    let mut cy2 = 0.0f32;
    let mut x2 = 0.0f32;
    let mut y2 = 0.0f32;
    let mut w = 2usize;
    for curve in curves.iter_mut().take(curve_count) {
        cx1 = *world.get(w).unwrap_or(&0.0);
        cy1 = *world.get(w + 1).unwrap_or(&0.0);
        cx2 = *world.get(w + 2).unwrap_or(&0.0);
        cy2 = *world.get(w + 3).unwrap_or(&0.0);
        x2 = *world.get(w + 4).unwrap_or(&0.0);
        y2 = *world.get(w + 5).unwrap_or(&0.0);

        let tmpx = (x1 - cx1 * 2.0 + cx2) * 0.1875;
        let tmpy = (y1 - cy1 * 2.0 + cy2) * 0.1875;
        let dddfx = ((cx1 - cx2) * 3.0 - x1 + x2) * 0.09375;
        let dddfy = ((cy1 - cy2) * 3.0 - y1 + y2) * 0.09375;
        let mut ddfx = tmpx * 2.0 + dddfx;
        let mut ddfy = tmpy * 2.0 + dddfy;
        let mut dfx = (cx1 - x1) * 0.75 + tmpx + dddfx * 0.16666667;
        let mut dfy = (cy1 - y1) * 0.75 + tmpy + dddfy * 0.16666667;

        path_length += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx;
        dfy += ddfy;
        ddfx += dddfx;
        ddfy += dddfy;
        path_length += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx;
        dfy += ddfy;
        path_length += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx + dddfx;
        dfy += ddfy + dddfy;
        path_length += (dfx * dfx + dfy * dfy).sqrt();

        *curve = path_length;
        x1 = x2;
        y1 = y2;
        w += 6;
    }

    if position_mode == PositionMode::Percent {
        position *= path_length;
    }

    let multiplier = match spacing_mode {
        SpacingMode::Percent => path_length,
        SpacingMode::Proportional => path_length / spaces_count as f32,
        _ => 1.0,
    };

    let mut segments = [0.0f32; 10];
    let mut curve_length = 0.0f32;
    let mut prev_curve = NONE;
    let mut curve = 0usize;
    let mut segment = 0usize;

    let mut i = 0usize;
    while i < spaces_count {
        let space = spaces.get(i).copied().unwrap_or(0.0) * multiplier;
        position += space;
        let mut p = position;

        if closed {
            p = p.rem_euclid(path_length);
            curve = 0;
        } else if p < 0.0 {
            add_before_position(p, world, 0, output, i * 3);
            i += 1;
            continue;
        } else if p > path_length {
            add_after_position(
                p - path_length,
                world,
                vertices_length.saturating_sub(4),
                output,
                i * 3,
            );
            i += 1;
            continue;
        }

        loop {
            if curve >= curves.len() {
                break;
            }
            let length = curves[curve];
            if p > length {
                curve += 1;
                continue;
            }
            if curve == 0 {
                p /= length.max(EPSILON);
            } else {
                let prev = curves[curve - 1];
                p = (p - prev) / (length - prev).max(EPSILON);
            }
            break;
        }

        if curve as i32 != prev_curve {
            prev_curve = curve as i32;
            let ii = curve * 6;
            x1 = *world.get(ii).unwrap_or(&0.0);
            y1 = *world.get(ii + 1).unwrap_or(&0.0);
            cx1 = *world.get(ii + 2).unwrap_or(&0.0);
            cy1 = *world.get(ii + 3).unwrap_or(&0.0);
            cx2 = *world.get(ii + 4).unwrap_or(&0.0);
            cy2 = *world.get(ii + 5).unwrap_or(&0.0);
            x2 = *world.get(ii + 6).unwrap_or(&0.0);
            y2 = *world.get(ii + 7).unwrap_or(&0.0);

            let tmpx = (x1 - cx1 * 2.0 + cx2) * 0.03;
            let tmpy = (y1 - cy1 * 2.0 + cy2) * 0.03;
            let dddfx = ((cx1 - cx2) * 3.0 - x1 + x2) * 0.006;
            let dddfy = ((cy1 - cy2) * 3.0 - y1 + y2) * 0.006;
            let mut ddfx = tmpx * 2.0 + dddfx;
            let mut ddfy = tmpy * 2.0 + dddfy;
            let mut dfx = (cx1 - x1) * 0.3 + tmpx + dddfx * 0.16666667;
            let mut dfy = (cy1 - y1) * 0.3 + tmpy + dddfy * 0.16666667;

            curve_length = (dfx * dfx + dfy * dfy).sqrt();
            segments[0] = curve_length;
            for seg in segments.iter_mut().take(8).skip(1) {
                dfx += ddfx;
                dfy += ddfy;
                ddfx += dddfx;
                ddfy += dddfy;
                curve_length += (dfx * dfx + dfy * dfy).sqrt();
                *seg = curve_length;
            }
            dfx += ddfx;
            dfy += ddfy;
            curve_length += (dfx * dfx + dfy * dfy).sqrt();
            segments[8] = curve_length;
            dfx += ddfx + dddfx;
            dfy += ddfy + dddfy;
            curve_length += (dfx * dfx + dfy * dfy).sqrt();
            segments[9] = curve_length;
            segment = 0;
        }

        p *= curve_length;
        loop {
            let length = segments.get(segment).copied().unwrap_or(curve_length);
            if p > length {
                segment += 1;
                if segment >= 10 {
                    segment = 9;
                    break;
                }
                continue;
            }
            if segment == 0 {
                p /= length.max(EPSILON);
            } else {
                let prev = segments[segment - 1];
                p = segment as f32 + (p - prev) / (length - prev).max(EPSILON);
            }
            break;
        }

        add_curve_position(
            p * 0.1,
            x1,
            y1,
            cx1,
            cy1,
            cx2,
            cy2,
            x2,
            y2,
            output,
            i * 3,
            tangents || (i > 0 && space.abs() < EPSILON),
        );
        i += 1;
    }

    positions.as_slice()
}

fn add_before_position(p: f32, temp: &[f32], i: usize, output: &mut [f32], o: usize) {
    let x1 = *temp.get(i).unwrap_or(&0.0);
    let y1 = *temp.get(i + 1).unwrap_or(&0.0);
    let dx = *temp.get(i + 2).unwrap_or(&x1) - x1;
    let dy = *temp.get(i + 3).unwrap_or(&y1) - y1;
    let r = dy.atan2(dx);
    output[o] = x1 + p * r.cos();
    output[o + 1] = y1 + p * r.sin();
    output[o + 2] = r;
}

fn add_after_position(p: f32, temp: &[f32], i: usize, output: &mut [f32], o: usize) {
    let x1 = *temp.get(i + 2).unwrap_or(&0.0);
    let y1 = *temp.get(i + 3).unwrap_or(&0.0);
    let dx = x1 - *temp.get(i).unwrap_or(&x1);
    let dy = y1 - *temp.get(i + 1).unwrap_or(&y1);
    let r = dy.atan2(dx);
    output[o] = x1 + p * r.cos();
    output[o + 1] = y1 + p * r.sin();
    output[o + 2] = r;
}

#[allow(clippy::too_many_arguments)]
fn add_curve_position(
    p: f32,
    x1: f32,
    y1: f32,
    cx1: f32,
    cy1: f32,
    cx2: f32,
    cy2: f32,
    x2: f32,
    y2: f32,
    output: &mut [f32],
    o: usize,
    tangents: bool,
) {
    const EPSILON: f32 = 1.0e-5;
    if p < EPSILON || p.is_nan() {
        output[o] = x1;
        output[o + 1] = y1;
        output[o + 2] = (cy1 - y1).atan2(cx1 - x1);
        return;
    }
    let tt = p * p;
    let ttt = tt * p;
    let u = 1.0 - p;
    let uu = u * u;
    let uuu = uu * u;
    let ut = u * p;
    let ut3 = ut * 3.0;
    let uut3 = u * ut3;
    let utt3 = ut3 * p;
    let x = x1 * uuu + cx1 * uut3 + cx2 * utt3 + x2 * ttt;
    let y = y1 * uuu + cy1 * uut3 + cy2 * utt3 + y2 * ttt;
    output[o] = x;
    output[o + 1] = y;
    if tangents {
        if p < 0.001 {
            output[o + 2] = (cy1 - y1).atan2(cx1 - x1);
        } else {
            output[o + 2] = (y - (y1 * uu + cy1 * ut * 2.0 + cy2 * tt))
                .atan2(x - (x1 * uu + cx1 * ut * 2.0 + cx2 * tt));
        }
    }
}

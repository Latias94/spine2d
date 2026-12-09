use crate::{
    AttachmentData, MeshVertices, PathConstraintTimeline, PhysicsConstraintTimeline, SkinData,
    Timeline,
};

use super::Skeleton;

/// One operation in the cached order for updating bone transforms and solving constraints.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum UpdateCacheItem {
    /// Recomputes a bone by its index in [`Skeleton::bones`].
    Bone(usize),
    /// Solves an IK constraint by its index in [`Skeleton::ik_constraints`].
    Ik(usize),
    /// Solves a transform constraint by its index in [`Skeleton::transform_constraints`].
    Transform(usize),
    /// Solves a path constraint by its index in [`Skeleton::path_constraints`].
    Path(usize),
    /// Applies a physics constraint by its index in [`Skeleton::physics_constraints`].
    Physics(usize),
    /// Evaluates a slider constraint by its index in [`Skeleton::slider_constraints`].
    Slider(usize),
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum ConstraintKind {
    Ik,
    Transform,
    Path,
    Physics,
    Slider,
}

#[derive(Copy, Clone, Debug)]
struct OrderedConstraint {
    order: i32,
    kind: ConstraintKind,
    index: usize,
}

pub(super) struct CacheBuildResult {
    pub(super) update_cache: Vec<UpdateCacheItem>,
    pub(super) constrained_bones: Vec<bool>,
    pub(super) constrained_slots: Vec<bool>,
    pub(super) constrained_draw_order: bool,
    pub(super) constrained_ik: Vec<bool>,
    pub(super) constrained_transform: Vec<bool>,
    pub(super) constrained_path: Vec<bool>,
    pub(super) constrained_physics: Vec<bool>,
    pub(super) constrained_slider: Vec<bool>,
}

pub(super) fn rebuild_update_cache(skeleton: &Skeleton) -> CacheBuildResult {
    let bone_count = skeleton.bones.len();
    let slot_count = skeleton.slots.len();
    let mut out = Vec::<UpdateCacheItem>::new();
    let mut sorted = vec![false; bone_count];
    let mut constrained_bones = vec![false; bone_count];
    let mut constrained_slots = vec![false; slot_count];
    let mut constrained_draw_order = false;
    let mut constrained_ik = vec![false; skeleton.ik_constraints.len()];
    let mut constrained_transform = vec![false; skeleton.transform_constraints.len()];
    let mut constrained_path = vec![false; skeleton.path_constraints.len()];
    let mut constrained_physics = vec![false; skeleton.physics_constraints.len()];
    let mut constrained_slider = vec![false; skeleton.slider_constraints.len()];

    for (i, s) in sorted.iter_mut().enumerate().take(bone_count) {
        *s = !skeleton.bones[i].active;
    }

    let current_skin = skeleton.active_skin_ref();
    let default_skin = skeleton.fallback_default_skin_ref();

    let mut ordered = Vec::<OrderedConstraint>::with_capacity(
        skeleton.ik_constraints.len()
            + skeleton.transform_constraints.len()
            + skeleton.path_constraints.len()
            + skeleton.physics_constraints.len()
            + skeleton.slider_constraints.len(),
    );

    for (index, c) in skeleton.ik_constraints.iter().enumerate() {
        if c.active {
            let order = skeleton
                .data
                .ik_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order);
            ordered.push(OrderedConstraint {
                order,
                kind: ConstraintKind::Ik,
                index,
            });
        }
    }
    for (index, c) in skeleton.transform_constraints.iter().enumerate() {
        if c.active {
            let order = skeleton
                .data
                .transform_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order);
            ordered.push(OrderedConstraint {
                order,
                kind: ConstraintKind::Transform,
                index,
            });
        }
    }
    for (index, c) in skeleton.path_constraints.iter().enumerate() {
        if c.active {
            let order = skeleton
                .data
                .path_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order);
            ordered.push(OrderedConstraint {
                order,
                kind: ConstraintKind::Path,
                index,
            });
        }
    }
    for (index, c) in skeleton.physics_constraints.iter().enumerate() {
        if c.active {
            let order = skeleton
                .data
                .physics_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order);
            ordered.push(OrderedConstraint {
                order,
                kind: ConstraintKind::Physics,
                index,
            });
        }
    }
    for (index, c) in skeleton.slider_constraints.iter().enumerate() {
        if c.active {
            let order = skeleton
                .data
                .slider_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order);
            ordered.push(OrderedConstraint {
                order,
                kind: ConstraintKind::Slider,
                index,
            });
        }
    }
    ordered.sort_by_key(|c| c.order);

    let mut stack = Vec::<usize>::new();
    let mut in_stack = vec![false; bone_count];
    let mut reset_stack = Vec::<usize>::new();

    for item in ordered {
        match item.kind {
            ConstraintKind::Ik => {
                let Some(ik) = skeleton.ik_constraints.get(item.index) else {
                    continue;
                };
                sort_bone(
                    skeleton,
                    ik.target,
                    &mut sorted,
                    &mut out,
                    &mut stack,
                    &mut in_stack,
                );
                let Some(&parent_bone_index) = ik.bones.first() else {
                    continue;
                };
                sort_bone(
                    skeleton,
                    parent_bone_index,
                    &mut sorted,
                    &mut out,
                    &mut stack,
                    &mut in_stack,
                );
                out.push(UpdateCacheItem::Ik(item.index));
                if parent_bone_index < sorted.len() {
                    sorted[parent_bone_index] = false;
                }
                sort_reset_children(skeleton, parent_bone_index, &mut sorted, &mut reset_stack);
                for &b in &ik.bones {
                    if let Some(flag) = constrained_bones.get_mut(b) {
                        *flag = true;
                    }
                }
            }
            ConstraintKind::Transform => {
                let Some(c) = skeleton.transform_constraints.get(item.index) else {
                    continue;
                };
                let Some(data) = skeleton.data.transform_constraints.get(c.data_index) else {
                    continue;
                };
                if !data.local_source {
                    sort_bone(
                        skeleton,
                        c.source,
                        &mut sorted,
                        &mut out,
                        &mut stack,
                        &mut in_stack,
                    );
                }
                let world_target = !data.local_target;
                if world_target {
                    for &bone_index in &c.bones {
                        sort_bone(
                            skeleton,
                            bone_index,
                            &mut sorted,
                            &mut out,
                            &mut stack,
                            &mut in_stack,
                        );
                    }
                }
                out.push(UpdateCacheItem::Transform(item.index));
                for &bone_index in &c.bones {
                    sort_reset_children(skeleton, bone_index, &mut sorted, &mut reset_stack);
                    if let Some(flag) = constrained_bones.get_mut(bone_index) {
                        *flag = true;
                    }
                }
                for &bone_index in &c.bones {
                    if bone_index < sorted.len() {
                        sorted[bone_index] = world_target;
                    }
                }
            }
            ConstraintKind::Path => {
                let Some(c) = skeleton.path_constraints.get(item.index) else {
                    continue;
                };
                let Some(slot) = skeleton.slots.get(c.target) else {
                    continue;
                };
                let slot_bone_index = slot.bone;

                if let Some(skin) = current_skin {
                    sort_path_slot(
                        skeleton,
                        skin,
                        c.target,
                        slot_bone_index,
                        &mut sorted,
                        &mut out,
                        &mut stack,
                        &mut in_stack,
                    );
                }
                if let Some(default_skin) = default_skin {
                    sort_path_slot(
                        skeleton,
                        default_skin,
                        c.target,
                        slot_bone_index,
                        &mut sorted,
                        &mut out,
                        &mut stack,
                        &mut in_stack,
                    );
                }
                if let Some(att) = slot.pose().attachment() {
                    sort_path_attachment(
                        skeleton,
                        att,
                        slot_bone_index,
                        &mut sorted,
                        &mut out,
                        &mut stack,
                        &mut in_stack,
                    );
                }

                for &bone_index in &c.bones {
                    sort_bone(
                        skeleton,
                        bone_index,
                        &mut sorted,
                        &mut out,
                        &mut stack,
                        &mut in_stack,
                    );
                }
                out.push(UpdateCacheItem::Path(item.index));
                for &bone_index in &c.bones {
                    sort_reset_children(skeleton, bone_index, &mut sorted, &mut reset_stack);
                    if let Some(flag) = constrained_bones.get_mut(bone_index) {
                        *flag = true;
                    }
                }
                for &bone_index in &c.bones {
                    if bone_index < sorted.len() {
                        sorted[bone_index] = true;
                    }
                }
            }
            ConstraintKind::Physics => {
                let Some(c) = skeleton.physics_constraints.get(item.index) else {
                    continue;
                };
                sort_bone(
                    skeleton,
                    c.bone,
                    &mut sorted,
                    &mut out,
                    &mut stack,
                    &mut in_stack,
                );
                out.push(UpdateCacheItem::Physics(item.index));
                sort_reset_children(skeleton, c.bone, &mut sorted, &mut reset_stack);
                if let Some(flag) = constrained_bones.get_mut(c.bone) {
                    *flag = true;
                }
            }
            ConstraintKind::Slider => {
                let Some(c) = skeleton.slider_constraints.get(item.index) else {
                    continue;
                };
                let Some(data) = skeleton.data.slider_constraints.get(c.data_index) else {
                    continue;
                };
                if let (Some(bone), false) = (c.bone, data.local) {
                    sort_bone(
                        skeleton,
                        bone,
                        &mut sorted,
                        &mut out,
                        &mut stack,
                        &mut in_stack,
                    );
                }
                out.push(UpdateCacheItem::Slider(item.index));
                for &bone_index in &c.animation_bones {
                    if bone_index < sorted.len() {
                        sorted[bone_index] = false;
                    }
                    sort_reset_children(skeleton, bone_index, &mut sorted, &mut reset_stack);
                    if let Some(flag) = constrained_bones.get_mut(bone_index) {
                        *flag = true;
                    }
                }

                if let Some(animation) = data.animation(&skeleton.data) {
                    for tl in animation.timelines() {
                        match tl {
                            Timeline::SlotAttachment(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                            }
                            Timeline::SlotColor(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                            }
                            Timeline::SlotRgb(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                            }
                            Timeline::SlotAlpha(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                            }
                            Timeline::SlotRgba2(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                            }
                            Timeline::SlotRgb2(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                            }
                            Timeline::Deform(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                                // Named deviation U5 (spine-libgdx f83b75ea9): also constrain all
                                // slots referenced by linked meshes via `timeline_slots`.
                                if let Some(skin) = skeleton.data.find_skin(&t.skin)
                                    && let Some(att) = skin.attachment(t.slot_index, &t.attachment)
                                {
                                    for &tslot in att.timeline_slots() {
                                        if let Some(s) = constrained_slots.get_mut(tslot) {
                                            *s = true;
                                        }
                                    }
                                }
                            }
                            Timeline::Sequence(t) => {
                                if let Some(s) = constrained_slots.get_mut(t.slot_index) {
                                    *s = true;
                                }
                                // Named deviation U5 (spine-libgdx f83b75ea9): linked mesh slots.
                                if let Some(skin) = skeleton.data.find_skin(&t.skin)
                                    && let Some(att) = skin.attachment(t.slot_index, &t.attachment)
                                {
                                    for &tslot in att.timeline_slots() {
                                        if let Some(s) = constrained_slots.get_mut(tslot) {
                                            *s = true;
                                        }
                                    }
                                }
                            }
                            Timeline::DrawOrder(_) | Timeline::DrawOrderFolder(_) => {
                                constrained_draw_order = true;
                            }
                            Timeline::IkConstraint(t) => {
                                if let Some(f) = constrained_ik.get_mut(t.constraint_index) {
                                    *f = true;
                                }
                            }
                            Timeline::TransformConstraint(t) => {
                                if let Some(f) = constrained_transform.get_mut(t.constraint_index) {
                                    *f = true;
                                }
                            }
                            Timeline::PathConstraint(p) => {
                                let ci = match p {
                                    PathConstraintTimeline::Position(t) => t.constraint_index,
                                    PathConstraintTimeline::Spacing(t) => t.constraint_index,
                                    PathConstraintTimeline::Mix(t) => t.constraint_index,
                                };
                                if let Some(f) = constrained_path.get_mut(ci) {
                                    *f = true;
                                }
                            }
                            Timeline::PhysicsConstraint(p) => {
                                let ci = match p {
                                    PhysicsConstraintTimeline::Inertia(t)
                                    | PhysicsConstraintTimeline::Strength(t)
                                    | PhysicsConstraintTimeline::Damping(t)
                                    | PhysicsConstraintTimeline::Mass(t)
                                    | PhysicsConstraintTimeline::Wind(t)
                                    | PhysicsConstraintTimeline::Gravity(t)
                                    | PhysicsConstraintTimeline::Mix(t) => t.constraint_index,
                                };
                                if ci == -1 {
                                    constrained_physics.fill(true);
                                } else if ci >= 0
                                    && let Some(f) = constrained_physics.get_mut(ci as usize)
                                {
                                    *f = true;
                                }
                            }
                            Timeline::SliderTime(t) | Timeline::SliderMix(t) => {
                                if let Some(f) = constrained_slider.get_mut(t.constraint_index) {
                                    *f = true;
                                }
                            }
                            Timeline::Bone(_) | Timeline::Event(_) | Timeline::PhysicsReset(_) => {}
                        }
                    }
                }
            }
        }
    }

    for bone_index in 0..bone_count {
        sort_bone(
            skeleton,
            bone_index,
            &mut sorted,
            &mut out,
            &mut stack,
            &mut in_stack,
        );
    }

    CacheBuildResult {
        update_cache: out,
        constrained_bones,
        constrained_slots,
        constrained_draw_order,
        constrained_ik,
        constrained_transform,
        constrained_path,
        constrained_physics,
        constrained_slider,
    }
}

/// Iterative child-subtree reset (immune to stack overflow on arbitrarily deep bone chains).
fn sort_reset_children(
    skeleton: &Skeleton,
    bone_index: usize,
    sorted: &mut [bool],
    reset_stack: &mut Vec<usize>,
) {
    reset_stack.clear();
    if let Some(children) = skeleton.bone_children.get(bone_index) {
        reset_stack.extend(children.iter().rev().copied());
    }
    while let Some(idx) = reset_stack.pop() {
        if idx >= sorted.len() || !skeleton.bones[idx].active || !sorted[idx] {
            continue;
        }
        sorted[idx] = false;
        if let Some(children) = skeleton.bone_children.get(idx) {
            reset_stack.extend(children.iter().rev().copied());
        }
    }
}

/// Iterative parent-first topological sort (O(1) cycle guard, immune to stack overflow on deep chains).
fn sort_bone(
    skeleton: &Skeleton,
    bone_index: usize,
    sorted: &mut [bool],
    out: &mut Vec<UpdateCacheItem>,
    stack: &mut Vec<usize>,
    in_stack: &mut [bool],
) {
    if bone_index >= sorted.len() || sorted[bone_index] {
        return;
    }
    stack.clear();
    let mut cur = Some(bone_index);
    while let Some(idx) = cur {
        if idx >= sorted.len() || sorted[idx] || in_stack[idx] {
            break;
        }
        let bone = &skeleton.bones[idx];
        if !bone.active {
            sorted[idx] = true;
            break;
        }
        in_stack[idx] = true;
        stack.push(idx);
        cur = bone.parent;
    }
    while let Some(idx) = stack.pop() {
        in_stack[idx] = false;
        if !sorted[idx] {
            sorted[idx] = true;
            out.push(UpdateCacheItem::Bone(idx));
        }
    }
}

fn sort_path_attachment(
    skeleton: &Skeleton,
    attachment: &AttachmentData,
    slot_bone_index: usize,
    sorted: &mut [bool],
    out: &mut Vec<UpdateCacheItem>,
    stack: &mut Vec<usize>,
    in_stack: &mut [bool],
) {
    let AttachmentData::Path(path) = attachment else {
        return;
    };
    match &path.vertices {
        MeshVertices::Unweighted(_) => {
            sort_bone(skeleton, slot_bone_index, sorted, out, stack, in_stack);
        }
        MeshVertices::Weighted(vertices) => {
            for weights in vertices {
                for w in weights {
                    sort_bone(skeleton, w.bone, sorted, out, stack, in_stack);
                }
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal topological sort helper sharing reusable scratch buffers"
)]
fn sort_path_slot(
    skeleton: &Skeleton,
    skin: &SkinData,
    slot_index: usize,
    slot_bone_index: usize,
    sorted: &mut [bool],
    out: &mut Vec<UpdateCacheItem>,
    stack: &mut Vec<usize>,
    in_stack: &mut [bool],
) {
    let Some(slot_map) = skin.attachments.get(&slot_index) else {
        return;
    };
    for attachment in slot_map.values() {
        sort_path_attachment(
            skeleton,
            attachment,
            slot_bone_index,
            sorted,
            out,
            stack,
            in_stack,
        );
    }
}

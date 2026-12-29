use super::*;

/// `AnimationState::applyAttachmentTimeline` (matching `spine-cpp/src/spine/AnimationState.cpp:847`).
pub(crate) fn apply_attachment_state_timeline(
    timeline: &AttachmentTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    from: MixFrom,
    retain: bool,
    unkeyed_state: i32,
) {
    if timeline.frames.is_empty() || !slot_bone_active(skeleton, timeline.slot_index) {
        return;
    }
    if !retain
        && skeleton
            .slots
            .get(timeline.slot_index)
            .is_some_and(|s| s.attachment_state == unkeyed_state + ANIMATION_STATE_RETAIN)
    {
        return;
    }

    let mut setup = time < timeline.frames[0].time;
    let mut chosen: Option<Arc<str>> = None;
    if !setup {
        let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
        chosen = timeline.frames[frame_index].name.clone();
        setup = !retain && chosen.is_none();
    }
    if setup {
        if from == MixFrom::Current {
            return;
        }
        chosen = skeleton
            .data
            .slots
            .get(timeline.slot_index)
            .and_then(|s| s.attachment_name_arc().cloned());
    }

    skeleton.set_slot_attachment_by_index(timeline.slot_index, chosen, false);
    if let Some(slot) = skeleton.slots.get_mut(timeline.slot_index) {
        if retain {
            slot.attachment_state = unkeyed_state + ANIMATION_STATE_RETAIN;
        } else if !setup {
            slot.attachment_state = unkeyed_state + ANIMATION_STATE_SETUP;
        }
    }
}

fn slot_bone_active(skeleton: &Skeleton, slot_index: usize) -> bool {
    skeleton
        .slots
        .get(slot_index)
        .and_then(|slot| skeleton.bones.get(slot.bone))
        .is_some_and(|bone| bone.active)
}

pub(super) fn apply_attachment_direct(
    timeline: &AttachmentTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        from,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() || !slot_bone_active(skeleton, timeline.slot_index) {
        return;
    }
    if out || time < timeline.frames[0].time {
        if from != MixFrom::Current {
            let setup = skeleton
                .data
                .slots
                .get(timeline.slot_index)
                .and_then(|s| s.attachment_name_arc().cloned());
            skeleton.set_slot_attachment_by_index(timeline.slot_index, setup, applied_pose);
        }
        return;
    }

    let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
    let name = timeline.frames[frame_index].name.clone();
    skeleton.set_slot_attachment_by_index(timeline.slot_index, name, applied_pose);
}

pub(super) fn apply_slot_color(
    timeline: &ColorTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        alpha,
        from,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() || !slot_bone_active(skeleton, timeline.slot_index) {
        return;
    }
    let setup = skeleton
        .data
        .slots
        .get(timeline.slot_index)
        .map(|s| s.setup_pose.color)
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    let Some(slot) = skeleton.slots.get_mut(timeline.slot_index) else {
        return;
    };
    let pose = slot.pose_mut_for(applied_pose);

    if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => pose.color = setup,
            MixFrom::First => {
                pose.color = lerp4(pose.color, setup, alpha);
            }
            MixFrom::Current => {}
        }
        return;
    }

    let target = sample_color(&timeline.frames, time);
    if alpha == 1.0 {
        pose.color = target;
    } else if from == MixFrom::Setup {
        pose.color = lerp4(setup, target, alpha);
    } else {
        pose.color = lerp4(pose.color, target, alpha);
    }
}

pub(super) fn apply_slot_rgb(timeline: &RgbTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() || !slot_bone_active(skeleton, timeline.slot_index) {
        return;
    }
    let setup = skeleton
        .data
        .slots
        .get(timeline.slot_index)
        .map(|s| s.setup_pose.color)
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    let Some(slot) = skeleton.slots.get_mut(timeline.slot_index) else {
        return;
    };
    let pose = slot.pose_mut_for(applied_pose);

    if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => {
                pose.color[0] = setup[0];
                pose.color[1] = setup[1];
                pose.color[2] = setup[2];
            }
            MixFrom::First => {
                pose.color[0] += (setup[0] - pose.color[0]) * alpha;
                pose.color[1] += (setup[1] - pose.color[1]) * alpha;
                pose.color[2] += (setup[2] - pose.color[2]) * alpha;
            }
            MixFrom::Current => {}
        }
        return;
    }

    let mut target = sample_rgb(&timeline.frames, time);
    if alpha != 1.0 {
        let base = if from == MixFrom::Setup {
            [setup[0], setup[1], setup[2]]
        } else {
            [pose.color[0], pose.color[1], pose.color[2]]
        };
        target = lerp3(base, target, alpha);
    }
    pose.color[0] = clamp01(target[0]);
    pose.color[1] = clamp01(target[1]);
    pose.color[2] = clamp01(target[2]);
}

pub(super) fn apply_slot_alpha(
    timeline: &AlphaTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        alpha,
        from,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() || !slot_bone_active(skeleton, timeline.slot_index) {
        return;
    }
    let setup_a = skeleton
        .data
        .slots
        .get(timeline.slot_index)
        .map(|s| s.setup_pose.color[3])
        .unwrap_or(1.0);
    let Some(slot) = skeleton.slots.get_mut(timeline.slot_index) else {
        return;
    };
    let pose = slot.pose_mut_for(applied_pose);

    if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => pose.color[3] = setup_a,
            MixFrom::First => pose.color[3] += (setup_a - pose.color[3]) * alpha,
            MixFrom::Current => {}
        }
        return;
    }

    let mut a = sample_alpha(&timeline.frames, time);
    if alpha != 1.0 {
        let base = if from == MixFrom::Setup {
            setup_a
        } else {
            pose.color[3]
        };
        a = base + (a - base) * alpha;
    }
    pose.color[3] = clamp01(a);
}

pub(super) fn apply_slot_rgba2(
    timeline: &Rgba2Timeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        alpha,
        from,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() || !slot_bone_active(skeleton, timeline.slot_index) {
        return;
    }
    let (setup_light, setup_has_dark, setup_dark) = skeleton
        .data
        .slots
        .get(timeline.slot_index)
        .map(|s| {
            (
                s.setup_pose.color,
                s.setup_pose.has_dark,
                s.setup_pose.dark_color,
            )
        })
        .unwrap_or(([1.0, 1.0, 1.0, 1.0], false, [0.0, 0.0, 0.0]));
    let Some(slot) = skeleton.slots.get_mut(timeline.slot_index) else {
        return;
    };
    let pose = slot.pose_mut_for(applied_pose);

    if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => {
                pose.color = setup_light;
                pose.has_dark = setup_has_dark;
                pose.dark_color = setup_dark;
            }
            MixFrom::First => {
                pose.color = lerp4(pose.color, setup_light, alpha);
                pose.dark_color = lerp3(pose.dark_color, setup_dark, alpha);
            }
            MixFrom::Current => {}
        }
        return;
    }

    let (target_light, mut target_dark) = sample_rgba2(&timeline.frames, time);
    if alpha == 1.0 {
        pose.color = target_light;
    } else if from == MixFrom::Setup {
        pose.color = lerp4(setup_light, target_light, alpha);
        target_dark = lerp3(setup_dark, target_dark, alpha);
    } else {
        pose.color = lerp4(pose.color, target_light, alpha);
        target_dark = lerp3(pose.dark_color, target_dark, alpha);
    }
    pose.has_dark = true;
    pose.dark_color = [
        clamp01(target_dark[0]),
        clamp01(target_dark[1]),
        clamp01(target_dark[2]),
    ];
}

pub(super) fn apply_slot_rgb2(timeline: &Rgb2Timeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() || !slot_bone_active(skeleton, timeline.slot_index) {
        return;
    }
    let (setup_light, setup_has_dark, setup_dark) = skeleton
        .data
        .slots
        .get(timeline.slot_index)
        .map(|s| {
            (
                s.setup_pose.color,
                s.setup_pose.has_dark,
                s.setup_pose.dark_color,
            )
        })
        .unwrap_or(([1.0, 1.0, 1.0, 1.0], false, [0.0, 0.0, 0.0]));
    let Some(slot) = skeleton.slots.get_mut(timeline.slot_index) else {
        return;
    };
    let pose = slot.pose_mut_for(applied_pose);

    if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => {
                pose.color[0] = setup_light[0];
                pose.color[1] = setup_light[1];
                pose.color[2] = setup_light[2];
                pose.has_dark = setup_has_dark;
                pose.dark_color = setup_dark;
            }
            MixFrom::First => {
                pose.color[0] += (setup_light[0] - pose.color[0]) * alpha;
                pose.color[1] += (setup_light[1] - pose.color[1]) * alpha;
                pose.color[2] += (setup_light[2] - pose.color[2]) * alpha;
                pose.dark_color = lerp3(pose.dark_color, setup_dark, alpha);
            }
            MixFrom::Current => {}
        }
        return;
    }

    let (mut light, mut dark) = sample_rgb2(&timeline.frames, time);
    if alpha != 1.0 {
        if from == MixFrom::Setup {
            light = lerp3(
                [setup_light[0], setup_light[1], setup_light[2]],
                light,
                alpha,
            );
            dark = lerp3(setup_dark, dark, alpha);
        } else {
            light = lerp3([pose.color[0], pose.color[1], pose.color[2]], light, alpha);
            dark = lerp3(pose.dark_color, dark, alpha);
        }
    }
    pose.color[0] = clamp01(light[0]);
    pose.color[1] = clamp01(light[1]);
    pose.color[2] = clamp01(light[2]);
    pose.has_dark = true;
    pose.dark_color = [clamp01(dark[0]), clamp01(dark[1]), clamp01(dark[2])];
}

pub(super) fn apply_draw_order(
    timeline: &DrawOrderTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        from,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }

    if out || time < timeline.frames[0].time {
        if from != MixFrom::Current {
            let slot_count = skeleton.slots.len();
            let target = skeleton.draw_order_target_mut(applied_pose);
            target.clear();
            target.extend(0..slot_count);
        }
        return;
    }

    let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
    if let Some(order) = timeline.frames[frame_index]
        .draw_order_to_setup_index
        .as_ref()
    {
        if order.len() == skeleton.slots.len() {
            let target = skeleton.draw_order_target_mut(applied_pose);
            target.clear();
            target.extend_from_slice(order);
        }
    } else {
        let slot_count = skeleton.slots.len();
        let target = skeleton.draw_order_target_mut(applied_pose);
        target.clear();
        target.extend(0..slot_count);
    }
}

pub(super) fn apply_draw_order_folder(
    timeline: &DrawOrderFolderTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        from,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.slots.is_empty() || timeline.frames.is_empty() {
        return;
    }

    if out || time < timeline.frames[0].time {
        if from != MixFrom::Current {
            apply_draw_order_folder_slice(timeline, skeleton, None, applied_pose);
        }
        return;
    }

    let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
    let draw_order = timeline.frames[frame_index].folder_draw_order.as_deref();
    apply_draw_order_folder_slice(timeline, skeleton, draw_order, applied_pose);
}

fn apply_draw_order_folder_slice(
    timeline: &DrawOrderFolderTimeline,
    skeleton: &mut Skeleton,
    draw_order: Option<&[usize]>,
    applied_pose: bool,
) {
    if let Some(order) = draw_order
        && order.len() != timeline.slots.len()
    {
        return;
    }

    let slot_count = skeleton.slots.len();
    let mask = &mut skeleton.draw_order_folder_mask;
    if mask.len() != slot_count {
        mask.resize(slot_count, false);
    }
    for &slot in &timeline.slots {
        if let Some(flag) = mask.get_mut(slot) {
            *flag = true;
        }
    }

    let done = timeline.slots.len();
    let mut found = 0usize;
    let target = skeleton.draw_order.get_mut(applied_pose);
    for slot_index in target.iter_mut() {
        if mask.get(*slot_index).copied().unwrap_or(false) {
            let setup_slot_index = match draw_order {
                Some(order) => {
                    let Some(&folder_idx) = order.get(found) else {
                        break;
                    };
                    let Some(&mapped) = timeline.slots.get(folder_idx) else {
                        break;
                    };
                    mapped
                }
                None => timeline.slots[found],
            };
            *slot_index = setup_slot_index;
            found += 1;
            if found == done {
                break;
            }
        }
    }

    // Clear only the touched flags (O(folder_len), zero heap allocation).
    for &slot in &timeline.slots {
        if let Some(flag) = mask.get_mut(slot) {
            *flag = false;
        }
    }
}

pub(super) fn apply_sequence(
    timeline: &SequenceTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        from,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }

    let data = &skeleton.data;
    let bones = &skeleton.bones;
    let slots = &mut skeleton.slots;

    let Some(root_att) = data
        .find_skin(timeline.skin.as_ref())
        .and_then(|s| s.attachment(timeline.slot_index, timeline.attachment.as_ref()))
    else {
        return;
    };
    let timeline_slots = root_att.timeline_slots();

    let is_active = slot_matches_timeline_attachment(
        slots,
        bones,
        timeline.slot_index,
        timeline.timeline_attachment_id,
        applied_pose,
    ) || timeline_slots.iter().any(|&slot_index| {
        slot_matches_timeline_attachment(
            slots,
            bones,
            slot_index,
            timeline.timeline_attachment_id,
            applied_pose,
        )
    });
    if !is_active {
        return;
    }

    let count = match root_att {
        AttachmentData::Region(r) => r.sequence.count() as i32,
        AttachmentData::Mesh(m) => m.sequence.count() as i32,
        _ => return,
    };
    if count <= 0 {
        return;
    }

    if out || time < timeline.frames[0].time {
        if from != MixFrom::Current {
            set_sequence_slot(
                slots,
                bones,
                timeline.slot_index,
                timeline.timeline_attachment_id,
                -1,
                applied_pose,
            );
            for &slot_index in timeline_slots {
                set_sequence_slot(
                    slots,
                    bones,
                    slot_index,
                    timeline.timeline_attachment_id,
                    -1,
                    applied_pose,
                );
            }
        }
        return;
    }

    if !time.is_finite() {
        return;
    }

    let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
    let f = &timeline.frames[frame_index];
    let count64 = i64::from(count);
    let mut index64 = i64::from(f.index);
    if f.mode != SequenceMode::Hold {
        let step: i64 = if f.delay.is_finite() && f.delay > 0.0 && f.time.is_finite() {
            // C++ evaluates the difference and quotient as floats, then adds a double.
            let steps = (time - f.time) / f.delay;
            i64::from((f64::from(steps) + 0.0001) as i32)
        } else {
            0
        };
        index64 = index64.saturating_add(step);
        match f.mode {
            SequenceMode::Hold => {}
            SequenceMode::Once => index64 = index64.min(count64 - 1),
            SequenceMode::Loop => index64 %= count64,
            SequenceMode::PingPong => {
                let n = (count64 << 1) - 2;
                index64 = if n <= 0 { 0 } else { index64 % n };
                if index64 >= count64 {
                    index64 = n - index64;
                }
            }
            SequenceMode::OnceReverse => index64 = (count64 - 1 - index64).max(0),
            SequenceMode::LoopReverse => index64 = count64 - 1 - (index64 % count64),
            SequenceMode::PingPongReverse => {
                let n = (count64 << 1) - 2;
                index64 = if n <= 0 {
                    0
                } else {
                    (index64.saturating_add(count64 - 1)) % n
                };
                if index64 >= count64 {
                    index64 = n - index64;
                }
            }
        }
    }
    let index = index64.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;

    set_sequence_slot(
        slots,
        bones,
        timeline.slot_index,
        timeline.timeline_attachment_id,
        index,
        applied_pose,
    );
    for &slot_index in timeline_slots {
        set_sequence_slot(
            slots,
            bones,
            slot_index,
            timeline.timeline_attachment_id,
            index,
            applied_pose,
        );
    }
}

fn set_sequence_slot(
    slots: &mut [crate::Slot],
    bones: &[crate::Bone],
    slot_index: usize,
    timeline_attachment_id: u32,
    index: i32,
    applied_pose: bool,
) {
    if !slot_matches_timeline_attachment(
        slots,
        bones,
        slot_index,
        timeline_attachment_id,
        applied_pose,
    ) {
        return;
    }
    slots[slot_index]
        .pose_mut_for(applied_pose)
        .set_sequence_index(index);
}

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn lerp3(from: [f32; 3], to: [f32; 3], alpha: f32) -> [f32; 3] {
    [
        from[0] + (to[0] - from[0]) * alpha,
        from[1] + (to[1] - from[1]) * alpha,
        from[2] + (to[2] - from[2]) * alpha,
    ]
}

#[inline]
fn lerp4(from: [f32; 4], to: [f32; 4], alpha: f32) -> [f32; 4] {
    [
        from[0] + (to[0] - from[0]) * alpha,
        from[1] + (to[1] - from[1]) * alpha,
        from[2] + (to[2] - from[2]) * alpha,
        from[3] + (to[3] - from[3]) * alpha,
    ]
}

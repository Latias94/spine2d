use super::*;

/// `AnimationState::applyRotateTimeline` including U2 (`1ad4e94bc` #3184) `diff == 0.0`
/// full-turn normalization.
#[expect(
    clippy::too_many_arguments,
    reason = "mirrors upstream AnimationState::applyRotateTimeline"
)]
pub(crate) fn apply_rotate_mixed(
    timeline: &RotateTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    state: &mut [f32],
    timeline_index: usize,
    first_frame: bool,
) {
    if timeline.frames.is_empty() {
        return;
    }

    let base = timeline_index << 1;
    if base + 1 >= state.len() {
        apply_rotate(
            timeline,
            skeleton,
            ApplyContext {
                time,
                alpha,
                from,
                add: false,
                applied_pose: false,
                out: false,
                last_time: time,
            },
        );
        return;
    }

    if first_frame {
        state[base] = 0.0;
    }
    if alpha == 1.0 {
        apply_rotate(
            timeline,
            skeleton,
            ApplyContext {
                time,
                alpha: 1.0,
                from,
                add: false,
                applied_pose: false,
                out: false,
                last_time: time,
            },
        );
        return;
    }

    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.rotation)
        .unwrap_or(0.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.pose_mut();

    let (r1, r2) = if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => {
                pose.rotation = setup;
                return;
            }
            MixFrom::Current => return,
            MixFrom::First => (pose.rotation, setup),
        }
    } else {
        let r1 = if from == MixFrom::Setup {
            setup
        } else {
            pose.rotation
        };
        let r2 = setup + sample_rotate(&timeline.frames, time);
        (r1, r2)
    };

    let mut total;
    let mut diff = r2 - r1;
    diff -= ((diff / 360.0 - 0.5).ceil()) * 360.0;
    if diff == 0.0 {
        total = state[base];
        // Upstream #3184 (1ad4e94bc): normalize stored total to nearest full turn when diff == 0.
        total = sign(total) * ((total.abs() / 360.0 - 0.5).ceil()) * 360.0;
        state[base] = total;
    } else {
        let (last_total, last_diff) = if first_frame {
            (0.0, diff)
        } else {
            (state[base], state[base + 1])
        };
        let loops = last_total - (last_total % 360.0);
        total = diff + loops;

        let current = diff >= 0.0;
        let mut dir = last_total >= 0.0;
        if last_diff.abs() <= 90.0 && sign(last_diff) != sign(diff) {
            if (last_total - loops).abs() > 180.0 {
                total += 360.0 * sign(last_total);
                dir = current;
            } else if loops != 0.0 {
                total -= 360.0 * sign(last_total);
            } else {
                dir = current;
            }
        }
        if dir != current {
            total += 360.0 * sign(last_total);
        }
        state[base] = total;
    }
    state[base + 1] = diff;
    pose.rotation = r1 + total * alpha;
}

#[inline]
fn sign(v: f32) -> f32 {
    if v < 0.0 {
        -1.0
    } else if v > 0.0 {
        1.0
    } else {
        0.0
    }
}

#[inline]
fn scale_mix_value(
    from: MixFrom,
    add: bool,
    out: bool,
    alpha: f32,
    current: f32,
    setup: f32,
    mult: f32,
) -> f32 {
    let value = mult * setup;
    if alpha == 1.0 && !add {
        return value;
    }
    let mut base = if from == MixFrom::Setup {
        setup
    } else {
        current
    };
    if add {
        base + (value - setup) * alpha
    } else if out {
        base + (value.abs() * sign(base) - base) * alpha
    } else {
        base = base.abs() * sign(value);
        base + (value - base) * alpha
    }
}

pub(super) fn apply_rotate(timeline: &RotateTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.rotation)
        .unwrap_or(0.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.rotation = before_first_key(from, alpha, pose.rotation, setup);
        return;
    }
    let value = sample_rotate(&timeline.frames, time);
    pose.rotation = relative_value(from, add, alpha, pose.rotation, setup, value);
}

pub(super) fn apply_translate(
    timeline: &TranslateTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let (setup_x, setup_y) = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| (b.x, b.y))
        .unwrap_or((0.0, 0.0));
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.x = before_first_key(from, alpha, pose.x, setup_x);
        pose.y = before_first_key(from, alpha, pose.y, setup_y);
        return;
    }
    let (x, y) = sample_vec2(&timeline.frames, time);
    pose.x = relative_value(from, add, alpha, pose.x, setup_x, x);
    pose.y = relative_value(from, add, alpha, pose.y, setup_y, y);
}

pub(super) fn apply_translate_x(
    timeline: &TranslateXTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.x)
        .unwrap_or(0.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.x = before_first_key(from, alpha, pose.x, setup);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.x = relative_value(from, add, alpha, pose.x, setup, value);
}

pub(super) fn apply_translate_y(
    timeline: &TranslateYTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.y)
        .unwrap_or(0.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.y = before_first_key(from, alpha, pose.y, setup);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.y = relative_value(from, add, alpha, pose.y, setup, value);
}

pub(super) fn apply_scale(timeline: &ScaleTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let (setup_x, setup_y) = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| (b.scale_x, b.scale_y))
        .unwrap_or((1.0, 1.0));
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.scale_x = before_first_key(from, alpha, pose.scale_x, setup_x);
        pose.scale_y = before_first_key(from, alpha, pose.scale_y, setup_y);
        return;
    }
    let (mx, my) = sample_vec2(&timeline.frames, time);
    pose.scale_x = scale_mix_value(from, add, out, alpha, pose.scale_x, setup_x, mx);
    pose.scale_y = scale_mix_value(from, add, out, alpha, pose.scale_y, setup_y, my);
}

pub(super) fn apply_scale_x(timeline: &ScaleXTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.scale_x)
        .unwrap_or(1.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.scale_x = before_first_key(from, alpha, pose.scale_x, setup);
        return;
    }
    let mult = sample_float(&timeline.frames, time);
    pose.scale_x = scale_mix_value(from, add, out, alpha, pose.scale_x, setup, mult);
}

pub(super) fn apply_scale_y(timeline: &ScaleYTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.scale_y)
        .unwrap_or(1.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.scale_y = before_first_key(from, alpha, pose.scale_y, setup);
        return;
    }
    let mult = sample_float(&timeline.frames, time);
    pose.scale_y = scale_mix_value(from, add, out, alpha, pose.scale_y, setup, mult);
}

pub(super) fn apply_shear(timeline: &ShearTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let (setup_x, setup_y) = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| (b.shear_x, b.shear_y))
        .unwrap_or((0.0, 0.0));
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.shear_x = before_first_key(from, alpha, pose.shear_x, setup_x);
        pose.shear_y = before_first_key(from, alpha, pose.shear_y, setup_y);
        return;
    }
    let (x, y) = sample_vec2(&timeline.frames, time);
    pose.shear_x = relative_value(from, add, alpha, pose.shear_x, setup_x, x);
    pose.shear_y = relative_value(from, add, alpha, pose.shear_y, setup_y, y);
}

pub(super) fn apply_shear_x(timeline: &ShearXTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.shear_x)
        .unwrap_or(0.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.shear_x = before_first_key(from, alpha, pose.shear_x, setup);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.shear_x = relative_value(from, add, alpha, pose.shear_x, setup, value);
}

pub(super) fn apply_shear_y(timeline: &ShearYTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time,
        alpha,
        from,
        add,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.shear_y)
        .unwrap_or(0.0);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.shear_y = before_first_key(from, alpha, pose.shear_y, setup);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.shear_y = relative_value(from, add, alpha, pose.shear_y, setup, value);
}

pub(super) fn apply_inherit(
    timeline: &InheritTimeline,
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
    let setup = skeleton
        .data
        .bones
        .get(timeline.bone_index)
        .map(|b| b.inherit)
        .unwrap_or(crate::Inherit::Normal);
    let Some(bone) = skeleton.bones.get_mut(timeline.bone_index) else {
        return;
    };
    if !bone.active {
        return;
    }
    let pose = bone.local_mut_for(applied_pose);
    if out || time < timeline.frames[0].time {
        if from != MixFrom::Current {
            pose.inherit = setup;
        }
        return;
    }
    let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
    pose.inherit = timeline.frames[frame_index].inherit;
}

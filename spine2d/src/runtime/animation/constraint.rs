use super::*;

pub(super) fn apply_ik_constraint(
    timeline: &IkConstraintTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        time,
        alpha,
        from,
        out,
        applied_pose,
        ..
    } = ctx;
    if timeline.frames.is_empty() {
        return;
    }
    let Some(constraint) = skeleton.ik_constraints.get_mut(timeline.constraint_index) else {
        return;
    };
    if !constraint.active {
        return;
    }
    let Some(data) = skeleton.data.ik_constraints.get(constraint.data_index) else {
        return;
    };
    let pose = constraint.pose_mut_for(applied_pose);

    if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => {
                pose.mix = data.mix;
                pose.softness = data.softness;
                pose.bend_direction = data.bend_direction;
                pose.compress = data.compress;
                pose.stretch = data.stretch;
            }
            MixFrom::First => {
                pose.mix += (data.mix - pose.mix) * alpha;
                pose.softness += (data.softness - pose.softness) * alpha;
                pose.bend_direction = data.bend_direction;
                pose.compress = data.compress;
                pose.stretch = data.stretch;
            }
            MixFrom::Current => {}
        }
        return;
    }

    let (mix_value, softness_value, frame_index) = sample_ik(&timeline.frames, time);
    let (base_mix, base_softness) = if from == MixFrom::Setup {
        (data.mix, data.softness)
    } else {
        (pose.mix, pose.softness)
    };
    pose.mix = base_mix + (mix_value - base_mix) * alpha;
    pose.softness = base_softness + (softness_value - base_softness) * alpha;
    if out {
        if from == MixFrom::Setup {
            pose.bend_direction = data.bend_direction;
            pose.compress = data.compress;
            pose.stretch = data.stretch;
        }
    } else {
        let f = &timeline.frames[frame_index];
        pose.bend_direction = f.bend_direction;
        pose.compress = f.compress;
        pose.stretch = f.stretch;
    }
}

pub(super) fn apply_transform_constraint(
    timeline: &TransformConstraintTimeline,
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
    let Some(constraint) = skeleton
        .transform_constraints
        .get_mut(timeline.constraint_index)
    else {
        return;
    };
    if !constraint.active {
        return;
    }
    let Some(data) = skeleton
        .data
        .transform_constraints
        .get(constraint.data_index)
    else {
        return;
    };
    let pose = constraint.pose_mut_for(applied_pose);

    if time < timeline.frames[0].time {
        match from {
            MixFrom::Setup => {
                pose.mix_rotate = data.mix_rotate;
                pose.mix_x = data.mix_x;
                pose.mix_y = data.mix_y;
                pose.mix_scale_x = data.mix_scale_x;
                pose.mix_scale_y = data.mix_scale_y;
                pose.mix_shear_y = data.mix_shear_y;
            }
            MixFrom::First => {
                pose.mix_rotate += (data.mix_rotate - pose.mix_rotate) * alpha;
                pose.mix_x += (data.mix_x - pose.mix_x) * alpha;
                pose.mix_y += (data.mix_y - pose.mix_y) * alpha;
                pose.mix_scale_x += (data.mix_scale_x - pose.mix_scale_x) * alpha;
                pose.mix_scale_y += (data.mix_scale_y - pose.mix_scale_y) * alpha;
                pose.mix_shear_y += (data.mix_shear_y - pose.mix_shear_y) * alpha;
            }
            MixFrom::Current => {}
        }
        return;
    }

    let s = sample_transform_mix(&timeline.frames, time);
    pose.mix_rotate = absolute_value(from, add, alpha, pose.mix_rotate, data.mix_rotate, s.0);
    pose.mix_x = absolute_value(from, add, alpha, pose.mix_x, data.mix_x, s.1);
    pose.mix_y = absolute_value(from, add, alpha, pose.mix_y, data.mix_y, s.2);
    pose.mix_scale_x = absolute_value(from, add, alpha, pose.mix_scale_x, data.mix_scale_x, s.3);
    pose.mix_scale_y = absolute_value(from, add, alpha, pose.mix_scale_y, data.mix_scale_y, s.4);
    pose.mix_shear_y = absolute_value(from, add, alpha, pose.mix_shear_y, data.mix_shear_y, s.5);
}

pub(super) fn apply_path_position(
    timeline: &PathConstraintPositionTimeline,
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
    let Some(constraint) = skeleton.path_constraints.get_mut(timeline.constraint_index) else {
        return;
    };
    if !constraint.active {
        return;
    }
    let Some(data) = skeleton.data.path_constraints.get(constraint.data_index) else {
        return;
    };
    let pose = constraint.pose_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.position = before_first_key(from, alpha, pose.position, data.position);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.position = absolute_value(from, add, alpha, pose.position, data.position, value);
}

pub(super) fn apply_path_spacing(
    timeline: &PathConstraintSpacingTimeline,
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
    if timeline.frames.is_empty() {
        return;
    }
    let Some(constraint) = skeleton.path_constraints.get_mut(timeline.constraint_index) else {
        return;
    };
    if !constraint.active {
        return;
    }
    let Some(data) = skeleton.data.path_constraints.get(constraint.data_index) else {
        return;
    };
    let pose = constraint.pose_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.spacing = before_first_key(from, alpha, pose.spacing, data.spacing);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.spacing = absolute_value(from, false, alpha, pose.spacing, data.spacing, value);
}

pub(super) fn apply_path_mix(
    timeline: &PathConstraintMixTimeline,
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
    let Some(constraint) = skeleton.path_constraints.get_mut(timeline.constraint_index) else {
        return;
    };
    if !constraint.active {
        return;
    }
    let Some(data) = skeleton.data.path_constraints.get(constraint.data_index) else {
        return;
    };
    let pose = constraint.pose_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.mix_rotate = before_first_key(from, alpha, pose.mix_rotate, data.mix_rotate);
        pose.mix_x = before_first_key(from, alpha, pose.mix_x, data.mix_x);
        pose.mix_y = before_first_key(from, alpha, pose.mix_y, data.mix_y);
        return;
    }
    let s = sample_path_mix(&timeline.frames, time);
    pose.mix_rotate = absolute_value(from, add, alpha, pose.mix_rotate, data.mix_rotate, s.0);
    pose.mix_x = absolute_value(from, add, alpha, pose.mix_x, data.mix_x, s.1);
    pose.mix_y = absolute_value(from, add, alpha, pose.mix_y, data.mix_y, s.2);
}

pub(super) fn apply_physics_constraint(
    timeline: &PhysicsConstraintTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    type GetSetup = fn(&crate::PhysicsConstraintData) -> f32;
    type GetCurrent = fn(&crate::PhysicsConstraintPose) -> f32;
    type SetCurrent = fn(&mut crate::PhysicsConstraintPose, f32);
    type IsGlobal = fn(&crate::PhysicsConstraintData) -> bool;

    fn apply_one_prop(
        skeleton: &mut Skeleton,
        timeline: &crate::PhysicsConstraintFloatTimeline,
        ctx: ApplyContext,
        get_setup: GetSetup,
        get_current: GetCurrent,
        set_current: SetCurrent,
        is_global: IsGlobal,
    ) {
        let constraint_index = timeline.constraint_index;
        let frames = &timeline.frames;
        let ApplyContext {
            time,
            alpha,
            from,
            add,
            applied_pose,
            ..
        } = ctx;
        if frames.is_empty() || !time.is_finite() {
            return;
        }
        let first_time = frames[0].time;
        let sampled = if time >= first_time {
            sample_float(frames, time)
        } else {
            0.0
        };

        let apply_pose = |pose: &mut crate::PhysicsConstraintPose, setup: f32| {
            let current = get_current(pose);
            let next = if time < first_time {
                before_first_key(from, alpha, current, setup)
            } else {
                absolute_value(from, add, alpha, current, setup, sampled)
            };
            set_current(pose, next);
        };

        if constraint_index == -1 {
            for c in &mut skeleton.physics_constraints {
                if !c.active {
                    continue;
                }
                let Some(data) = skeleton.data.physics_constraints.get(c.data_index) else {
                    continue;
                };
                if !is_global(data) {
                    continue;
                }
                apply_pose(c.pose_mut_for(applied_pose), get_setup(data));
            }
            return;
        }

        let idx = constraint_index as usize;
        let Some(c) = skeleton.physics_constraints.get_mut(idx) else {
            return;
        };
        if !c.active {
            return;
        }
        let Some(data) = skeleton.data.physics_constraints.get(c.data_index) else {
            return;
        };
        apply_pose(c.pose_mut_for(applied_pose), get_setup(data));
    }

    // Only wind and gravity support additive application.
    let absolute = ApplyContext { add: false, ..ctx };
    match timeline {
        PhysicsConstraintTimeline::Inertia(tl) => apply_one_prop(
            skeleton,
            tl,
            absolute,
            |d| d.inertia,
            |p| p.inertia,
            |p, v| p.inertia = v,
            |d| d.inertia_global,
        ),
        PhysicsConstraintTimeline::Strength(tl) => apply_one_prop(
            skeleton,
            tl,
            absolute,
            |d| d.strength,
            |p| p.strength,
            |p, v| p.strength = v,
            |d| d.strength_global,
        ),
        PhysicsConstraintTimeline::Damping(tl) => apply_one_prop(
            skeleton,
            tl,
            absolute,
            |d| d.damping,
            |p| p.damping,
            |p, v| p.damping = v,
            |d| d.damping_global,
        ),
        PhysicsConstraintTimeline::Mass(tl) => apply_one_prop(
            skeleton,
            tl,
            absolute,
            |d| 1.0 / d.mass_inverse,
            |p| 1.0 / p.mass_inverse,
            |p, value| {
                if value.is_finite() && value > 0.0 {
                    let inverse = value.recip();
                    if inverse.is_finite() {
                        p.mass_inverse = inverse;
                    }
                }
            },
            |d| d.mass_global,
        ),
        PhysicsConstraintTimeline::Wind(tl) => apply_one_prop(
            skeleton,
            tl,
            ctx,
            |d| d.wind,
            |p| p.wind,
            |p, v| p.wind = v,
            |d| d.wind_global,
        ),
        PhysicsConstraintTimeline::Gravity(tl) => apply_one_prop(
            skeleton,
            tl,
            ctx,
            |d| d.gravity,
            |p| p.gravity,
            |p, v| p.gravity = v,
            |d| d.gravity_global,
        ),
        PhysicsConstraintTimeline::Mix(tl) => apply_one_prop(
            skeleton,
            tl,
            absolute,
            |d| d.mix,
            |p| p.mix,
            |p, v| p.mix = v,
            |d| d.mix_global,
        ),
    }
}

pub(super) fn apply_physics_reset(
    timeline: &PhysicsConstraintResetTimeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
) {
    let ApplyContext {
        last_time, time, ..
    } = ctx;
    if !last_time.is_finite() || !time.is_finite() || timeline.frames.is_empty() {
        return;
    }

    let constraint_opt = if timeline.constraint_index != -1 {
        let idx = timeline.constraint_index as usize;
        let Some(c) = skeleton.physics_constraints.get(idx) else {
            return;
        };
        if !c.active {
            return;
        }
        Some(idx)
    } else {
        None
    };

    // A wrap crosses the tail of the previous loop and the head of this one.
    // Reset is idempotent at a fixed skeleton time.
    let crossed = timeline.frames.iter().any(|&key| {
        key.is_finite()
            && if last_time > time {
                key > last_time || (-1.0 < key && key <= time)
            } else {
                last_time < key && key <= time
            }
    });

    if crossed {
        let now = skeleton.time;
        if let Some(idx) = constraint_opt {
            skeleton.physics_constraints[idx].reset_with_time(now);
        } else {
            for c in &mut skeleton.physics_constraints {
                if c.active {
                    c.reset_with_time(now);
                }
            }
        }
    }
}

pub(super) fn apply_slider_time(
    timeline: &SliderConstraintTimeline,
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
    let Some(constraint) = skeleton
        .slider_constraints
        .get_mut(timeline.constraint_index)
    else {
        return;
    };
    if !constraint.active {
        return;
    }
    let Some(data) = skeleton.data.slider_constraints.get(constraint.data_index) else {
        return;
    };
    let pose = constraint.pose_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.time = before_first_key(from, alpha, pose.time, data.setup_time);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.time = absolute_value(from, add, alpha, pose.time, data.setup_time, value);
}

pub(super) fn apply_slider_mix(
    timeline: &SliderConstraintTimeline,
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
    let Some(constraint) = skeleton
        .slider_constraints
        .get_mut(timeline.constraint_index)
    else {
        return;
    };
    if !constraint.active {
        return;
    }
    let Some(data) = skeleton.data.slider_constraints.get(constraint.data_index) else {
        return;
    };
    let pose = constraint.pose_mut_for(applied_pose);
    if time < timeline.frames[0].time {
        pose.mix = before_first_key(from, alpha, pose.mix, data.setup_mix);
        return;
    }
    let value = sample_float(&timeline.frames, time);
    pose.mix = absolute_value(from, add, alpha, pose.mix, data.setup_mix, value);
}

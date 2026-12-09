use std::sync::Arc;

use crate::{
    AlphaTimeline, Animation, AttachmentData, AttachmentTimeline, BoneTimeline, ColorTimeline,
    Curve, DeformTimeline, DrawOrderFolderTimeline, DrawOrderTimeline, Event, EventTimeline,
    FloatFrame, IkConstraintTimeline, InheritTimeline, PathConstraintMixTimeline,
    PathConstraintPositionTimeline, PathConstraintSpacingTimeline, PathConstraintTimeline,
    PhysicsConstraintResetTimeline, PhysicsConstraintTimeline, Rgb2Timeline, RgbTimeline,
    Rgba2Timeline, RotateFrame, RotateTimeline, ScaleTimeline, ScaleXTimeline, ScaleYTimeline,
    SequenceMode, SequenceTimeline, ShearTimeline, ShearXTimeline, ShearYTimeline, Skeleton,
    SliderConstraintTimeline, Timeline, TransformConstraintTimeline, TranslateTimeline,
    TranslateXTimeline, TranslateYTimeline, Vec2Frame,
};

/// Easing curve applied to normalized progress through an animation mix.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum MixInterpolation {
    /// Advances blend weight in direct proportion to mix progress.
    #[default]
    Linear,
    /// Uses cubic smoothstep to ease both ends of the mix.
    Smooth,
    /// Uses quadratic ease-in, starting slowly and accelerating.
    SlowFast,
    /// Uses quadratic ease-out, starting quickly and decelerating.
    FastSlow,
    /// Uses circular ease-in-out for a steep transition near the midpoint.
    Circle,
}

impl MixInterpolation {
    pub(crate) fn apply(self, a: f32) -> f32 {
        match self {
            Self::Linear => a,
            Self::Smooth => a * a * (3.0 - 2.0 * a),
            Self::SlowFast => a * a,
            Self::FastSlow => -((a - 1.0) * (a - 1.0)) + 1.0,
            Self::Circle => {
                if a <= 0.5 {
                    let a = a * 2.0;
                    (1.0 - (1.0 - a * a).sqrt()) / 2.0
                } else {
                    let a = (a - 1.0) * 2.0;
                    ((1.0 - a * a).sqrt() + 1.0) / 2.0
                }
            }
        }
    }
}

/// Chooses the base pose when evaluating an animation timeline.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MixFrom {
    /// Blends from the current pose, leaving channels unchanged before their first key.
    Current,
    /// Blends from the setup pose, using the setup value before the first key.
    Setup,
    /// Blends from the current pose and toward setup before the first key for continuous channels.
    First,
}

pub(crate) struct PublicAnimationApply<'a> {
    pub(crate) last_time: f32,
    pub(crate) time: f32,
    pub(crate) looped: bool,
    pub(crate) events: Option<&'a mut Vec<Event>>,
    pub(crate) alpha: f32,
    pub(crate) from: MixFrom,
    pub(crate) add: bool,
    pub(crate) out: bool,
    pub(crate) applied_pose: bool,
}

pub(crate) const ANIMATION_STATE_SETUP: i32 = 1;
pub(crate) const ANIMATION_STATE_RETAIN: i32 = 2;

pub(crate) fn apply_animation_public(
    animation: &Animation,
    skeleton: &mut Skeleton,
    mut ctx: PublicAnimationApply<'_>,
) {
    if ctx.looped && animation.duration != 0.0 {
        ctx.time %= animation.duration;
        if ctx.last_time > 0.0 {
            ctx.last_time %= animation.duration;
        }
    }

    let mut events = ctx.events;
    for timeline in animation.timelines() {
        apply_timeline(
            timeline,
            skeleton,
            ctx.last_time,
            ctx.time,
            events.as_deref_mut(),
            ctx.alpha,
            ctx.from,
            ctx.add,
            ctx.out,
            ctx.applied_pose,
        );
    }
}

/// Applies a single Spine 4.3 [`Timeline`] matching upstream `spine-cpp@75a8048c` semantics.
///
/// Works identically for direct `Animation::apply`, `AnimationState::apply` / `applyMixingFrom`,
/// and `Slider::apply` (`applied_pose = true`).
#[expect(
    clippy::too_many_arguments,
    reason = "mirrors upstream spine-cpp Timeline::apply uniform signature"
)]
pub(crate) fn apply_timeline(
    timeline: &Timeline,
    skeleton: &mut Skeleton,
    last_time: f32,
    time: f32,
    events: Option<&mut Vec<Event>>,
    alpha: f32,
    from: MixFrom,
    add: bool,
    out: bool,
    applied_pose: bool,
) {
    match timeline {
        Timeline::Event(t) => {
            if let Some(out_events) = events {
                collect_animation_events(t, last_time, time, out_events);
            }
        }
        Timeline::SlotAttachment(t) => {
            apply_attachment_direct(t, skeleton, time, from, out, applied_pose);
        }
        Timeline::Deform(t) => {
            apply_deform(t, skeleton, time, alpha, from, add, applied_pose);
        }
        Timeline::Sequence(t) => {
            apply_sequence(t, skeleton, time, from, out, applied_pose);
        }
        Timeline::Bone(b) => match b {
            BoneTimeline::Rotate(t) => {
                apply_rotate(t, skeleton, time, alpha, from, add, applied_pose);
            }
            BoneTimeline::Translate(t) => {
                apply_translate(t, skeleton, time, alpha, from, add, applied_pose);
            }
            BoneTimeline::TranslateX(t) => {
                apply_translate_x(t, skeleton, time, alpha, from, add, applied_pose);
            }
            BoneTimeline::TranslateY(t) => {
                apply_translate_y(t, skeleton, time, alpha, from, add, applied_pose);
            }
            BoneTimeline::Scale(t) => {
                apply_scale(t, skeleton, time, alpha, from, add, out, applied_pose);
            }
            BoneTimeline::ScaleX(t) => {
                apply_scale_x(t, skeleton, time, alpha, from, add, out, applied_pose);
            }
            BoneTimeline::ScaleY(t) => {
                apply_scale_y(t, skeleton, time, alpha, from, add, out, applied_pose);
            }
            BoneTimeline::Shear(t) => {
                apply_shear(t, skeleton, time, alpha, from, add, applied_pose);
            }
            BoneTimeline::ShearX(t) => {
                apply_shear_x(t, skeleton, time, alpha, from, add, applied_pose);
            }
            BoneTimeline::ShearY(t) => {
                apply_shear_y(t, skeleton, time, alpha, from, add, applied_pose);
            }
            BoneTimeline::Inherit(t) => {
                apply_inherit(t, skeleton, time, from, out, applied_pose);
            }
        },
        Timeline::SlotColor(t) => {
            apply_slot_color(t, skeleton, time, alpha, from, applied_pose);
        }
        Timeline::SlotRgb(t) => {
            apply_slot_rgb(t, skeleton, time, alpha, from, applied_pose);
        }
        Timeline::SlotAlpha(t) => {
            apply_slot_alpha(t, skeleton, time, alpha, from, applied_pose);
        }
        Timeline::SlotRgba2(t) => {
            apply_slot_rgba2(t, skeleton, time, alpha, from, applied_pose);
        }
        Timeline::SlotRgb2(t) => {
            apply_slot_rgb2(t, skeleton, time, alpha, from, applied_pose);
        }
        Timeline::IkConstraint(t) => {
            apply_ik_constraint(t, skeleton, time, alpha, from, out, applied_pose);
        }
        Timeline::TransformConstraint(t) => {
            apply_transform_constraint(t, skeleton, time, alpha, from, add, applied_pose);
        }
        Timeline::PathConstraint(p) => match p {
            PathConstraintTimeline::Position(t) => {
                apply_path_position(t, skeleton, time, alpha, from, add, applied_pose);
            }
            PathConstraintTimeline::Spacing(t) => {
                apply_path_spacing(t, skeleton, time, alpha, from, applied_pose);
            }
            PathConstraintTimeline::Mix(t) => {
                apply_path_mix(t, skeleton, time, alpha, from, add, applied_pose);
            }
        },
        Timeline::PhysicsConstraint(p) => {
            apply_physics_constraint(p, skeleton, time, alpha, from, add, applied_pose);
        }
        Timeline::PhysicsReset(t) => {
            apply_physics_reset(t, skeleton, last_time, time);
        }
        Timeline::SliderTime(t) => {
            apply_slider_time(t, skeleton, time, alpha, from, add, applied_pose);
        }
        Timeline::SliderMix(t) => {
            apply_slider_mix(t, skeleton, time, alpha, from, add, applied_pose);
        }
        Timeline::DrawOrder(t) => {
            apply_draw_order(t, skeleton, time, from, out, applied_pose);
        }
        Timeline::DrawOrderFolder(t) => {
            apply_draw_order_folder(t, skeleton, time, from, out, applied_pose);
        }
    }
}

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
        apply_rotate(timeline, skeleton, time, alpha, from, false, false);
        return;
    }

    if first_frame {
        state[base] = 0.0;
    }
    if alpha == 1.0 {
        apply_rotate(timeline, skeleton, time, 1.0, from, false, false);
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

fn collect_animation_events_single_range(
    events: &[Event],
    last_time: f32,
    time: f32,
    out: &mut Vec<Event>,
) {
    if events.is_empty() || last_time >= events[events.len() - 1].time() || time < events[0].time()
    {
        return;
    }
    let mut frame_index = if last_time < events[0].time() {
        0
    } else {
        let mut index = search_next_frame(events, last_time, Event::time);
        if index >= events.len() {
            return;
        }
        let frame_time = events[index].time();
        while index > 0 && events[index - 1].time() == frame_time {
            index -= 1;
        }
        index
    };

    while frame_index < events.len() && time >= events[frame_index].time() {
        out.push(events[frame_index].clone());
        frame_index += 1;
    }
}

pub(crate) fn collect_animation_events(
    timeline: &EventTimeline,
    last_time: f32,
    time: f32,
    out: &mut Vec<Event>,
) {
    let events = timeline.events();
    if events.is_empty() || !last_time.is_finite() || !time.is_finite() {
        return;
    }

    if last_time > time {
        collect_animation_events_single_range(events, last_time, f32::MAX, out);
        collect_animation_events_single_range(events, -1.0, time, out);
    } else {
        collect_animation_events_single_range(events, last_time, time, out);
    }
}

pub(crate) fn collect_animation_events_reverse(
    timeline: &EventTimeline,
    duration: f32,
    animation_last: f32,
    animation_time: f32,
    out: &mut Vec<Event>,
) {
    let events = timeline.events();
    if events.is_empty()
        || !duration.is_finite()
        || !animation_last.is_finite()
        || !animation_time.is_finite()
    {
        return;
    }

    let from = duration - animation_last;
    let to = duration - animation_time;

    if from >= to {
        for ev in events {
            let t = ev.time();
            if t < to {
                continue;
            }
            if t >= from {
                break;
            }
            out.push(ev.clone());
        }
    } else {
        for ev in events {
            if ev.time() >= from {
                break;
            }
            out.push(ev.clone());
        }

        let mut index = 0usize;
        while index < events.len() && events[index].time() < to {
            index += 1;
        }
        for ev in &events[index..] {
            out.push(ev.clone());
        }
    }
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
fn before_first_key(from: MixFrom, alpha: f32, current: f32, setup: f32) -> f32 {
    match from {
        MixFrom::Setup => setup,
        MixFrom::First => current + (setup - current) * alpha,
        MixFrom::Current => current,
    }
}

#[inline]
fn relative_value(
    from: MixFrom,
    add: bool,
    alpha: f32,
    current: f32,
    setup: f32,
    value: f32,
) -> f32 {
    if from == MixFrom::Setup {
        setup + value * alpha
    } else if add {
        current + value * alpha
    } else {
        current + (value + setup - current) * alpha
    }
}

#[inline]
fn absolute_value(
    from: MixFrom,
    add: bool,
    alpha: f32,
    current: f32,
    setup: f32,
    value: f32,
) -> f32 {
    if from == MixFrom::Setup {
        setup + if add { value } else { value - setup } * alpha
    } else {
        current + if add { value } else { value - current } * alpha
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

fn slot_bone_active(skeleton: &Skeleton, slot_index: usize) -> bool {
    skeleton
        .slots
        .get(slot_index)
        .and_then(|slot| skeleton.bones.get(slot.bone))
        .is_some_and(|bone| bone.active)
}

fn apply_attachment_direct(
    timeline: &AttachmentTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    from: MixFrom,
    out: bool,
    applied_pose: bool,
) {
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

fn apply_rotate(
    timeline: &RotateTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_translate(
    timeline: &TranslateTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_translate_x(
    timeline: &TranslateXTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_translate_y(
    timeline: &TranslateYTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

#[expect(
    clippy::too_many_arguments,
    reason = "matches upstream ScaleTimeline::_apply parameters"
)]
fn apply_scale(
    timeline: &ScaleTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    out: bool,
    applied_pose: bool,
) {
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

#[expect(
    clippy::too_many_arguments,
    reason = "matches upstream ScaleXTimeline::_apply parameters"
)]
fn apply_scale_x(
    timeline: &ScaleXTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    out: bool,
    applied_pose: bool,
) {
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

#[expect(
    clippy::too_many_arguments,
    reason = "matches upstream ScaleYTimeline::_apply parameters"
)]
fn apply_scale_y(
    timeline: &ScaleYTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    out: bool,
    applied_pose: bool,
) {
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

fn apply_shear(
    timeline: &ShearTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_shear_x(
    timeline: &ShearXTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_shear_y(
    timeline: &ShearYTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_inherit(
    timeline: &InheritTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    from: MixFrom,
    out: bool,
    applied_pose: bool,
) {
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

fn apply_slot_color(
    timeline: &ColorTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    applied_pose: bool,
) {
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

fn apply_slot_rgb(
    timeline: &RgbTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    applied_pose: bool,
) {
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

fn apply_slot_alpha(
    timeline: &AlphaTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    applied_pose: bool,
) {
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

fn apply_slot_rgba2(
    timeline: &Rgba2Timeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    applied_pose: bool,
) {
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

fn apply_slot_rgb2(
    timeline: &Rgb2Timeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    applied_pose: bool,
) {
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

fn apply_ik_constraint(
    timeline: &IkConstraintTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    out: bool,
    applied_pose: bool,
) {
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

fn apply_transform_constraint(
    timeline: &TransformConstraintTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_path_position(
    timeline: &PathConstraintPositionTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_path_spacing(
    timeline: &PathConstraintSpacingTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    applied_pose: bool,
) {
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

fn apply_path_mix(
    timeline: &PathConstraintMixTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_physics_constraint(
    timeline: &PhysicsConstraintTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    entry_add: bool,
    applied_pose: bool,
) {
    type GetSetup = fn(&crate::PhysicsConstraintData) -> f32;
    type GetCurrent = fn(&crate::PhysicsConstraintPose) -> f32;
    type SetCurrent = fn(&mut crate::PhysicsConstraintPose, f32);
    type IsGlobal = fn(&crate::PhysicsConstraintData) -> bool;

    #[expect(
        clippy::too_many_arguments,
        reason = "internal helper dispatching across 7 physics constraint properties"
    )]
    fn apply_one_prop(
        skeleton: &mut Skeleton,
        constraint_index: i32,
        frames: &[FloatFrame],
        time: f32,
        alpha: f32,
        from: MixFrom,
        add: bool,
        applied_pose: bool,
        get_setup: GetSetup,
        get_current: GetCurrent,
        set_current: SetCurrent,
        is_global: IsGlobal,
    ) {
        if frames.is_empty() {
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

    match timeline {
        PhysicsConstraintTimeline::Inertia(tl) => apply_one_prop(
            skeleton,
            tl.constraint_index,
            &tl.frames,
            time,
            alpha,
            from,
            false,
            applied_pose,
            |d| d.inertia,
            |p| p.inertia,
            |p, v| p.inertia = v,
            |d| d.inertia_global,
        ),
        PhysicsConstraintTimeline::Strength(tl) => apply_one_prop(
            skeleton,
            tl.constraint_index,
            &tl.frames,
            time,
            alpha,
            from,
            false,
            applied_pose,
            |d| d.strength,
            |p| p.strength,
            |p, v| p.strength = v,
            |d| d.strength_global,
        ),
        PhysicsConstraintTimeline::Damping(tl) => apply_one_prop(
            skeleton,
            tl.constraint_index,
            &tl.frames,
            time,
            alpha,
            from,
            false,
            applied_pose,
            |d| d.damping,
            |p| p.damping,
            |p, v| p.damping = v,
            |d| d.damping_global,
        ),
        PhysicsConstraintTimeline::Mass(tl) => apply_one_prop(
            skeleton,
            tl.constraint_index,
            &tl.frames,
            time,
            alpha,
            from,
            false,
            applied_pose,
            |d| 1.0 / d.mass_inverse,
            |p| 1.0 / p.mass_inverse,
            |p, v| p.mass_inverse = 1.0 / v,
            |d| d.mass_global,
        ),
        PhysicsConstraintTimeline::Wind(tl) => apply_one_prop(
            skeleton,
            tl.constraint_index,
            &tl.frames,
            time,
            alpha,
            from,
            entry_add,
            applied_pose,
            |d| d.wind,
            |p| p.wind,
            |p, v| p.wind = v,
            |d| d.wind_global,
        ),
        PhysicsConstraintTimeline::Gravity(tl) => apply_one_prop(
            skeleton,
            tl.constraint_index,
            &tl.frames,
            time,
            alpha,
            from,
            entry_add,
            applied_pose,
            |d| d.gravity,
            |p| p.gravity,
            |p, v| p.gravity = v,
            |d| d.gravity_global,
        ),
        PhysicsConstraintTimeline::Mix(tl) => apply_one_prop(
            skeleton,
            tl.constraint_index,
            &tl.frames,
            time,
            alpha,
            from,
            false,
            applied_pose,
            |d| d.mix,
            |p| p.mix,
            |p, v| p.mix = v,
            |d| d.mix_global,
        ),
    }
}

fn apply_physics_reset(
    timeline: &PhysicsConstraintResetTimeline,
    skeleton: &mut Skeleton,
    mut last_time: f32,
    time: f32,
) {
    if timeline.frames.is_empty() {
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

    if last_time > time {
        apply_physics_reset(timeline, skeleton, last_time, f32::MAX);
        last_time = -1.0;
    } else if last_time >= timeline.frames[timeline.frames.len() - 1] {
        return;
    }
    if time < timeline.frames[0] {
        return;
    }

    let crossed = if last_time < timeline.frames[0] {
        true
    } else {
        let next_frame = search_next_frame(&timeline.frames, last_time, |frame| *frame);
        timeline
            .frames
            .get(next_frame)
            .is_some_and(|&next| time >= next)
    };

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

fn apply_slider_time(
    timeline: &SliderConstraintTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_slider_mix(
    timeline: &SliderConstraintTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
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

fn apply_draw_order(
    timeline: &DrawOrderTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    from: MixFrom,
    out: bool,
    applied_pose: bool,
) {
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

fn apply_draw_order_folder(
    timeline: &DrawOrderFolderTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    from: MixFrom,
    out: bool,
    applied_pose: bool,
) {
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

fn slot_matches_timeline_attachment(
    slots: &[crate::Slot],
    bones: &[crate::Bone],
    slot_index: usize,
    timeline_attachment_id: u32,
    applied_pose: bool,
) -> bool {
    let Some(slot) = slots.get(slot_index) else {
        return false;
    };
    if !bones.get(slot.bone).is_some_and(|b| b.active) {
        return false;
    }
    slot.pose_for(applied_pose)
        .attachment()
        .is_some_and(|a| a.timeline_attachment_id() == timeline_attachment_id)
}

fn apply_deform(
    timeline: &DeformTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    alpha: f32,
    from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
    if timeline.frames.is_empty() || timeline.vertex_count == 0 {
        return;
    }

    let data = &skeleton.data;
    let bones = &skeleton.bones;
    let slots = &mut skeleton.slots;

    let timeline_slots: &[usize] = data
        .find_skin(timeline.skin.as_ref())
        .and_then(|s| s.attachment(timeline.slot_index, timeline.attachment.as_ref()))
        .map(AttachmentData::timeline_slots)
        .unwrap_or(&[]);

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

    if !time.is_finite() {
        return;
    }

    if time < timeline.frames[0].time {
        apply_deform_before_first_slot(
            timeline,
            slots,
            bones,
            timeline.slot_index,
            alpha,
            from,
            applied_pose,
        );
        for &slot_index in timeline_slots {
            apply_deform_before_first_slot(
                timeline,
                slots,
                bones,
                slot_index,
                alpha,
                from,
                applied_pose,
            );
        }
        return;
    }

    let last_index = timeline.frames.len() - 1;
    let (v1, v2, percent): (&[f32], Option<&[f32]>, f32) =
        if time >= timeline.frames[last_index].time {
            (&timeline.frames[last_index].vertices, None, 0.0)
        } else {
            let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
            if frame_index + 1 >= timeline.frames.len() {
                (&timeline.frames[frame_index].vertices, None, 0.0)
            } else {
                let prev = &timeline.frames[frame_index];
                let next = &timeline.frames[frame_index + 1];
                let denom = next.time - prev.time;
                let p = if denom.abs() <= 1.0e-12 {
                    0.0
                } else {
                    curve_value(prev.curve, time, prev.time, 0.0, next.time, 1.0)
                };
                (&prev.vertices, Some(&next.vertices), p)
            }
        };

    apply_deform_to_slot(
        timeline,
        slots,
        bones,
        timeline.slot_index,
        v1,
        v2,
        percent,
        alpha,
        from,
        add,
        applied_pose,
    );
    for &slot_index in timeline_slots {
        apply_deform_to_slot(
            timeline,
            slots,
            bones,
            slot_index,
            v1,
            v2,
            percent,
            alpha,
            from,
            add,
            applied_pose,
        );
    }
}

fn apply_deform_before_first_slot(
    timeline: &DeformTimeline,
    slots: &mut [crate::Slot],
    bones: &[crate::Bone],
    slot_index: usize,
    alpha: f32,
    mut from: MixFrom,
    applied_pose: bool,
) {
    if !slot_matches_timeline_attachment(
        slots,
        bones,
        slot_index,
        timeline.timeline_attachment_id,
        applied_pose,
    ) {
        return;
    }

    let pose = slots[slot_index].pose_mut_for(applied_pose);
    if pose.deform.is_empty() {
        from = MixFrom::Setup;
    }
    match from {
        MixFrom::Setup => pose.deform.clear(),
        MixFrom::First => {
            if alpha == 1.0 {
                pose.deform.clear();
                return;
            }
            ensure_len_with_zeros(&mut pose.deform, timeline.vertex_count);
            if let Some(setup) = timeline.setup_vertices.as_deref() {
                for (d, &s) in pose.deform.iter_mut().zip(setup.iter()) {
                    *d += (s - *d) * alpha;
                }
            } else {
                let a = 1.0 - alpha;
                for d in &mut pose.deform {
                    *d *= a;
                }
            }
        }
        MixFrom::Current => {}
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "mirrors upstream DeformTimeline::applyToPose zero-allocation loop"
)]
fn apply_deform_to_slot(
    timeline: &DeformTimeline,
    slots: &mut [crate::Slot],
    bones: &[crate::Bone],
    slot_index: usize,
    v1: &[f32],
    v2: Option<&[f32]>,
    percent: f32,
    alpha: f32,
    mut from: MixFrom,
    add: bool,
    applied_pose: bool,
) {
    if !slot_matches_timeline_attachment(
        slots,
        bones,
        slot_index,
        timeline.timeline_attachment_id,
        applied_pose,
    ) {
        return;
    }

    let pose = slots[slot_index].pose_mut_for(applied_pose);
    if pose.deform.is_empty() {
        from = MixFrom::Setup;
    }
    let from_setup = from == MixFrom::Setup;
    let vertex_count = timeline.vertex_count;
    ensure_len_with_zeros(&mut pose.deform, vertex_count);
    let deform = &mut pose.deform[..vertex_count];
    let setup = timeline.setup_vertices.as_deref();

    match v2 {
        None => {
            if alpha == 1.0 {
                if add && !from_setup {
                    if let Some(setup) = setup {
                        for (i, d) in deform.iter_mut().enumerate() {
                            let val = v1.get(i).copied().unwrap_or(0.0);
                            let s = setup.get(i).copied().unwrap_or(0.0);
                            *d += val - s;
                        }
                    } else {
                        for (i, d) in deform.iter_mut().enumerate() {
                            *d += v1.get(i).copied().unwrap_or(0.0);
                        }
                    }
                } else {
                    for (i, d) in deform.iter_mut().enumerate() {
                        *d = v1.get(i).copied().unwrap_or(0.0);
                    }
                }
            } else if from_setup {
                if let Some(setup) = setup {
                    for (i, d) in deform.iter_mut().enumerate() {
                        let s = setup.get(i).copied().unwrap_or(0.0);
                        let val = v1.get(i).copied().unwrap_or(0.0);
                        *d = s + (val - s) * alpha;
                    }
                } else {
                    for (i, d) in deform.iter_mut().enumerate() {
                        *d = v1.get(i).copied().unwrap_or(0.0) * alpha;
                    }
                }
            } else if add {
                if let Some(setup) = setup {
                    for (i, d) in deform.iter_mut().enumerate() {
                        let val = v1.get(i).copied().unwrap_or(0.0);
                        let s = setup.get(i).copied().unwrap_or(0.0);
                        *d += (val - s) * alpha;
                    }
                } else {
                    for (i, d) in deform.iter_mut().enumerate() {
                        *d += v1.get(i).copied().unwrap_or(0.0) * alpha;
                    }
                }
            } else {
                for (i, d) in deform.iter_mut().enumerate() {
                    let val = v1.get(i).copied().unwrap_or(0.0);
                    *d += (val - *d) * alpha;
                }
            }
        }
        Some(v2) => {
            if alpha == 1.0 {
                if add && !from_setup {
                    if let Some(setup) = setup {
                        for (i, d) in deform.iter_mut().enumerate() {
                            let p = v1.get(i).copied().unwrap_or(0.0);
                            let n = v2.get(i).copied().unwrap_or(p);
                            let s = setup.get(i).copied().unwrap_or(0.0);
                            *d += p + (n - p) * percent - s;
                        }
                    } else {
                        for (i, d) in deform.iter_mut().enumerate() {
                            let p = v1.get(i).copied().unwrap_or(0.0);
                            let n = v2.get(i).copied().unwrap_or(p);
                            *d += p + (n - p) * percent;
                        }
                    }
                } else if percent == 0.0 {
                    for (i, d) in deform.iter_mut().enumerate() {
                        *d = v1.get(i).copied().unwrap_or(0.0);
                    }
                } else {
                    for (i, d) in deform.iter_mut().enumerate() {
                        let p = v1.get(i).copied().unwrap_or(0.0);
                        let n = v2.get(i).copied().unwrap_or(p);
                        *d = p + (n - p) * percent;
                    }
                }
            } else if from_setup {
                if let Some(setup) = setup {
                    for (i, d) in deform.iter_mut().enumerate() {
                        let p = v1.get(i).copied().unwrap_or(0.0);
                        let n = v2.get(i).copied().unwrap_or(p);
                        let s = setup.get(i).copied().unwrap_or(0.0);
                        *d = s + (p + (n - p) * percent - s) * alpha;
                    }
                } else {
                    for (i, d) in deform.iter_mut().enumerate() {
                        let p = v1.get(i).copied().unwrap_or(0.0);
                        let n = v2.get(i).copied().unwrap_or(p);
                        *d = (p + (n - p) * percent) * alpha;
                    }
                }
            } else if add {
                if let Some(setup) = setup {
                    for (i, d) in deform.iter_mut().enumerate() {
                        let p = v1.get(i).copied().unwrap_or(0.0);
                        let n = v2.get(i).copied().unwrap_or(p);
                        let s = setup.get(i).copied().unwrap_or(0.0);
                        *d += (p + (n - p) * percent - s) * alpha;
                    }
                } else {
                    for (i, d) in deform.iter_mut().enumerate() {
                        let p = v1.get(i).copied().unwrap_or(0.0);
                        let n = v2.get(i).copied().unwrap_or(p);
                        *d += (p + (n - p) * percent) * alpha;
                    }
                }
            } else {
                for (i, d) in deform.iter_mut().enumerate() {
                    let p = v1.get(i).copied().unwrap_or(0.0);
                    let n = v2.get(i).copied().unwrap_or(p);
                    *d += (p + (n - p) * percent - *d) * alpha;
                }
            }
        }
    }
}

fn ensure_len_with_zeros(buf: &mut Vec<f32>, len: usize) {
    if buf.len() != len {
        buf.clear();
        buf.resize(len, 0.0);
    }
}

fn apply_sequence(
    timeline: &SequenceTimeline,
    skeleton: &mut Skeleton,
    time: f32,
    from: MixFrom,
    out: bool,
    applied_pose: bool,
) {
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
            let raw = (f64::from(time) - f64::from(f.time)) / f64::from(f.delay) + 0.0001;
            if raw.is_finite() {
                raw.clamp(i32::MIN as f64, i32::MAX as f64) as i64
            } else if raw.is_sign_positive() {
                i64::from(i32::MAX)
            } else {
                i64::from(i32::MIN)
            }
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

#[inline]
fn search_next_frame<T>(frames: &[T], target: f32, frame_time: impl Fn(&T) -> f32) -> usize {
    for (idx, frame) in frames.iter().enumerate().skip(1) {
        if frame_time(frame) > target {
            return idx;
        }
    }
    frames.len()
}

#[inline]
fn search_frame_index<T>(frames: &[T], target: f32, frame_time: impl Fn(&T) -> f32) -> usize {
    search_next_frame(frames, target, frame_time).saturating_sub(1)
}

fn sample_float(frames: &[FloatFrame], time: f32) -> f32 {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return frames[0].value;
    }
    if index >= frames.len() {
        return frames[frames.len() - 1].value;
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    curve_value(
        prev.curve, time, prev.time, prev.value, next.time, next.value,
    )
}

fn sample_rotate(frames: &[RotateFrame], time: f32) -> f32 {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return frames[0].angle;
    }
    if index >= frames.len() {
        return frames[frames.len() - 1].angle;
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    curve_value(
        prev.curve, time, prev.time, prev.angle, next.time, next.angle,
    )
}

fn sample_vec2(frames: &[Vec2Frame], time: f32) -> (f32, f32) {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return (frames[0].x, frames[0].y);
    }
    if index >= frames.len() {
        let f = &frames[frames.len() - 1];
        return (f.x, f.y);
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    (
        curve_value(prev.curve[0], time, prev.time, prev.x, next.time, next.x),
        curve_value(prev.curve[1], time, prev.time, prev.y, next.time, next.y),
    )
}

fn sample_color(frames: &[crate::ColorFrame], time: f32) -> [f32; 4] {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return frames[0].color;
    }
    if index >= frames.len() {
        return frames[frames.len() - 1].color;
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    [
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.color[0],
            next.time,
            next.color[0],
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.color[1],
            next.time,
            next.color[1],
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.color[2],
            next.time,
            next.color[2],
        ),
        curve_value(
            prev.curve[3],
            time,
            prev.time,
            prev.color[3],
            next.time,
            next.color[3],
        ),
    ]
}

fn sample_rgb(frames: &[crate::RgbFrame], time: f32) -> [f32; 3] {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return frames[0].color;
    }
    if index >= frames.len() {
        return frames[frames.len() - 1].color;
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    [
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.color[0],
            next.time,
            next.color[0],
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.color[1],
            next.time,
            next.color[1],
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.color[2],
            next.time,
            next.color[2],
        ),
    ]
}

fn sample_alpha(frames: &[crate::AlphaFrame], time: f32) -> f32 {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return frames[0].alpha;
    }
    if index >= frames.len() {
        return frames[frames.len() - 1].alpha;
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    curve_value(
        prev.curve, time, prev.time, prev.alpha, next.time, next.alpha,
    )
}

fn sample_rgba2(frames: &[crate::Rgba2Frame], time: f32) -> ([f32; 4], [f32; 3]) {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return (frames[0].light, frames[0].dark);
    }
    if index >= frames.len() {
        let f = &frames[frames.len() - 1];
        return (f.light, f.dark);
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    (
        [
            curve_value(
                prev.curve[0],
                time,
                prev.time,
                prev.light[0],
                next.time,
                next.light[0],
            ),
            curve_value(
                prev.curve[1],
                time,
                prev.time,
                prev.light[1],
                next.time,
                next.light[1],
            ),
            curve_value(
                prev.curve[2],
                time,
                prev.time,
                prev.light[2],
                next.time,
                next.light[2],
            ),
            curve_value(
                prev.curve[3],
                time,
                prev.time,
                prev.light[3],
                next.time,
                next.light[3],
            ),
        ],
        [
            curve_value(
                prev.curve[4],
                time,
                prev.time,
                prev.dark[0],
                next.time,
                next.dark[0],
            ),
            curve_value(
                prev.curve[5],
                time,
                prev.time,
                prev.dark[1],
                next.time,
                next.dark[1],
            ),
            curve_value(
                prev.curve[6],
                time,
                prev.time,
                prev.dark[2],
                next.time,
                next.dark[2],
            ),
        ],
    )
}

fn sample_rgb2(frames: &[crate::Rgb2Frame], time: f32) -> ([f32; 3], [f32; 3]) {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return (frames[0].light, frames[0].dark);
    }
    if index >= frames.len() {
        let f = &frames[frames.len() - 1];
        return (f.light, f.dark);
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    (
        [
            curve_value(
                prev.curve[0],
                time,
                prev.time,
                prev.light[0],
                next.time,
                next.light[0],
            ),
            curve_value(
                prev.curve[1],
                time,
                prev.time,
                prev.light[1],
                next.time,
                next.light[1],
            ),
            curve_value(
                prev.curve[2],
                time,
                prev.time,
                prev.light[2],
                next.time,
                next.light[2],
            ),
        ],
        [
            curve_value(
                prev.curve[3],
                time,
                prev.time,
                prev.dark[0],
                next.time,
                next.dark[0],
            ),
            curve_value(
                prev.curve[4],
                time,
                prev.time,
                prev.dark[1],
                next.time,
                next.dark[1],
            ),
            curve_value(
                prev.curve[5],
                time,
                prev.time,
                prev.dark[2],
                next.time,
                next.dark[2],
            ),
        ],
    )
}

fn sample_ik(frames: &[crate::IkFrame], time: f32) -> (f32, f32, usize) {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        return (frames[0].mix, frames[0].softness, 0);
    }
    if index >= frames.len() {
        let last = frames.len() - 1;
        return (frames[last].mix, frames[last].softness, last);
    }
    let frame_index = index - 1;
    let prev = &frames[frame_index];
    let next = &frames[index];
    (
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.mix,
            next.time,
            next.mix,
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.softness,
            next.time,
            next.softness,
        ),
        frame_index,
    )
}

fn sample_transform_mix(
    frames: &[crate::TransformFrame],
    time: f32,
) -> (f32, f32, f32, f32, f32, f32) {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        let f = &frames[0];
        return (
            f.mix_rotate,
            f.mix_x,
            f.mix_y,
            f.mix_scale_x,
            f.mix_scale_y,
            f.mix_shear_y,
        );
    }
    if index >= frames.len() {
        let f = &frames[frames.len() - 1];
        return (
            f.mix_rotate,
            f.mix_x,
            f.mix_y,
            f.mix_scale_x,
            f.mix_scale_y,
            f.mix_shear_y,
        );
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    (
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.mix_rotate,
            next.time,
            next.mix_rotate,
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.mix_x,
            next.time,
            next.mix_x,
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.mix_y,
            next.time,
            next.mix_y,
        ),
        curve_value(
            prev.curve[3],
            time,
            prev.time,
            prev.mix_scale_x,
            next.time,
            next.mix_scale_x,
        ),
        curve_value(
            prev.curve[4],
            time,
            prev.time,
            prev.mix_scale_y,
            next.time,
            next.mix_scale_y,
        ),
        curve_value(
            prev.curve[5],
            time,
            prev.time,
            prev.mix_shear_y,
            next.time,
            next.mix_shear_y,
        ),
    )
}

fn sample_path_mix(frames: &[crate::PathMixFrame], time: f32) -> (f32, f32, f32) {
    let index = search_next_frame(frames, time, |f| f.time);
    if index == 0 {
        let f = &frames[0];
        return (f.mix_rotate, f.mix_x, f.mix_y);
    }
    if index >= frames.len() {
        let f = &frames[frames.len() - 1];
        return (f.mix_rotate, f.mix_x, f.mix_y);
    }
    let prev = &frames[index - 1];
    let next = &frames[index];
    (
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.mix_rotate,
            next.time,
            next.mix_rotate,
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.mix_x,
            next.time,
            next.mix_x,
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.mix_y,
            next.time,
            next.mix_y,
        ),
    )
}

fn curve_value(curve: Curve, time: f32, time1: f32, value1: f32, time2: f32, value2: f32) -> f32 {
    let denom = time2 - time1;
    if denom.abs() <= 1.0e-12 {
        return value2;
    }

    match curve {
        Curve::Linear => {
            let t = (time - time1) / denom;
            value1 + (value2 - value1) * t
        }
        Curve::Stepped => value1,
        Curve::Bezier { cx1, cy1, cx2, cy2 } => {
            bezier_value(time, time1, value1, cx1, cy1, cx2, cy2, time2, value2)
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "matches upstream CurveTimeline::getBezierValue formula"
)]
fn bezier_value(
    time: f32,
    time1: f32,
    value1: f32,
    cx1: f32,
    cy1: f32,
    cx2: f32,
    cy2: f32,
    time2: f32,
    value2: f32,
) -> f32 {
    const BEZIER_SIZE: usize = 18;

    let tmpx = (time1 - cx1 * 2.0 + cx2) * 0.03;
    let tmpy = (value1 - cy1 * 2.0 + cy2) * 0.03;
    let dddx = ((cx1 - cx2) * 3.0 - time1 + time2) * 0.006;
    let dddy = ((cy1 - cy2) * 3.0 - value1 + value2) * 0.006;
    let mut ddx = tmpx * 2.0 + dddx;
    let mut ddy = tmpy * 2.0 + dddy;
    let mut dx = (cx1 - time1) * 0.3 + tmpx + dddx * 0.16666667;
    let mut dy = (cy1 - value1) * 0.3 + tmpy + dddy * 0.16666667;

    let mut x = time1 + dx;
    let mut y = value1 + dy;

    let mut points = [0.0f32; BEZIER_SIZE];
    for i in (0..BEZIER_SIZE).step_by(2) {
        points[i] = x;
        points[i + 1] = y;
        dx += ddx;
        dy += ddy;
        ddx += dddx;
        ddy += dddy;
        x += dx;
        y += dy;
    }

    if points[0] > time {
        let denom = points[0] - time1;
        if denom.abs() <= 1.0e-12 {
            return value1;
        }
        return value1 + (time - time1) / denom * (points[1] - value1);
    }

    for i in (2..BEZIER_SIZE).step_by(2) {
        if points[i] >= time {
            let px = points[i - 2];
            let py = points[i - 1];
            let denom = points[i] - px;
            if denom.abs() <= 1.0e-12 {
                return py;
            }
            return py + (time - px) / denom * (points[i + 1] - py);
        }
    }

    let px = points[BEZIER_SIZE - 2];
    let py = points[BEZIER_SIZE - 1];
    let denom = time2 - px;
    if denom.abs() <= 1.0e-12 {
        return py;
    }
    py + (time - px) / denom * (value2 - py)
}

mod bone;
mod constraint;
mod deform;
mod sampling;
mod slot;

pub(crate) use bone::apply_rotate_mixed;
use bone::*;
use constraint::*;
use deform::*;
use sampling::*;
pub(crate) use slot::apply_attachment_state_timeline;
use slot::*;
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
            ApplyContext {
                last_time: ctx.last_time,
                time: ctx.time,
                alpha: ctx.alpha,
                from: ctx.from,
                add: ctx.add,
                out: ctx.out,
                applied_pose: ctx.applied_pose,
            },
            events.as_deref_mut(),
        );
    }
}

#[derive(Clone, Copy)]
pub(super) struct ApplyContext {
    pub(super) last_time: f32,
    pub(super) time: f32,
    pub(super) alpha: f32,
    pub(super) from: MixFrom,
    pub(super) add: bool,
    pub(super) out: bool,
    pub(super) applied_pose: bool,
}

/// Applies a single Spine 4.3 [`Timeline`] matching upstream `spine-cpp@75a8048c` semantics.
///
/// Works identically for direct `Animation::apply`, `AnimationState::apply` / `applyMixingFrom`,
/// and `Slider::apply` (`applied_pose = true`).
pub(crate) fn apply_timeline(
    timeline: &Timeline,
    skeleton: &mut Skeleton,
    ctx: ApplyContext,
    events: Option<&mut Vec<Event>>,
) {
    match timeline {
        Timeline::Event(t) => {
            if let Some(out_events) = events {
                collect_animation_events(t, ctx.last_time, ctx.time, out_events);
            }
        }
        Timeline::SlotAttachment(t) => apply_attachment_direct(t, skeleton, ctx),
        Timeline::Deform(t) => apply_deform(t, skeleton, ctx),
        Timeline::Sequence(t) => apply_sequence(t, skeleton, ctx),
        Timeline::Bone(b) => match b {
            BoneTimeline::Rotate(t) => apply_rotate(t, skeleton, ctx),
            BoneTimeline::Translate(t) => apply_translate(t, skeleton, ctx),
            BoneTimeline::TranslateX(t) => apply_translate_x(t, skeleton, ctx),
            BoneTimeline::TranslateY(t) => apply_translate_y(t, skeleton, ctx),
            BoneTimeline::Scale(t) => apply_scale(t, skeleton, ctx),
            BoneTimeline::ScaleX(t) => apply_scale_x(t, skeleton, ctx),
            BoneTimeline::ScaleY(t) => apply_scale_y(t, skeleton, ctx),
            BoneTimeline::Shear(t) => apply_shear(t, skeleton, ctx),
            BoneTimeline::ShearX(t) => apply_shear_x(t, skeleton, ctx),
            BoneTimeline::ShearY(t) => apply_shear_y(t, skeleton, ctx),
            BoneTimeline::Inherit(t) => apply_inherit(t, skeleton, ctx),
        },
        Timeline::SlotColor(t) => apply_slot_color(t, skeleton, ctx),
        Timeline::SlotRgb(t) => apply_slot_rgb(t, skeleton, ctx),
        Timeline::SlotAlpha(t) => apply_slot_alpha(t, skeleton, ctx),
        Timeline::SlotRgba2(t) => apply_slot_rgba2(t, skeleton, ctx),
        Timeline::SlotRgb2(t) => apply_slot_rgb2(t, skeleton, ctx),
        Timeline::IkConstraint(t) => apply_ik_constraint(t, skeleton, ctx),
        Timeline::TransformConstraint(t) => apply_transform_constraint(t, skeleton, ctx),
        Timeline::PathConstraint(p) => match p {
            PathConstraintTimeline::Position(t) => apply_path_position(t, skeleton, ctx),
            PathConstraintTimeline::Spacing(t) => apply_path_spacing(t, skeleton, ctx),
            PathConstraintTimeline::Mix(t) => apply_path_mix(t, skeleton, ctx),
        },
        Timeline::PhysicsConstraint(p) => apply_physics_constraint(p, skeleton, ctx),
        Timeline::PhysicsReset(t) => apply_physics_reset(t, skeleton, ctx),
        Timeline::SliderTime(t) => apply_slider_time(t, skeleton, ctx),
        Timeline::SliderMix(t) => apply_slider_mix(t, skeleton, ctx),
        Timeline::DrawOrder(t) => apply_draw_order(t, skeleton, ctx),
        Timeline::DrawOrderFolder(t) => apply_draw_order_folder(t, skeleton, ctx),
    }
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

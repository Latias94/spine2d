use std::sync::Arc;

use crate::{
    AlphaFrame, AlphaTimeline, Animation, AttachmentData, AttachmentFrame, AttachmentTimeline,
    BoneTimeline, ColorFrame, ColorTimeline, Curve, DeformFrame, DeformTimeline,
    DrawOrderFolderFrame, DrawOrderFolderTimeline, DrawOrderFrame, DrawOrderTimeline, Error, Event,
    EventData, EventTimeline, IkConstraintTimeline, IkFrame, InheritFrame, InheritTimeline,
    MeshVertices, PathConstraintData, PathConstraintMixTimeline, PathConstraintPositionTimeline,
    PathConstraintSpacingTimeline, PathConstraintTimeline, PathMixFrame,
    PhysicsConstraintFloatTimeline, PhysicsConstraintResetTimeline, PhysicsConstraintTimeline,
    PositionMode, Rgb2Frame, Rgb2Timeline, RgbFrame, RgbTimeline, Rgba2Frame, Rgba2Timeline,
    RotateTimeline, ScaleTimeline, ScaleXTimeline, ScaleYTimeline, SequenceFrame, SequenceMode,
    SequenceTimeline, ShearTimeline, ShearXTimeline, ShearYTimeline, SkeletonDataId,
    SkinConstraintEntry, SkinConstraintKind, SkinData, SliderConstraintTimeline, SpacingMode,
    Timeline, TransformConstraintTimeline, TransformFrame, TranslateTimeline, TranslateXTimeline,
    TranslateYTimeline, deform_property_id, sequence_property_id,
};

use super::reader::{BinaryInput, rgba8888_to_color};
use super::skeleton::decode_inherit;

const SLOT_ATTACHMENT: u8 = 0;
const SLOT_RGBA: u8 = 1;
const SLOT_RGB: u8 = 2;
const SLOT_RGBA2: u8 = 3;
const SLOT_RGB2: u8 = 4;
const SLOT_ALPHA: u8 = 5;

const BONE_ROTATE: u8 = 0;
const BONE_TRANSLATE: u8 = 1;
const BONE_TRANSLATEX: u8 = 2;
const BONE_TRANSLATEY: u8 = 3;
const BONE_SCALE: u8 = 4;
const BONE_SCALEX: u8 = 5;
const BONE_SCALEY: u8 = 6;
const BONE_SHEAR: u8 = 7;
const BONE_SHEARX: u8 = 8;
const BONE_SHEARY: u8 = 9;
const BONE_INHERIT: u8 = 10;

const PATH_POSITION: u8 = 0;
const PATH_SPACING: u8 = 1;
const PATH_MIX: u8 = 2;

const PHYSICS_INERTIA: u8 = 0;
const PHYSICS_STRENGTH: u8 = 1;
const PHYSICS_DAMPING: u8 = 2;
const PHYSICS_MASS: u8 = 4;
const PHYSICS_WIND: u8 = 5;
const PHYSICS_GRAVITY: u8 = 6;
const PHYSICS_MIX: u8 = 7;
const PHYSICS_RESET: u8 = 8;

const SLIDER_TIME: u8 = 0;
const SLIDER_MIX: u8 = 1;

const ATTACHMENT_DEFORM: u8 = 0;
const ATTACHMENT_SEQUENCE: u8 = 1;

fn check_timeline_budget(
    input: &BinaryInput<'_>,
    timelines: &[Timeline],
    anim_name: &str,
) -> Result<(), Error> {
    input.budget.check_count(
        "max_timelines_per_animation",
        timelines.len() + 1,
        input.budget.limits().max_timelines_per_animation,
        &format!("binary animation '{anim_name}'"),
    )
}

fn check_frame_budget<T>(
    input: &mut BinaryInput<'_>,
    count: usize,
    context: &str,
) -> Result<(), Error> {
    input.budget.check_count(
        "max_frames_per_timeline",
        count,
        input.budget.limits().max_frames_per_timeline,
        context,
    )?;
    input.budget.charge_elements::<T>(count, context)
}

fn resolve_typed_constraint(
    unified: &[SkinConstraintEntry],
    raw_idx: usize,
    expected: SkinConstraintKind,
    context: &str,
) -> Result<usize, Error> {
    let entry = unified.get(raw_idx).ok_or_else(|| Error::BinaryParse {
        message: format!(
            "{context}: constraint index {raw_idx} out of bounds (constraints: {})",
            unified.len()
        ),
    })?;
    if entry.kind != expected {
        return Err(Error::BinaryParse {
            message: format!(
                "{context}: constraint index {raw_idx} has kind {:?}, expected {expected:?}",
                entry.kind
            ),
        });
    }
    Ok(entry.index)
}

fn decode_sequence_mode(raw: i32, context: &str) -> Result<SequenceMode, Error> {
    match raw {
        0 => Ok(SequenceMode::Hold),
        1 => Ok(SequenceMode::Once),
        2 => Ok(SequenceMode::Loop),
        3 => Ok(SequenceMode::PingPong),
        4 => Ok(SequenceMode::OnceReverse),
        5 => Ok(SequenceMode::LoopReverse),
        6 => Ok(SequenceMode::PingPongReverse),
        other => Err(Error::BinaryParse {
            message: format!("{context}: invalid sequence mode {other}"),
        }),
    }
}

fn read_draw_order(
    input: &mut BinaryInput<'_>,
    slot_count: usize,
    context: &str,
) -> Result<Option<Vec<usize>>, Error> {
    let change_count = input.read_count(2, context)?;
    if change_count == 0 {
        return Ok(None);
    }
    if change_count > slot_count {
        return Err(Error::BinaryParse {
            message: format!(
                "{context}: drawOrder changeCount {change_count} exceeds slotCount {slot_count}"
            ),
        });
    }
    input.budget.charge_elements::<usize>(slot_count, context)?;

    let mut draw_order: Vec<Option<usize>> = vec![None; slot_count];
    let mut unchanged: Vec<usize> = Vec::with_capacity(slot_count - change_count);
    let mut original_index = 0usize;

    for _ in 0..change_count {
        let slot_index = input.read_index(slot_count, context)?;
        if slot_index < original_index {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: drawOrder slot index {slot_index} < cursor {original_index}"
                ),
            });
        }
        while original_index != slot_index {
            unchanged.push(original_index);
            original_index += 1;
        }
        // Matches SkeletonBinary.cpp:1461: offset is encoded with `readInt(true)` reinterpreted as signed.
        let offset = input.read_varint_i32_signed_offset(context)? as isize;
        let target = (original_index as isize)
            .checked_add(offset)
            .ok_or_else(|| Error::BinaryParse {
                message: format!("{context}: drawOrder target overflow"),
            })?;
        if target < 0 || (target as usize) >= slot_count {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: drawOrder target {target} out of bounds (slots: {slot_count})"
                ),
            });
        }
        let target = target as usize;
        if draw_order[target].is_some() {
            return Err(Error::BinaryParse {
                message: format!("{context}: duplicate drawOrder destination {target}"),
            });
        }
        draw_order[target] = Some(original_index);
        original_index += 1;
    }

    while original_index < slot_count {
        unchanged.push(original_index);
        original_index += 1;
    }

    let mut out = vec![0usize; slot_count];
    let mut unchanged_iter = unchanged.into_iter().rev();
    for i in (0..slot_count).rev() {
        out[i] = match draw_order[i] {
            Some(idx) => idx,
            None => unchanged_iter.next().ok_or_else(|| Error::BinaryParse {
                message: format!("{context}: drawOrder unchanged slot underflow"),
            })?,
        };
    }

    Ok(Some(out))
}

#[expect(
    clippy::too_many_arguments,
    reason = "reads a complete Spine 4.3 binary animation directly into unified Vec<Timeline>"
)]
pub(crate) fn read_animation(
    input: &mut BinaryInput<'_>,
    name: String,
    data_id: SkeletonDataId,
    strings: &[Arc<str>],
    bone_count: usize,
    slot_count: usize,
    skins: &[SkinData],
    unified_constraints: &[SkinConstraintEntry],
    path_constraints: &[PathConstraintData],
    events: &[Arc<EventData>],
    nonessential: bool,
    scale: f32,
) -> Result<Arc<Animation>, Error> {
    let anim_ctx = format!("binary animation '{name}'");
    let _timeline_hint = input.read_count(0, &anim_ctx)?;
    let mut timelines: Vec<Timeline> = Vec::new();
    let mut duration: f32 = 0.0;

    // 1. Slot timelines.
    let slot_group_count = input.read_count(2, &anim_ctx)?;
    for _ in 0..slot_group_count {
        let slot_index = input.read_index(slot_count, &anim_ctx)?;
        let tl_count = input.read_count(2, &anim_ctx)?;
        for _ in 0..tl_count {
            let tl_type = input.read_u8(&anim_ctx)?;
            let frame_count = input.read_count(4, &anim_ctx)?;
            check_timeline_budget(input, &timelines, &name)?;
            match tl_type {
                SLOT_ATTACHMENT => {
                    check_frame_budget::<AttachmentFrame>(input, frame_count, &anim_ctx)?;
                    let mut frames = Vec::with_capacity(frame_count);
                    for _ in 0..frame_count {
                        let time = input.read_f32_be(&anim_ctx)?;
                        let att_name = input.read_string_ref_arc(strings, &anim_ctx)?;
                        frames.push(AttachmentFrame {
                            time,
                            name: att_name,
                        });
                    }
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::SlotAttachment(AttachmentTimeline {
                        slot_index,
                        frames,
                    }));
                }
                SLOT_RGBA => {
                    let _bezier_count = input.read_count(0, &anim_ctx)?;
                    check_frame_budget::<ColorFrame>(input, frame_count, &anim_ctx)?;
                    let mut frames = Vec::with_capacity(frame_count);
                    if frame_count > 0 {
                        let mut time = input.read_f32_be(&anim_ctx)?;
                        let mut color = rgba8888_to_color(input.read_u32_be(&anim_ctx)?);
                        for frame in 0..frame_count {
                            if frame + 1 == frame_count {
                                frames.push(ColorFrame {
                                    time,
                                    color,
                                    curve: [Curve::Linear; 4],
                                });
                                break;
                            }
                            let time2 = input.read_f32_be(&anim_ctx)?;
                            let color2 = rgba8888_to_color(input.read_u32_be(&anim_ctx)?);
                            let curve = input.read_curve_n([1.0; 4], &anim_ctx)?;
                            frames.push(ColorFrame { time, color, curve });
                            time = time2;
                            color = color2;
                        }
                    }
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::SlotColor(ColorTimeline { slot_index, frames }));
                }
                SLOT_RGB => {
                    let _bezier_count = input.read_count(0, &anim_ctx)?;
                    check_frame_budget::<RgbFrame>(input, frame_count, &anim_ctx)?;
                    let mut frames = Vec::with_capacity(frame_count);
                    if frame_count > 0 {
                        let mut time = input.read_f32_be(&anim_ctx)?;
                        let mut color = [
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                        ];
                        for frame in 0..frame_count {
                            if frame + 1 == frame_count {
                                frames.push(RgbFrame {
                                    time,
                                    color,
                                    curve: [Curve::Linear; 3],
                                });
                                break;
                            }
                            let time2 = input.read_f32_be(&anim_ctx)?;
                            let color2 = [
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                            ];
                            let curve = input.read_curve_n([1.0; 3], &anim_ctx)?;
                            frames.push(RgbFrame { time, color, curve });
                            time = time2;
                            color = color2;
                        }
                    }
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::SlotRgb(RgbTimeline { slot_index, frames }));
                }
                SLOT_RGBA2 => {
                    let _bezier_count = input.read_count(0, &anim_ctx)?;
                    check_frame_budget::<Rgba2Frame>(input, frame_count, &anim_ctx)?;
                    let mut frames = Vec::with_capacity(frame_count);
                    if frame_count > 0 {
                        let mut time = input.read_f32_be(&anim_ctx)?;
                        let mut light = rgba8888_to_color(input.read_u32_be(&anim_ctx)?);
                        let mut dark = [
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                        ];
                        for frame in 0..frame_count {
                            if frame + 1 == frame_count {
                                frames.push(Rgba2Frame {
                                    time,
                                    light,
                                    dark,
                                    curve: [Curve::Linear; 7],
                                });
                                break;
                            }
                            let time2 = input.read_f32_be(&anim_ctx)?;
                            let light2 = rgba8888_to_color(input.read_u32_be(&anim_ctx)?);
                            let dark2 = [
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                            ];
                            let curve = input.read_curve_n([1.0; 7], &anim_ctx)?;
                            frames.push(Rgba2Frame {
                                time,
                                light,
                                dark,
                                curve,
                            });
                            time = time2;
                            light = light2;
                            dark = dark2;
                        }
                    }
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::SlotRgba2(Rgba2Timeline { slot_index, frames }));
                }
                SLOT_RGB2 => {
                    let _bezier_count = input.read_count(0, &anim_ctx)?;
                    check_frame_budget::<Rgb2Frame>(input, frame_count, &anim_ctx)?;
                    let mut frames = Vec::with_capacity(frame_count);
                    if frame_count > 0 {
                        let mut time = input.read_f32_be(&anim_ctx)?;
                        let mut light = [
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                        ];
                        let mut dark = [
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                            input.read_u8(&anim_ctx)? as f32 / 255.0,
                        ];
                        for frame in 0..frame_count {
                            if frame + 1 == frame_count {
                                frames.push(Rgb2Frame {
                                    time,
                                    light,
                                    dark,
                                    curve: [Curve::Linear; 6],
                                });
                                break;
                            }
                            let time2 = input.read_f32_be(&anim_ctx)?;
                            let light2 = [
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                            ];
                            let dark2 = [
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                                input.read_u8(&anim_ctx)? as f32 / 255.0,
                            ];
                            let curve = input.read_curve_n([1.0; 6], &anim_ctx)?;
                            frames.push(Rgb2Frame {
                                time,
                                light,
                                dark,
                                curve,
                            });
                            time = time2;
                            light = light2;
                            dark = dark2;
                        }
                    }
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::SlotRgb2(Rgb2Timeline { slot_index, frames }));
                }
                SLOT_ALPHA => {
                    let _bezier_count = input.read_count(0, &anim_ctx)?;
                    check_frame_budget::<AlphaFrame>(input, frame_count, &anim_ctx)?;
                    let mut frames = Vec::with_capacity(frame_count);
                    if frame_count > 0 {
                        let mut time = input.read_f32_be(&anim_ctx)?;
                        let mut alpha = input.read_u8(&anim_ctx)? as f32 / 255.0;
                        for frame in 0..frame_count {
                            if frame + 1 == frame_count {
                                frames.push(AlphaFrame {
                                    time,
                                    alpha,
                                    curve: Curve::Linear,
                                });
                                break;
                            }
                            let time2 = input.read_f32_be(&anim_ctx)?;
                            let alpha2 = input.read_u8(&anim_ctx)? as f32 / 255.0;
                            let curve = input.read_curve_1(1.0, &anim_ctx)?;
                            frames.push(AlphaFrame { time, alpha, curve });
                            time = time2;
                            alpha = alpha2;
                        }
                    }
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::SlotAlpha(AlphaTimeline { slot_index, frames }));
                }
                other => {
                    return Err(Error::BinaryParse {
                        message: format!("{anim_ctx}: invalid slot timeline type {other}"),
                    });
                }
            }
        }
    }

    // 2. Bone timelines (records every bone group in `affected_bones`).
    let bone_group_count = input.read_count(2, &anim_ctx)?;
    let mut affected_bones: Vec<usize> = Vec::with_capacity(bone_group_count);
    for _ in 0..bone_group_count {
        let bone_index = input.read_index(bone_count, &anim_ctx)?;
        affected_bones.push(bone_index);
        let tl_count = input.read_count(2, &anim_ctx)?;
        for _ in 0..tl_count {
            let tl_type = input.read_u8(&anim_ctx)?;
            let frame_count = input.read_count(4, &anim_ctx)?;
            check_timeline_budget(input, &timelines, &name)?;
            if tl_type == BONE_INHERIT {
                check_frame_budget::<InheritFrame>(input, frame_count, &anim_ctx)?;
                let mut frames = Vec::with_capacity(frame_count);
                for _ in 0..frame_count {
                    let time = input.read_f32_be(&anim_ctx)?;
                    let inherit = decode_inherit(input.read_u8(&anim_ctx)?, &anim_ctx)?;
                    frames.push(InheritFrame { time, inherit });
                }
                if let Some(last) = frames.last() {
                    duration = duration.max(last.time);
                }
                timelines.push(Timeline::Bone(BoneTimeline::Inherit(InheritTimeline {
                    bone_index,
                    frames,
                })));
                continue;
            }
            let _bezier_count = input.read_count(0, &anim_ctx)?;
            let bone_tl = match tl_type {
                BONE_ROTATE => {
                    let frames = input.read_rotate_timeline(frame_count, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::Rotate(RotateTimeline { bone_index, frames })
                }
                BONE_TRANSLATE => {
                    let frames = input.read_curve_timeline2(frame_count, scale, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::Translate(TranslateTimeline { bone_index, frames })
                }
                BONE_TRANSLATEX => {
                    let frames = input.read_curve_timeline1(frame_count, scale, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::TranslateX(TranslateXTimeline { bone_index, frames })
                }
                BONE_TRANSLATEY => {
                    let frames = input.read_curve_timeline1(frame_count, scale, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::TranslateY(TranslateYTimeline { bone_index, frames })
                }
                BONE_SCALE => {
                    let frames = input.read_curve_timeline2(frame_count, 1.0, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::Scale(ScaleTimeline { bone_index, frames })
                }
                BONE_SCALEX => {
                    let frames = input.read_curve_timeline1(frame_count, 1.0, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ScaleX(ScaleXTimeline { bone_index, frames })
                }
                BONE_SCALEY => {
                    let frames = input.read_curve_timeline1(frame_count, 1.0, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ScaleY(ScaleYTimeline { bone_index, frames })
                }
                BONE_SHEAR => {
                    let frames = input.read_curve_timeline2(frame_count, 1.0, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::Shear(ShearTimeline { bone_index, frames })
                }
                BONE_SHEARX => {
                    let frames = input.read_curve_timeline1(frame_count, 1.0, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ShearX(ShearXTimeline { bone_index, frames })
                }
                BONE_SHEARY => {
                    let frames = input.read_curve_timeline1(frame_count, 1.0, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ShearY(ShearYTimeline { bone_index, frames })
                }
                other => {
                    return Err(Error::BinaryParse {
                        message: format!("{anim_ctx}: invalid bone timeline type {other}"),
                    });
                }
            };
            timelines.push(Timeline::Bone(bone_tl));
        }
    }

    // 3. IK constraint timelines.
    let ik_count = input.read_count(3, &anim_ctx)?;
    for _ in 0..ik_count {
        let raw_idx = input.read_index(unified_constraints.len(), &anim_ctx)?;
        let constraint_index = resolve_typed_constraint(
            unified_constraints,
            raw_idx,
            SkinConstraintKind::Ik,
            &anim_ctx,
        )?;
        let frame_count = input.read_count(4, &anim_ctx)?;
        let _bezier_count = input.read_count(0, &anim_ctx)?;
        check_timeline_budget(input, &timelines, &name)?;
        check_frame_budget::<IkFrame>(input, frame_count, &anim_ctx)?;
        let mut frames = Vec::with_capacity(frame_count);
        if frame_count > 0 {
            let mut flags = input.read_u8(&anim_ctx)?;
            let mut time = input.read_f32_be(&anim_ctx)?;
            let mut mix = if (flags & 1) != 0 {
                if (flags & 2) != 0 {
                    input.read_f32_be(&anim_ctx)?
                } else {
                    1.0
                }
            } else {
                0.0
            };
            let mut softness = if (flags & 4) != 0 {
                input.read_f32_be(&anim_ctx)? * scale
            } else {
                0.0
            };
            for frame in 0..frame_count {
                let bend_direction = if (flags & 8) != 0 { 1 } else { -1 };
                let compress = (flags & 16) != 0;
                let stretch = (flags & 32) != 0;
                if frame + 1 == frame_count {
                    frames.push(IkFrame {
                        time,
                        mix,
                        softness,
                        bend_direction,
                        compress,
                        stretch,
                        curve: [Curve::Linear; 2],
                    });
                    break;
                }
                flags = input.read_u8(&anim_ctx)?;
                let time2 = input.read_f32_be(&anim_ctx)?;
                let mix2 = if (flags & 1) != 0 {
                    if (flags & 2) != 0 {
                        input.read_f32_be(&anim_ctx)?
                    } else {
                        1.0
                    }
                } else {
                    0.0
                };
                let softness2 = if (flags & 4) != 0 {
                    input.read_f32_be(&anim_ctx)? * scale
                } else {
                    0.0
                };
                let curve = if (flags & 64) != 0 {
                    [Curve::Stepped; 2]
                } else if (flags & 128) != 0 {
                    [
                        input.read_bezier(1.0, &anim_ctx)?,
                        input.read_bezier(scale, &anim_ctx)?,
                    ]
                } else {
                    [Curve::Linear; 2]
                };
                frames.push(IkFrame {
                    time,
                    mix,
                    softness,
                    bend_direction,
                    compress,
                    stretch,
                    curve,
                });
                time = time2;
                mix = mix2;
                softness = softness2;
            }
        }
        if let Some(last) = frames.last() {
            duration = duration.max(last.time);
        }
        timelines.push(Timeline::IkConstraint(IkConstraintTimeline {
            constraint_index,
            frames,
        }));
    }

    // 4. Transform constraint timelines.
    let tf_count = input.read_count(3, &anim_ctx)?;
    for _ in 0..tf_count {
        let raw_idx = input.read_index(unified_constraints.len(), &anim_ctx)?;
        let constraint_index = resolve_typed_constraint(
            unified_constraints,
            raw_idx,
            SkinConstraintKind::Transform,
            &anim_ctx,
        )?;
        let frame_count = input.read_count(4, &anim_ctx)?;
        let _bezier_count = input.read_count(0, &anim_ctx)?;
        check_timeline_budget(input, &timelines, &name)?;
        check_frame_budget::<TransformFrame>(input, frame_count, &anim_ctx)?;
        let mut frames = Vec::with_capacity(frame_count);
        if frame_count > 0 {
            let mut time = input.read_f32_be(&anim_ctx)?;
            let mut mix_rotate = input.read_f32_be(&anim_ctx)?;
            let mut mix_x = input.read_f32_be(&anim_ctx)?;
            let mut mix_y = input.read_f32_be(&anim_ctx)?;
            let mut mix_scale_x = input.read_f32_be(&anim_ctx)?;
            let mut mix_scale_y = input.read_f32_be(&anim_ctx)?;
            let mut mix_shear_y = input.read_f32_be(&anim_ctx)?;
            for frame in 0..frame_count {
                if frame + 1 == frame_count {
                    frames.push(TransformFrame {
                        time,
                        mix_rotate,
                        mix_x,
                        mix_y,
                        mix_scale_x,
                        mix_scale_y,
                        mix_shear_y,
                        curve: [Curve::Linear; 6],
                    });
                    break;
                }
                let time2 = input.read_f32_be(&anim_ctx)?;
                let mix_rotate2 = input.read_f32_be(&anim_ctx)?;
                let mix_x2 = input.read_f32_be(&anim_ctx)?;
                let mix_y2 = input.read_f32_be(&anim_ctx)?;
                let mix_scale_x2 = input.read_f32_be(&anim_ctx)?;
                let mix_scale_y2 = input.read_f32_be(&anim_ctx)?;
                let mix_shear_y2 = input.read_f32_be(&anim_ctx)?;
                let curve = input.read_curve_n([1.0; 6], &anim_ctx)?;
                frames.push(TransformFrame {
                    time,
                    mix_rotate,
                    mix_x,
                    mix_y,
                    mix_scale_x,
                    mix_scale_y,
                    mix_shear_y,
                    curve,
                });
                time = time2;
                mix_rotate = mix_rotate2;
                mix_x = mix_x2;
                mix_y = mix_y2;
                mix_scale_x = mix_scale_x2;
                mix_scale_y = mix_scale_y2;
                mix_shear_y = mix_shear_y2;
            }
        }
        if let Some(last) = frames.last() {
            duration = duration.max(last.time);
        }
        timelines.push(Timeline::TransformConstraint(TransformConstraintTimeline {
            constraint_index,
            frames,
        }));
    }

    // 5. Path constraint timelines.
    let path_count = input.read_count(2, &anim_ctx)?;
    for _ in 0..path_count {
        let raw_idx = input.read_index(unified_constraints.len(), &anim_ctx)?;
        let constraint_index = resolve_typed_constraint(
            unified_constraints,
            raw_idx,
            SkinConstraintKind::Path,
            &anim_ctx,
        )?;
        let path_data = &path_constraints[constraint_index];
        let tl_count = input.read_count(3, &anim_ctx)?;
        for _ in 0..tl_count {
            let tl_type = input.read_u8(&anim_ctx)?;
            let frame_count = input.read_count(4, &anim_ctx)?;
            let _bezier_count = input.read_count(0, &anim_ctx)?;
            check_timeline_budget(input, &timelines, &name)?;
            match tl_type {
                PATH_POSITION => {
                    let s = if path_data.position_mode == PositionMode::Fixed {
                        scale
                    } else {
                        1.0
                    };
                    let frames = input.read_curve_timeline1(frame_count, s, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PathConstraint(PathConstraintTimeline::Position(
                        PathConstraintPositionTimeline {
                            constraint_index,
                            frames,
                        },
                    )));
                }
                PATH_SPACING => {
                    let s = if matches!(
                        path_data.spacing_mode,
                        SpacingMode::Length | SpacingMode::Fixed
                    ) {
                        scale
                    } else {
                        1.0
                    };
                    let frames = input.read_curve_timeline1(frame_count, s, &anim_ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PathConstraint(PathConstraintTimeline::Spacing(
                        PathConstraintSpacingTimeline {
                            constraint_index,
                            frames,
                        },
                    )));
                }
                PATH_MIX => {
                    check_frame_budget::<PathMixFrame>(input, frame_count, &anim_ctx)?;
                    let mut frames = Vec::with_capacity(frame_count);
                    if frame_count > 0 {
                        let mut time = input.read_f32_be(&anim_ctx)?;
                        let mut mix_rotate = input.read_f32_be(&anim_ctx)?;
                        let mut mix_x = input.read_f32_be(&anim_ctx)?;
                        let mut mix_y = input.read_f32_be(&anim_ctx)?;
                        for frame in 0..frame_count {
                            if frame + 1 == frame_count {
                                frames.push(PathMixFrame {
                                    time,
                                    mix_rotate,
                                    mix_x,
                                    mix_y,
                                    curve: [Curve::Linear; 3],
                                });
                                break;
                            }
                            let time2 = input.read_f32_be(&anim_ctx)?;
                            let mix_rotate2 = input.read_f32_be(&anim_ctx)?;
                            let mix_x2 = input.read_f32_be(&anim_ctx)?;
                            let mix_y2 = input.read_f32_be(&anim_ctx)?;
                            let curve = input.read_curve_n([1.0; 3], &anim_ctx)?;
                            frames.push(PathMixFrame {
                                time,
                                mix_rotate,
                                mix_x,
                                mix_y,
                                curve,
                            });
                            time = time2;
                            mix_rotate = mix_rotate2;
                            mix_x = mix_x2;
                            mix_y = mix_y2;
                        }
                    }
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PathConstraint(PathConstraintTimeline::Mix(
                        PathConstraintMixTimeline {
                            constraint_index,
                            frames,
                        },
                    )));
                }
                other => {
                    return Err(Error::BinaryParse {
                        message: format!("{anim_ctx}: invalid path timeline type {other}"),
                    });
                }
            }
        }
    }

    // 6. Physics constraint timelines.
    let phys_count = input.read_count(2, &anim_ctx)?;
    for _ in 0..phys_count {
        let raw_plus_one = input.read_count(0, &anim_ctx)?;
        let constraint_index: i32 = if raw_plus_one == 0 {
            -1
        } else {
            resolve_typed_constraint(
                unified_constraints,
                raw_plus_one - 1,
                SkinConstraintKind::Physics,
                &anim_ctx,
            )? as i32
        };
        let tl_count = input.read_count(2, &anim_ctx)?;
        for _ in 0..tl_count {
            let tl_type = input.read_u8(&anim_ctx)?;
            let frame_count = input.read_count(4, &anim_ctx)?;
            check_timeline_budget(input, &timelines, &name)?;
            if tl_type == PHYSICS_RESET {
                input.budget.check_count(
                    "max_frames_per_timeline",
                    frame_count,
                    input.budget.limits().max_frames_per_timeline,
                    &anim_ctx,
                )?;
                let frames = input.read_float_array(frame_count, 1.0, &anim_ctx)?;
                if let Some(&last) = frames.last() {
                    duration = duration.max(last);
                }
                timelines.push(Timeline::PhysicsReset(PhysicsConstraintResetTimeline {
                    constraint_index,
                    frames,
                }));
                continue;
            }
            let _bezier_count = input.read_count(0, &anim_ctx)?;
            let ctor: fn(PhysicsConstraintFloatTimeline) -> PhysicsConstraintTimeline =
                match tl_type {
                    PHYSICS_INERTIA => PhysicsConstraintTimeline::Inertia,
                    PHYSICS_STRENGTH => PhysicsConstraintTimeline::Strength,
                    PHYSICS_DAMPING => PhysicsConstraintTimeline::Damping,
                    PHYSICS_MASS => PhysicsConstraintTimeline::Mass,
                    PHYSICS_WIND => PhysicsConstraintTimeline::Wind,
                    PHYSICS_GRAVITY => PhysicsConstraintTimeline::Gravity,
                    PHYSICS_MIX => PhysicsConstraintTimeline::Mix,
                    other => {
                        return Err(Error::BinaryParse {
                            message: format!("{anim_ctx}: invalid physics timeline type {other}"),
                        });
                    }
                };
            let frames = input.read_curve_timeline1(frame_count, 1.0, &anim_ctx)?;
            if let Some(last) = frames.last() {
                duration = duration.max(last.time);
            }
            timelines.push(Timeline::PhysicsConstraint(ctor(
                PhysicsConstraintFloatTimeline {
                    constraint_index,
                    frames,
                },
            )));
        }
    }

    // 7. Slider timelines.
    let slider_count = input.read_count(2, &anim_ctx)?;
    for _ in 0..slider_count {
        let raw_idx = input.read_index(unified_constraints.len(), &anim_ctx)?;
        let constraint_index = resolve_typed_constraint(
            unified_constraints,
            raw_idx,
            SkinConstraintKind::Slider,
            &anim_ctx,
        )?;
        let tl_count = input.read_count(3, &anim_ctx)?;
        for _ in 0..tl_count {
            let tl_type = input.read_u8(&anim_ctx)?;
            let frame_count = input.read_count(4, &anim_ctx)?;
            let _bezier_count = input.read_count(0, &anim_ctx)?;
            check_timeline_budget(input, &timelines, &name)?;
            let frames = input.read_curve_timeline1(frame_count, 1.0, &anim_ctx)?;
            if let Some(last) = frames.last() {
                duration = duration.max(last.time);
            }
            let timeline = SliderConstraintTimeline {
                constraint_index,
                frames,
            };
            match tl_type {
                SLIDER_TIME => timelines.push(Timeline::SliderTime(timeline)),
                SLIDER_MIX => timelines.push(Timeline::SliderMix(timeline)),
                other => {
                    return Err(Error::BinaryParse {
                        message: format!("{anim_ctx}: invalid slider timeline type {other}"),
                    });
                }
            }
        }
    }

    // 8. Attachment timelines (deform & sequence).
    let att_skin_count = input.read_count(2, &anim_ctx)?;
    for _ in 0..att_skin_count {
        let skin_idx = input.read_index(skins.len(), &anim_ctx)?;
        let skin = &skins[skin_idx];
        let skin_arc: Arc<str> = Arc::clone(skin.name_arc());
        let att_slot_count = input.read_count(2, &anim_ctx)?;
        for _ in 0..att_slot_count {
            let slot_index = input.read_index(slot_count, &anim_ctx)?;
            let att_count = input.read_count(3, &anim_ctx)?;
            for _ in 0..att_count {
                let att_name = input.read_string_ref(strings, &anim_ctx)?.ok_or_else(|| {
                    Error::BinaryParse {
                        message: format!("{anim_ctx}: attachment timeline missing attachment name"),
                    }
                })?;
                let attachment = skin.attachment(slot_index, att_name).ok_or_else(|| {
                    Error::BinaryParse {
                        message: format!(
                            "{anim_ctx}: timeline attachment '{att_name}' not found in skin '{}' slot {slot_index}",
                            skin.name()
                        ),
                    }
                })?;
                let att_arc: Arc<str> = Arc::from(att_name);
                let tl_type = input.read_u8(&anim_ctx)?;
                let frame_count = input.read_count(4, &anim_ctx)?;
                check_timeline_budget(input, &timelines, &name)?;
                match tl_type {
                    ATTACHMENT_DEFORM => {
                        let (vertex_id, mesh_verts) = match attachment {
                            AttachmentData::Mesh(m) => (m.vertex_id, m.vertices()),
                            AttachmentData::Path(p) => (p.vertex_id, &p.vertices),
                            AttachmentData::BoundingBox(b) => (b.vertex_id, &b.vertices),
                            AttachmentData::Clipping(c) => (c.vertex_id, &c.vertices),
                            _ => {
                                return Err(Error::BinaryParse {
                                    message: format!(
                                        "{anim_ctx}: deform timeline targets non-vertex attachment '{att_name}'"
                                    ),
                                });
                            }
                        };
                        let deform_len = mesh_verts.deform_len();
                        let setup_vertices: Option<Arc<[f32]>> = match mesh_verts {
                            MeshVertices::Unweighted(pts) => {
                                input.budget.charge_elements::<f32>(deform_len, &anim_ctx)?;
                                let mut flat = Vec::with_capacity(deform_len);
                                for &[x, y] in pts {
                                    flat.push(x);
                                    flat.push(y);
                                }
                                Some(Arc::from(flat))
                            }
                            MeshVertices::Weighted(_) => None,
                        };

                        let _bezier_count = input.read_count(0, &anim_ctx)?;
                        check_frame_budget::<DeformFrame>(input, frame_count, &anim_ctx)?;
                        let mut frames = Vec::with_capacity(frame_count);
                        if frame_count > 0 {
                            let mut time = input.read_f32_be(&anim_ctx)?;
                            for frame in 0..frame_count {
                                input.budget.charge_elements::<f32>(deform_len, &anim_ctx)?;
                                let count = input.read_count(0, &anim_ctx)?;
                                let vertices = if count == 0 {
                                    match &setup_vertices {
                                        Some(setup) => setup.to_vec(),
                                        None => vec![0.0; deform_len],
                                    }
                                } else {
                                    let start = input.read_count(0, &anim_ctx)?;
                                    let end = start.checked_add(count).ok_or_else(|| {
                                        Error::BinaryParse {
                                            message: format!("{anim_ctx}: deform range overflow"),
                                        }
                                    })?;
                                    // Strict bounds check BEFORE reading `count` floats to prevent
                                    // silent stream desynchronization or OOB writes.
                                    if end > deform_len {
                                        return Err(Error::BinaryParse {
                                            message: format!(
                                                "{anim_ctx}: deform slice {start}..{end} exceeds vertex length {deform_len}"
                                            ),
                                        });
                                    }
                                    let mut deform = vec![0.0f32; deform_len];
                                    if scale == 1.0 {
                                        for dst in &mut deform[start..end] {
                                            *dst = input.read_f32_be(&anim_ctx)?;
                                        }
                                    } else {
                                        for dst in &mut deform[start..end] {
                                            *dst = input.read_f32_be(&anim_ctx)? * scale;
                                        }
                                    }
                                    if let Some(setup) = setup_vertices.as_deref() {
                                        for (dst, &s) in deform.iter_mut().zip(setup.iter()) {
                                            *dst += s;
                                        }
                                    }
                                    deform
                                };

                                if frame + 1 == frame_count {
                                    frames.push(DeformFrame {
                                        time,
                                        vertices,
                                        curve: Curve::Linear,
                                    });
                                    break;
                                }
                                let time2 = input.read_f32_be(&anim_ctx)?;
                                let curve = input.read_curve_1(1.0, &anim_ctx)?;
                                frames.push(DeformFrame {
                                    time,
                                    vertices,
                                    curve,
                                });
                                time = time2;
                            }
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::Deform(DeformTimeline {
                            skin: Arc::clone(&skin_arc),
                            slot_index,
                            attachment: att_arc,
                            timeline_attachment_id: attachment.attachment_id(),
                            vertex_count: deform_len,
                            property_id: deform_property_id(slot_index, vertex_id),
                            setup_vertices,
                            frames,
                        }));
                    }
                    ATTACHMENT_SEQUENCE => {
                        let seq_id = attachment.sequence_id().ok_or_else(|| Error::BinaryParse {
                            message: format!(
                                "{anim_ctx}: sequence timeline targets attachment '{att_name}' without sequence"
                            ),
                        })?;
                        check_frame_budget::<SequenceFrame>(input, frame_count, &anim_ctx)?;
                        let mut frames = Vec::with_capacity(frame_count);
                        for _ in 0..frame_count {
                            let time = input.read_f32_be(&anim_ctx)?;
                            let mode_and_index = input.read_i32_be(&anim_ctx)?;
                            let delay = input.read_f32_be(&anim_ctx)?;
                            let mode = decode_sequence_mode(mode_and_index & 0xf, &anim_ctx)?;
                            let index = mode_and_index >> 4;
                            frames.push(SequenceFrame {
                                time,
                                mode,
                                index,
                                delay,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::Sequence(SequenceTimeline {
                            skin: Arc::clone(&skin_arc),
                            slot_index,
                            attachment: att_arc,
                            timeline_attachment_id: attachment.attachment_id(),
                            property_id: sequence_property_id(slot_index, seq_id),
                            frames,
                        }));
                    }
                    other => {
                        return Err(Error::BinaryParse {
                            message: format!(
                                "{anim_ctx}: invalid attachment timeline type {other}"
                            ),
                        });
                    }
                }
            }
        }
    }

    // 9. Draw order timeline.
    let draw_order_count = input.read_count(5, &anim_ctx)?;
    if draw_order_count > 0 {
        check_timeline_budget(input, &timelines, &name)?;
        check_frame_budget::<DrawOrderFrame>(input, draw_order_count, &anim_ctx)?;
        let mut frames = Vec::with_capacity(draw_order_count);
        for _ in 0..draw_order_count {
            let time = input.read_f32_be(&anim_ctx)?;
            let draw_order_to_setup_index = read_draw_order(input, slot_count, &anim_ctx)?;
            frames.push(DrawOrderFrame {
                time,
                draw_order_to_setup_index,
            });
        }
        if let Some(last) = frames.last() {
            duration = duration.max(last.time);
        }
        timelines.push(Timeline::DrawOrder(DrawOrderTimeline { frames }));
    }

    // 10. Draw order folder timelines.
    let folder_count = input.read_count(2, &anim_ctx)?;
    for _ in 0..folder_count {
        let folder_slot_count = input.read_count(1, &anim_ctx)?;
        input
            .budget
            .charge_elements::<usize>(folder_slot_count, &anim_ctx)?;
        let mut folder_slots = Vec::with_capacity(folder_slot_count);
        for _ in 0..folder_slot_count {
            folder_slots.push(input.read_index(slot_count, &anim_ctx)?);
        }
        let key_count = input.read_count(5, &anim_ctx)?;
        check_timeline_budget(input, &timelines, &name)?;
        check_frame_budget::<DrawOrderFolderFrame>(input, key_count, &anim_ctx)?;
        let mut frames = Vec::with_capacity(key_count);
        for _ in 0..key_count {
            let time = input.read_f32_be(&anim_ctx)?;
            let folder_draw_order = read_draw_order(input, folder_slot_count, &anim_ctx)?;
            frames.push(DrawOrderFolderFrame {
                time,
                folder_draw_order,
            });
        }
        if let Some(last) = frames.last() {
            duration = duration.max(last.time);
        }
        timelines.push(Timeline::DrawOrderFolder(DrawOrderFolderTimeline::new(
            folder_slots,
            frames,
        )));
    }

    // 11. Event timeline.
    let event_count = input.read_count(10, &anim_ctx)?;
    if event_count > 0 {
        check_timeline_budget(input, &timelines, &name)?;
        check_frame_budget::<Event>(input, event_count, &anim_ctx)?;
        let mut event_list = Vec::with_capacity(event_count);
        for _ in 0..event_count {
            let time = input.read_f32_be(&anim_ctx)?;
            let ev_idx = input.read_index(events.len(), &anim_ctx)?;
            let data = Arc::clone(&events[ev_idx]);
            let mut ev = Event::new(time, Arc::clone(&data));
            ev.set_int(input.read_varint_i32_zigzag(&anim_ctx)?);
            ev.set_float(input.read_f32_be(&anim_ctx)?);
            match input.read_string(&anim_ctx)? {
                None => ev.set_string(Arc::clone(data.setup_pose().string_arc())),
                Some(v) => ev.set_string(v),
            }
            if !data.audio_path().is_empty() {
                ev.set_volume(input.read_f32_be(&anim_ctx)?);
                ev.set_balance(input.read_f32_be(&anim_ctx)?);
            }
            event_list.push(ev);
        }
        if let Some(last) = event_list.last() {
            duration = duration.max(last.time());
        }
        timelines.push(Timeline::Event(EventTimeline::from_events(event_list)));
    }

    let color = if nonessential {
        rgba8888_to_color(input.read_u32_be(&anim_ctx)?)
    } else {
        Animation::DEFAULT_COLOR
    };

    Ok(Arc::new(Animation::from_timelines(
        name,
        duration,
        color,
        timelines,
        affected_bones,
        Some(data_id),
    )))
}

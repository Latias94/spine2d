use indexmap::IndexMap;

use crate::{
    Animation, AttachmentData, BoneTimeline, Curve, DeformTimeline, DrawOrderFolderTimeline,
    DrawOrderTimeline, Error, EventTimeline, FloatFrame, IkConstraintTimeline,
    PathConstraintTimeline, PhysicsConstraintTimeline, PositionMode, SequenceTimeline,
    SkinConstraintKind, SpacingMode, Timeline, TransformConstraintTimeline,
};

use super::super::writer::{
    BinaryOutput, CurveGroupKind, classify_curve_group, color_to_rgba8888, float_to_u8,
    linear_as_bezier,
};
use super::{EncodeCtx, encode_err, encode_inherit, encode_sequence_mode, scale_f32};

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

const MAX_SEQUENCE_INDEX: i32 = 134_217_727;
const MIN_SEQUENCE_INDEX: i32 = -134_217_728;

fn count_beziers_1(curves: impl Iterator<Item = Curve>) -> usize {
    curves.filter(|c| matches!(c, Curve::Bezier { .. })).count()
}

fn count_beziers_n<const N: usize>(
    curves: impl Iterator<Item = [Curve; N]>,
    context: &str,
) -> Result<usize, Error> {
    let mut total = 0usize;
    for group in curves {
        if classify_curve_group(&group, context)? == CurveGroupKind::Bezier {
            total += N;
        }
    }
    Ok(total)
}

fn write_float_curve_timeline(
    out: &mut BinaryOutput,
    frames: &[FloatFrame],
    inv_scale: f32,
    ctx: &str,
) -> Result<(), Error> {
    out.write_count(frames.len(), ctx)?;
    let bezier_count = count_beziers_1(frames[..frames.len() - 1].iter().map(|f| f.curve));
    out.write_count(bezier_count, ctx)?;
    out.write_f32_be(frames[0].time);
    out.write_f32_be(scale_f32(frames[0].value, inv_scale, ctx)?);
    for pair in frames.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        out.write_f32_be(next.time);
        out.write_f32_be(scale_f32(next.value, inv_scale, ctx)?);
        out.write_curve_1(prev.curve, inv_scale, ctx)?;
    }
    Ok(())
}

fn write_vec2_curve_timeline(
    out: &mut BinaryOutput,
    frames: &[crate::Vec2Frame],
    inv_scale: f32,
    ctx: &str,
) -> Result<(), Error> {
    out.write_count(frames.len(), ctx)?;
    let bezier_count = count_beziers_n(frames[..frames.len() - 1].iter().map(|f| f.curve), ctx)?;
    out.write_count(bezier_count, ctx)?;
    out.write_f32_be(frames[0].time);
    out.write_f32_be(scale_f32(frames[0].x, inv_scale, ctx)?);
    out.write_f32_be(scale_f32(frames[0].y, inv_scale, ctx)?);
    for pair in frames.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        out.write_f32_be(next.time);
        out.write_f32_be(scale_f32(next.x, inv_scale, ctx)?);
        out.write_f32_be(scale_f32(next.y, inv_scale, ctx)?);
        out.write_curve_n(
            prev.curve,
            (prev.time, [prev.x, prev.y]),
            (next.time, [next.x, next.y]),
            [inv_scale, inv_scale],
            ctx,
        )?;
    }
    Ok(())
}

fn write_draw_order_offsets(
    out: &mut BinaryOutput,
    perm: Option<&[usize]>,
    ctx: &str,
) -> Result<(), Error> {
    let Some(perm) = perm else {
        out.write_count(0, ctx)?;
        return Ok(());
    };
    let deltas = crate::codec::encode_draw_order_offsets(perm);
    out.write_count(deltas.len(), ctx)?;
    for (setup_idx, offset) in deltas {
        out.write_count(setup_idx, ctx)?;
        out.write_varint_i32_signed_offset(offset);
    }
    Ok(())
}

enum AttachmentTimelineRef<'a> {
    Deform(&'a DeformTimeline),
    Sequence(&'a SequenceTimeline),
}

pub(super) fn write_animation(
    out: &mut BinaryOutput,
    enc: &EncodeCtx<'_>,
    anim: &Animation,
) -> Result<(), Error> {
    let data = enc.data;
    let strings = enc.strings;
    let unified_map = enc.unified_map;
    let skin_plan = enc.skin_plan;
    let event_index_by_name = enc.event_index_by_name;
    let nonessential = enc.nonessential;
    let inv_scale = enc.inv_scale;
    let anim_ctx = format!("animation '{}'", anim.name());
    out.write_string(Some(anim.name()), &anim_ctx)?;

    // Partition timelines into the 11 wire sections, skipping empty-frame timelines.
    let mut slot_groups: IndexMap<usize, Vec<&Timeline>> = IndexMap::new();
    let mut bone_groups: IndexMap<usize, Vec<&BoneTimeline>> = IndexMap::new();
    for &b in anim.bones() {
        bone_groups.entry(b).or_default();
    }
    let mut ik_timelines: Vec<&IkConstraintTimeline> = Vec::new();
    let mut transform_timelines: Vec<&TransformConstraintTimeline> = Vec::new();
    let mut path_groups: IndexMap<usize, Vec<&PathConstraintTimeline>> = IndexMap::new();
    let mut physics_groups: IndexMap<i32, Vec<&Timeline>> = IndexMap::new();
    let mut slider_groups: IndexMap<usize, Vec<&Timeline>> = IndexMap::new();
    let mut attachment_groups: IndexMap<usize, IndexMap<usize, Vec<AttachmentTimelineRef<'_>>>> =
        IndexMap::new();
    let mut draw_order_tl: Option<&DrawOrderTimeline> = None;
    let mut folder_timelines: Vec<&DrawOrderFolderTimeline> = Vec::new();
    let mut event_tl: Option<&EventTimeline> = None;
    let mut emitted_timelines = 0usize;

    for tl in anim.timelines() {
        match tl {
            Timeline::SlotAttachment(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotColor(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotRgb(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotRgba2(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotRgb2(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotAlpha(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::Bone(bt) => {
                let len = match bt {
                    BoneTimeline::Rotate(t) => t.frames.len(),
                    BoneTimeline::Translate(t) => t.frames.len(),
                    BoneTimeline::TranslateX(t) => t.frames.len(),
                    BoneTimeline::TranslateY(t) => t.frames.len(),
                    BoneTimeline::Scale(t) => t.frames.len(),
                    BoneTimeline::ScaleX(t) => t.frames.len(),
                    BoneTimeline::ScaleY(t) => t.frames.len(),
                    BoneTimeline::Shear(t) => t.frames.len(),
                    BoneTimeline::ShearX(t) => t.frames.len(),
                    BoneTimeline::ShearY(t) => t.frames.len(),
                    BoneTimeline::Inherit(t) => t.frames.len(),
                };
                if len > 0 {
                    bone_groups.entry(bt.bone_index()).or_default().push(bt);
                    emitted_timelines += 1;
                }
            }
            Timeline::IkConstraint(t) if !t.frames.is_empty() => {
                ik_timelines.push(t);
                emitted_timelines += 1;
            }
            Timeline::TransformConstraint(t) if !t.frames.is_empty() => {
                transform_timelines.push(t);
                emitted_timelines += 1;
            }
            Timeline::PathConstraint(pt) => {
                let (ci, len) = match pt {
                    PathConstraintTimeline::Position(t) => (t.constraint_index, t.frames.len()),
                    PathConstraintTimeline::Spacing(t) => (t.constraint_index, t.frames.len()),
                    PathConstraintTimeline::Mix(t) => (t.constraint_index, t.frames.len()),
                };
                if len > 0 {
                    path_groups.entry(ci).or_default().push(pt);
                    emitted_timelines += 1;
                }
            }
            Timeline::PhysicsConstraint(pt) => {
                let (ci, len) = match pt {
                    PhysicsConstraintTimeline::Inertia(t)
                    | PhysicsConstraintTimeline::Strength(t)
                    | PhysicsConstraintTimeline::Damping(t)
                    | PhysicsConstraintTimeline::Mass(t)
                    | PhysicsConstraintTimeline::Wind(t)
                    | PhysicsConstraintTimeline::Gravity(t)
                    | PhysicsConstraintTimeline::Mix(t) => (t.constraint_index, t.frames.len()),
                };
                if len > 0 {
                    physics_groups.entry(ci).or_default().push(tl);
                    emitted_timelines += 1;
                }
            }
            Timeline::PhysicsReset(t) if !t.frames.is_empty() => {
                physics_groups
                    .entry(t.constraint_index)
                    .or_default()
                    .push(tl);
                emitted_timelines += 1;
            }
            Timeline::SliderTime(t) if !t.frames.is_empty() => {
                slider_groups
                    .entry(t.constraint_index)
                    .or_default()
                    .push(tl);
                emitted_timelines += 1;
            }
            Timeline::SliderMix(t) if !t.frames.is_empty() => {
                slider_groups
                    .entry(t.constraint_index)
                    .or_default()
                    .push(tl);
                emitted_timelines += 1;
            }
            Timeline::Deform(t) if !t.frames.is_empty() => {
                let wire_skin = *skin_plan.name_to_wire.get(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: deform timeline references unknown/omitted skin '{}'",
                        t.skin
                    ))
                })?;
                let old_skin_idx = data.find_skin_index(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: deform timeline references unknown skin '{}'",
                        t.skin
                    ))
                })?;
                let target_att = data.skins[old_skin_idx]
                    .attachment(t.slot_index, t.attachment.as_ref())
                    .ok_or_else(|| {
                        encode_err(format!(
                            "{anim_ctx}: deform timeline references missing attachment '{}' in skin '{}' slot {}",
                            t.attachment, t.skin, t.slot_index
                        ))
                    })?;
                if !matches!(
                    target_att,
                    AttachmentData::Mesh(_)
                        | AttachmentData::BoundingBox(_)
                        | AttachmentData::Path(_)
                        | AttachmentData::Clipping(_)
                ) {
                    return Err(encode_err(format!(
                        "{anim_ctx}: deform timeline target '{}' in skin '{}' slot {} is not a vertex attachment",
                        t.attachment, t.skin, t.slot_index
                    )));
                }
                attachment_groups
                    .entry(wire_skin)
                    .or_default()
                    .entry(t.slot_index)
                    .or_default()
                    .push(AttachmentTimelineRef::Deform(t));
                emitted_timelines += 1;
            }
            Timeline::Sequence(t) if !t.frames.is_empty() => {
                let wire_skin = *skin_plan.name_to_wire.get(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: sequence timeline references unknown/omitted skin '{}'",
                        t.skin
                    ))
                })?;
                let old_skin_idx = data.find_skin_index(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: sequence timeline references unknown skin '{}'",
                        t.skin
                    ))
                })?;
                let target_att = data.skins[old_skin_idx]
                    .attachment(t.slot_index, t.attachment.as_ref())
                    .ok_or_else(|| {
                        encode_err(format!(
                            "{anim_ctx}: sequence timeline references missing attachment '{}' in skin '{}' slot {}",
                            t.attachment, t.skin, t.slot_index
                        ))
                    })?;
                if !matches!(
                    target_att,
                    AttachmentData::Region(_) | AttachmentData::Mesh(_)
                ) {
                    return Err(encode_err(format!(
                        "{anim_ctx}: sequence timeline target '{}' in skin '{}' slot {} does not support sequences",
                        t.attachment, t.skin, t.slot_index
                    )));
                }
                attachment_groups
                    .entry(wire_skin)
                    .or_default()
                    .entry(t.slot_index)
                    .or_default()
                    .push(AttachmentTimelineRef::Sequence(t));
                emitted_timelines += 1;
            }
            Timeline::DrawOrder(t) if !t.frames.is_empty() => {
                if draw_order_tl.is_some() {
                    return Err(encode_err(format!(
                        "{anim_ctx}: Spine .skel supports at most one DrawOrder timeline per animation"
                    )));
                }
                draw_order_tl = Some(t);
                emitted_timelines += 1;
            }
            Timeline::DrawOrderFolder(t) if !t.frames.is_empty() => {
                folder_timelines.push(t);
                emitted_timelines += 1;
            }
            Timeline::Event(t) if !t.events().is_empty() => {
                if event_tl.is_some() {
                    return Err(encode_err(format!(
                        "{anim_ctx}: Spine .skel supports at most one Event timeline per animation"
                    )));
                }
                event_tl = Some(t);
                emitted_timelines += 1;
            }
            _ => {}
        }
    }

    out.write_count(emitted_timelines, &anim_ctx)?;

    // 1. Slot timelines.
    out.write_count(slot_groups.len(), &anim_ctx)?;
    for (slot_index, tls) in slot_groups {
        out.write_count(slot_index, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for tl in tls {
            match tl {
                Timeline::SlotAttachment(t) => {
                    out.write_u8(SLOT_ATTACHMENT);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    for f in &t.frames {
                        out.write_f32_be(f.time);
                        out.write_string_ref(f.name.as_deref(), strings, &anim_ctx)?;
                    }
                }
                Timeline::SlotColor(t) => {
                    out.write_u8(SLOT_RGBA);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_u32_be(color_to_rgba8888(t.frames[0].color));
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_u32_be(color_to_rgba8888(next.color));
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, prev.color),
                            (next.time, next.color),
                            [1.0; 4],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotRgb(t) => {
                    out.write_u8(SLOT_RGB);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    for c in t.frames[0].color {
                        out.write_u8(float_to_u8(c));
                    }
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        for c in next.color {
                            out.write_u8(float_to_u8(c));
                        }
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, prev.color),
                            (next.time, next.color),
                            [1.0; 3],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotRgba2(t) => {
                    out.write_u8(SLOT_RGBA2);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_u32_be(color_to_rgba8888(t.frames[0].light));
                    for c in t.frames[0].dark {
                        out.write_u8(float_to_u8(c));
                    }
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_u32_be(color_to_rgba8888(next.light));
                        for c in next.dark {
                            out.write_u8(float_to_u8(c));
                        }
                        let v1 = [
                            prev.light[0],
                            prev.light[1],
                            prev.light[2],
                            prev.light[3],
                            prev.dark[0],
                            prev.dark[1],
                            prev.dark[2],
                        ];
                        let v2 = [
                            next.light[0],
                            next.light[1],
                            next.light[2],
                            next.light[3],
                            next.dark[0],
                            next.dark[1],
                            next.dark[2],
                        ];
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, v1),
                            (next.time, v2),
                            [1.0; 7],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotRgb2(t) => {
                    out.write_u8(SLOT_RGB2);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    for c in t.frames[0].light {
                        out.write_u8(float_to_u8(c));
                    }
                    for c in t.frames[0].dark {
                        out.write_u8(float_to_u8(c));
                    }
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        for c in next.light {
                            out.write_u8(float_to_u8(c));
                        }
                        for c in next.dark {
                            out.write_u8(float_to_u8(c));
                        }
                        let v1 = [
                            prev.light[0],
                            prev.light[1],
                            prev.light[2],
                            prev.dark[0],
                            prev.dark[1],
                            prev.dark[2],
                        ];
                        let v2 = [
                            next.light[0],
                            next.light[1],
                            next.light[2],
                            next.dark[0],
                            next.dark[1],
                            next.dark[2],
                        ];
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, v1),
                            (next.time, v2),
                            [1.0; 6],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotAlpha(t) => {
                    out.write_u8(SLOT_ALPHA);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc =
                        count_beziers_1(t.frames[..t.frames.len() - 1].iter().map(|f| f.curve));
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_u8(float_to_u8(t.frames[0].alpha));
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_u8(float_to_u8(next.alpha));
                        out.write_curve_1(prev.curve, 1.0, &anim_ctx)?;
                    }
                }
                _ => unreachable!("non-slot timeline in slot_groups"),
            }
        }
    }

    // 2. Bone timelines (preserves `affected_bones` order including 0-timeline bone groups).
    out.write_count(bone_groups.len(), &anim_ctx)?;
    for (bone_index, tls) in bone_groups {
        out.write_count(bone_index, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for bt in tls {
            match bt {
                BoneTimeline::Inherit(t) => {
                    out.write_u8(BONE_INHERIT);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    for f in &t.frames {
                        out.write_f32_be(f.time);
                        out.write_u8(encode_inherit(f.inherit));
                    }
                }
                BoneTimeline::Rotate(t) => {
                    out.write_u8(BONE_ROTATE);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc =
                        count_beziers_1(t.frames[..t.frames.len() - 1].iter().map(|f| f.curve));
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_f32_be(t.frames[0].angle);
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_f32_be(next.angle);
                        out.write_curve_1(prev.curve, 1.0, &anim_ctx)?;
                    }
                }
                BoneTimeline::Translate(t) => {
                    out.write_u8(BONE_TRANSLATE);
                    write_vec2_curve_timeline(out, &t.frames, inv_scale, &anim_ctx)?;
                }
                BoneTimeline::TranslateX(t) => {
                    out.write_u8(BONE_TRANSLATEX);
                    write_float_curve_timeline(out, &t.frames, inv_scale, &anim_ctx)?;
                }
                BoneTimeline::TranslateY(t) => {
                    out.write_u8(BONE_TRANSLATEY);
                    write_float_curve_timeline(out, &t.frames, inv_scale, &anim_ctx)?;
                }
                BoneTimeline::Scale(t) => {
                    out.write_u8(BONE_SCALE);
                    write_vec2_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ScaleX(t) => {
                    out.write_u8(BONE_SCALEX);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ScaleY(t) => {
                    out.write_u8(BONE_SCALEY);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::Shear(t) => {
                    out.write_u8(BONE_SHEAR);
                    write_vec2_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ShearX(t) => {
                    out.write_u8(BONE_SHEARX);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ShearY(t) => {
                    out.write_u8(BONE_SHEARY);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
            }
        }
    }

    // 3. IK constraint timelines.
    out.write_count(ik_timelines.len(), &anim_ctx)?;
    for t in ik_timelines {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Ik, t.constraint_index))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing IK unified index")))?;
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(t.frames.len(), &anim_ctx)?;
        let bc = count_beziers_n(
            t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
            &anim_ctx,
        )?;
        out.write_count(bc, &anim_ctx)?;
        for (idx, f) in t.frames.iter().enumerate() {
            let prev_kind = if idx == 0 {
                CurveGroupKind::Linear
            } else {
                classify_curve_group(&t.frames[idx - 1].curve, &anim_ctx)?
            };
            let mut flags = 0u8;
            let write_mix_f32 = if f.mix == 0.0 {
                false
            } else if f.mix == 1.0 {
                flags |= 1;
                false
            } else {
                flags |= 1 | 2;
                true
            };
            if f.softness != 0.0 {
                flags |= 4;
            }
            // Note: IK timeline bit 8 means `bend_direction >= 0` (opposite of setup IK bit 4!).
            if f.bend_direction >= 0 {
                flags |= 8;
            }
            if f.compress {
                flags |= 16;
            }
            if f.stretch {
                flags |= 32;
            }
            match prev_kind {
                CurveGroupKind::Linear => {}
                CurveGroupKind::Stepped => flags |= 64,
                CurveGroupKind::Bezier => flags |= 128,
            }
            out.write_u8(flags);
            out.write_f32_be(f.time);
            if write_mix_f32 {
                out.write_f32_be(f.mix);
            }
            if (flags & 4) != 0 {
                out.write_f32_be(scale_f32(f.softness, inv_scale, &anim_ctx)?);
            }
            if prev_kind == CurveGroupKind::Bezier {
                let prev = &t.frames[idx - 1];
                let (cx1, cy1, cx2, cy2) = match prev.curve[0] {
                    Curve::Bezier { cx1, cy1, cx2, cy2 } => (cx1, cy1, cx2, cy2),
                    Curve::Linear => linear_as_bezier(prev.time, prev.mix, f.time, f.mix),
                    Curve::Stepped => unreachable!(),
                };
                out.write_bezier(cx1, cy1, cx2, cy2, 1.0, &anim_ctx)?;
                let (cx1, cy1, cx2, cy2) = match prev.curve[1] {
                    Curve::Bezier { cx1, cy1, cx2, cy2 } => (cx1, cy1, cx2, cy2),
                    Curve::Linear => linear_as_bezier(prev.time, prev.softness, f.time, f.softness),
                    Curve::Stepped => unreachable!(),
                };
                out.write_bezier(cx1, cy1, cx2, cy2, inv_scale, &anim_ctx)?;
            }
        }
    }

    // 4. Transform constraint timelines.
    out.write_count(transform_timelines.len(), &anim_ctx)?;
    for t in transform_timelines {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Transform, t.constraint_index))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Transform unified index")))?;
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(t.frames.len(), &anim_ctx)?;
        let bc = count_beziers_n(
            t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
            &anim_ctx,
        )?;
        out.write_count(bc, &anim_ctx)?;
        let f0 = &t.frames[0];
        out.write_f32_be(f0.time);
        out.write_f32_be(f0.mix_rotate);
        out.write_f32_be(f0.mix_x);
        out.write_f32_be(f0.mix_y);
        out.write_f32_be(f0.mix_scale_x);
        out.write_f32_be(f0.mix_scale_y);
        out.write_f32_be(f0.mix_shear_y);
        for pair in t.frames.windows(2) {
            let (prev, next) = (&pair[0], &pair[1]);
            out.write_f32_be(next.time);
            out.write_f32_be(next.mix_rotate);
            out.write_f32_be(next.mix_x);
            out.write_f32_be(next.mix_y);
            out.write_f32_be(next.mix_scale_x);
            out.write_f32_be(next.mix_scale_y);
            out.write_f32_be(next.mix_shear_y);
            let v1 = [
                prev.mix_rotate,
                prev.mix_x,
                prev.mix_y,
                prev.mix_scale_x,
                prev.mix_scale_y,
                prev.mix_shear_y,
            ];
            let v2 = [
                next.mix_rotate,
                next.mix_x,
                next.mix_y,
                next.mix_scale_x,
                next.mix_scale_y,
                next.mix_shear_y,
            ];
            out.write_curve_n(
                prev.curve,
                (prev.time, v1),
                (next.time, v2),
                [1.0; 6],
                &anim_ctx,
            )?;
        }
    }

    // 5. Path constraint timelines.
    out.write_count(path_groups.len(), &anim_ctx)?;
    for (ci, tls) in path_groups {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Path, ci))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Path unified index")))?;
        let path_data = &data.path_constraints[ci];
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for pt in tls {
            match pt {
                PathConstraintTimeline::Position(t) => {
                    out.write_u8(PATH_POSITION);
                    let s = if path_data.position_mode == PositionMode::Fixed {
                        inv_scale
                    } else {
                        1.0
                    };
                    write_float_curve_timeline(out, &t.frames, s, &anim_ctx)?;
                }
                PathConstraintTimeline::Spacing(t) => {
                    out.write_u8(PATH_SPACING);
                    let s = if matches!(
                        path_data.spacing_mode,
                        SpacingMode::Length | SpacingMode::Fixed
                    ) {
                        inv_scale
                    } else {
                        1.0
                    };
                    write_float_curve_timeline(out, &t.frames, s, &anim_ctx)?;
                }
                PathConstraintTimeline::Mix(t) => {
                    out.write_u8(PATH_MIX);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    let f0 = &t.frames[0];
                    out.write_f32_be(f0.time);
                    out.write_f32_be(f0.mix_rotate);
                    out.write_f32_be(f0.mix_x);
                    out.write_f32_be(f0.mix_y);
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_f32_be(next.mix_rotate);
                        out.write_f32_be(next.mix_x);
                        out.write_f32_be(next.mix_y);
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, [prev.mix_rotate, prev.mix_x, prev.mix_y]),
                            (next.time, [next.mix_rotate, next.mix_x, next.mix_y]),
                            [1.0; 3],
                            &anim_ctx,
                        )?;
                    }
                }
            }
        }
    }

    // 6. Physics constraint timelines.
    out.write_count(physics_groups.len(), &anim_ctx)?;
    for (ci, tls) in physics_groups {
        let raw_plus_one = if ci < 0 {
            0usize
        } else {
            let wire_idx = *unified_map
                .get(&(SkinConstraintKind::Physics, ci as usize))
                .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Physics unified index")))?;
            wire_idx + 1
        };
        out.write_count(raw_plus_one, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for tl in tls {
            match tl {
                Timeline::PhysicsReset(t) => {
                    out.write_u8(PHYSICS_RESET);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    for &time in &t.frames {
                        out.write_f32_be(time);
                    }
                }
                Timeline::PhysicsConstraint(pt) => {
                    let (tag, frames) = match pt {
                        PhysicsConstraintTimeline::Inertia(t) => (PHYSICS_INERTIA, &t.frames),
                        PhysicsConstraintTimeline::Strength(t) => (PHYSICS_STRENGTH, &t.frames),
                        PhysicsConstraintTimeline::Damping(t) => (PHYSICS_DAMPING, &t.frames),
                        PhysicsConstraintTimeline::Mass(t) => (PHYSICS_MASS, &t.frames),
                        PhysicsConstraintTimeline::Wind(t) => (PHYSICS_WIND, &t.frames),
                        PhysicsConstraintTimeline::Gravity(t) => (PHYSICS_GRAVITY, &t.frames),
                        PhysicsConstraintTimeline::Mix(t) => (PHYSICS_MIX, &t.frames),
                    };
                    out.write_u8(tag);
                    write_float_curve_timeline(out, frames, 1.0, &anim_ctx)?;
                }
                _ => unreachable!("non-physics timeline in physics_groups"),
            }
        }
    }

    // 7. Slider timelines.
    out.write_count(slider_groups.len(), &anim_ctx)?;
    for (ci, tls) in slider_groups {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Slider, ci))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Slider unified index")))?;
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for tl in tls {
            match tl {
                Timeline::SliderTime(t) => {
                    out.write_u8(SLIDER_TIME);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                Timeline::SliderMix(t) => {
                    out.write_u8(SLIDER_MIX);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                _ => unreachable!("non-slider timeline in slider_groups"),
            }
        }
    }

    // 8. Attachment timelines (deform & sequence).
    out.write_count(attachment_groups.len(), &anim_ctx)?;
    for (wire_skin_idx, slots_map) in attachment_groups {
        out.write_count(wire_skin_idx, &anim_ctx)?;
        out.write_count(slots_map.len(), &anim_ctx)?;
        for (slot_index, att_tls) in slots_map {
            out.write_count(slot_index, &anim_ctx)?;
            out.write_count(att_tls.len(), &anim_ctx)?;
            for att_tl in att_tls {
                match att_tl {
                    AttachmentTimelineRef::Deform(t) => {
                        out.write_string_ref(Some(t.attachment.as_ref()), strings, &anim_ctx)?;
                        out.write_u8(ATTACHMENT_DEFORM);
                        out.write_count(t.frames.len(), &anim_ctx)?;
                        let bc =
                            count_beziers_1(t.frames[..t.frames.len() - 1].iter().map(|f| f.curve));
                        out.write_count(bc, &anim_ctx)?;

                        let mut delta_buf = Vec::with_capacity(t.vertex_count);
                        out.write_f32_be(t.frames[0].time);
                        for (idx, f) in t.frames.iter().enumerate() {
                            delta_buf.clear();
                            if let Some(setup) = t.setup_vertices.as_deref() {
                                for (&v, &s) in f.vertices.iter().zip(setup.iter()) {
                                    delta_buf.push(scale_f32(v - s, inv_scale, &anim_ctx)?);
                                }
                            } else {
                                for &v in &f.vertices {
                                    delta_buf.push(scale_f32(v, inv_scale, &anim_ctx)?);
                                }
                            }
                            let mut start = 0usize;
                            let mut end = delta_buf.len();
                            while end > start && delta_buf[end - 1] == 0.0 {
                                end -= 1;
                            }
                            while start < end && delta_buf[start] == 0.0 {
                                start += 1;
                            }
                            if start == end {
                                out.write_count(0, &anim_ctx)?;
                            } else {
                                out.write_count(end - start, &anim_ctx)?;
                                out.write_count(start, &anim_ctx)?;
                                for &v in &delta_buf[start..end] {
                                    out.write_f32_be(v);
                                }
                            }
                            if idx + 1 < t.frames.len() {
                                out.write_f32_be(t.frames[idx + 1].time);
                                out.write_curve_1(f.curve, 1.0, &anim_ctx)?;
                            }
                        }
                    }
                    AttachmentTimelineRef::Sequence(t) => {
                        out.write_string_ref(Some(t.attachment.as_ref()), strings, &anim_ctx)?;
                        out.write_u8(ATTACHMENT_SEQUENCE);
                        out.write_count(t.frames.len(), &anim_ctx)?;
                        for f in &t.frames {
                            if f.index < MIN_SEQUENCE_INDEX || f.index > MAX_SEQUENCE_INDEX {
                                return Err(encode_err(format!(
                                    "{anim_ctx}: sequence frame index {} outside signed 28-bit range",
                                    f.index
                                )));
                            }
                            let mode_bits = encode_sequence_mode(f.mode) & 0xf;
                            let mode_and_index = (f.index << 4) | mode_bits;
                            out.write_f32_be(f.time);
                            out.write_i32_be(mode_and_index);
                            out.write_f32_be(f.delay);
                        }
                    }
                }
            }
        }
    }

    // 9. Draw order timeline.
    if let Some(t) = draw_order_tl {
        out.write_count(t.frames.len(), &anim_ctx)?;
        for f in &t.frames {
            out.write_f32_be(f.time);
            write_draw_order_offsets(out, f.draw_order_to_setup_index.as_deref(), &anim_ctx)?;
        }
    } else {
        out.write_count(0, &anim_ctx)?;
    }

    // 10. Draw order folder timelines.
    out.write_count(folder_timelines.len(), &anim_ctx)?;
    for t in folder_timelines {
        out.write_count(t.slots.len(), &anim_ctx)?;
        for &slot_idx in &t.slots {
            out.write_count(slot_idx, &anim_ctx)?;
        }
        out.write_count(t.frames.len(), &anim_ctx)?;
        for f in &t.frames {
            out.write_f32_be(f.time);
            write_draw_order_offsets(out, f.folder_draw_order.as_deref(), &anim_ctx)?;
        }
    }

    // 11. Event timeline.
    if let Some(t) = event_tl {
        out.write_count(t.events().len(), &anim_ctx)?;
        for ev in t.events() {
            let ev_data = ev.data();
            let ev_idx = *event_index_by_name.get(ev_data.name()).ok_or_else(|| {
                encode_err(format!(
                    "{anim_ctx}: event timeline references unknown event '{}'",
                    ev_data.name()
                ))
            })?;
            let setup_data = &data.events[ev_idx];
            out.write_f32_be(ev.time());
            out.write_count(ev_idx, &anim_ctx)?;
            out.write_varint_i32_zigzag(ev.int_value());
            out.write_f32_be(ev.float_value());
            // Wire decoder inherits `setup_data.string()` on `None` (`0x00`) and overrides on
            // `Some(s)` (including `Some("")` -> `0x01`).
            if ev.string() == setup_data.setup_pose().string() {
                out.write_string(None, &anim_ctx)?;
            } else {
                out.write_string(Some(ev.string()), &anim_ctx)?;
            }
            if !setup_data.audio_path().is_empty() {
                out.write_f32_be(ev.volume());
                out.write_f32_be(ev.balance());
            }
        }
    } else {
        out.write_count(0, &anim_ctx)?;
    }

    if nonessential {
        out.write_u32_be(color_to_rgba8888(anim.color()));
    }

    Ok(())
}

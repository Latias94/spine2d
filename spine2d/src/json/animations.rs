use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{
    AlphaFrame, AlphaTimeline, Animation, AttachmentData, AttachmentFrame, AttachmentTimeline,
    BoneTimeline, ColorFrame, ColorTimeline, DeformFrame, DeformTimeline, DrawOrderFolderFrame,
    DrawOrderFolderTimeline, DrawOrderFrame, DrawOrderTimeline, Error, Event, EventData,
    EventTimeline, FloatFrame, IkConstraintTimeline, IkFrame, InheritFrame, InheritTimeline,
    LoadBudget, MeshVertices, PathConstraintMixTimeline, PathConstraintPositionTimeline,
    PathConstraintSpacingTimeline, PathConstraintTimeline, PathMixFrame,
    PhysicsConstraintFloatTimeline, PhysicsConstraintResetTimeline, PhysicsConstraintTimeline,
    PositionMode, Rgb2Frame, Rgb2Timeline, RgbFrame, RgbTimeline, Rgba2Frame, Rgba2Timeline,
    RotateFrame, RotateTimeline, ScaleTimeline, ScaleXTimeline, ScaleYTimeline, SequenceFrame,
    SequenceMode, SequenceTimeline, ShearTimeline, ShearXTimeline, ShearYTimeline, SkeletonDataId,
    SkinData, SliderConstraintTimeline, SpacingMode, Timeline, TransformConstraintTimeline,
    TransformFrame, TranslateTimeline, TranslateXTimeline, TranslateYTimeline, Vec2Frame,
    deform_property_id, sequence_property_id,
};

use super::constraints::ParsedConstraints;
use super::curves::{parse_curve_1, parse_curve_n, timeline_keys_with_next};
use super::skeleton::parse_inherit;
use super::{from_json_value, parse_hex_color_rgb, parse_hex_color_rgba};

#[derive(Debug, Deserialize)]
struct AttachmentKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ColorKey {
    #[serde(default)]
    time: f32,
    color: String,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct AlphaKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    value: f32,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct TwoColorKey {
    #[serde(default)]
    time: f32,
    light: String,
    dark: String,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct FloatKey {
    #[serde(default)]
    time: Option<f32>,
    #[serde(default)]
    value: Option<f32>,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct Vec2Key {
    #[serde(default)]
    time: Option<f32>,
    #[serde(default)]
    x: Option<f32>,
    #[serde(default)]
    y: Option<f32>,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct InheritKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    inherit: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IkTimelineKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    mix: Option<f32>,
    #[serde(default)]
    softness: Option<f32>,
    #[serde(default, rename = "bendPositive")]
    bend_positive: Option<bool>,
    #[serde(default)]
    compress: bool,
    #[serde(default)]
    stretch: bool,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct TransformTimelineKey {
    #[serde(default)]
    time: f32,
    #[serde(default, rename = "mixRotate")]
    mix_rotate: Option<f32>,
    #[serde(default, rename = "mixX")]
    mix_x: Option<f32>,
    #[serde(default, rename = "mixY")]
    mix_y: Option<f32>,
    #[serde(default, rename = "mixScaleX")]
    mix_scale_x: Option<f32>,
    #[serde(default, rename = "mixScaleY")]
    mix_scale_y: Option<f32>,
    #[serde(default, rename = "mixShearY")]
    mix_shear_y: Option<f32>,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct PathMixKey {
    #[serde(default)]
    time: f32,
    #[serde(default, rename = "mixRotate")]
    mix_rotate: Option<f32>,
    #[serde(default, rename = "mixX")]
    mix_x: Option<f32>,
    #[serde(default, rename = "mixY")]
    mix_y: Option<f32>,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct PhysicsResetKey {
    #[serde(default)]
    time: f32,
}

#[derive(Debug, Deserialize)]
struct DeformKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    vertices: Option<Vec<f32>>,
    #[serde(default)]
    curve: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct SequenceKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    index: i32,
    #[serde(default)]
    delay: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct DrawOrderOffset {
    slot: String,
    #[serde(default)]
    offset: isize,
}

#[derive(Debug, Deserialize)]
struct DrawOrderKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    offsets: Option<Vec<DrawOrderOffset>>,
}

#[derive(Debug, Deserialize)]
struct DrawOrderFolderDef {
    #[serde(default)]
    slots: Vec<String>,
    #[serde(default)]
    keys: Option<Vec<DrawOrderKey>>,
}

#[derive(Debug, Deserialize)]
struct EventKey {
    #[serde(default)]
    time: f32,
    name: String,
    #[serde(default, rename = "int")]
    int_value: Option<i32>,
    #[serde(default, rename = "float")]
    float_value: Option<f32>,
    #[serde(default)]
    string: Option<String>,
    #[serde(default)]
    volume: Option<f32>,
    #[serde(default)]
    balance: Option<f32>,
}

fn check_timeline_budget(
    timelines: &[Timeline],
    budget: &LoadBudget,
    anim_name: &str,
) -> Result<(), Error> {
    budget.check_count(
        "max_timelines_per_animation",
        timelines.len() + 1,
        budget.limits().max_timelines_per_animation,
        &format!("animation '{anim_name}'"),
    )
}

fn check_frame_budget<T>(
    count: usize,
    budget: &mut LoadBudget,
    context: &str,
) -> Result<(), Error> {
    budget.check_count(
        "max_frames_per_timeline",
        count,
        budget.limits().max_frames_per_timeline,
        context,
    )?;
    budget.charge_elements::<T>(count, context)
}

fn parse_float_frames(
    keys_value: Value,
    default_value: f32,
    scale: f32,
    budget: &mut LoadBudget,
    context: &str,
) -> Result<Vec<FloatFrame>, Error> {
    let keys: Vec<FloatKey> = from_json_value(keys_value, context)?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    check_frame_budget::<FloatFrame>(keys.len(), budget, context)?;
    let mut frames = Vec::with_capacity(keys.len());
    for (k, has_next) in timeline_keys_with_next(keys) {
        let curve = parse_curve_1(k.curve.as_ref(), has_next, scale, context)?;
        frames.push(FloatFrame {
            time: k.time.unwrap_or(0.0),
            value: k.value.unwrap_or(default_value) * scale,
            curve,
        });
    }
    Ok(frames)
}

fn parse_vec2_frames(
    keys_value: Value,
    default_value: f32,
    scale: f32,
    budget: &mut LoadBudget,
    context: &str,
) -> Result<Vec<Vec2Frame>, Error> {
    let keys: Vec<Vec2Key> = from_json_value(keys_value, context)?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    check_frame_budget::<Vec2Frame>(keys.len(), budget, context)?;
    let mut frames = Vec::with_capacity(keys.len());
    for (k, has_next) in timeline_keys_with_next(keys) {
        let curve = parse_curve_n(k.curve.as_ref(), has_next, [scale, scale], context)?;
        frames.push(Vec2Frame {
            time: k.time.unwrap_or(0.0),
            x: k.x.unwrap_or(default_value) * scale,
            y: k.y.unwrap_or(default_value) * scale,
            curve,
        });
    }
    Ok(frames)
}

fn build_draw_order_offsets(
    offsets: &[DrawOrderOffset],
    slot_count: usize,
    folder_slots: Option<&[usize]>,
    slot_index: &HashMap<String, usize>,
    context: &str,
) -> Result<Vec<usize>, Error> {
    if offsets.len() > slot_count {
        return Err(Error::JsonParse {
            message: format!(
                "{context}: drawOrder offsets count {} exceeds slot count {slot_count}",
                offsets.len()
            ),
        });
    }
    let mut draw_order: Vec<Option<usize>> = vec![None; slot_count];
    let mut unchanged: Vec<usize> = Vec::with_capacity(slot_count - offsets.len());
    let mut original_index = 0usize;

    for off in offsets {
        let skeleton_slot = *slot_index.get(&off.slot).ok_or_else(|| Error::JsonParse {
            message: format!("{context}: drawOrder slot '{}' not found", off.slot),
        })?;
        let index = match folder_slots {
            None => skeleton_slot,
            Some(folder) => folder
                .iter()
                .position(|&s| s == skeleton_slot)
                .ok_or_else(|| Error::JsonParse {
                    message: format!("{context}: slot '{}' not in drawOrder folder", off.slot),
                })?,
        };
        if index < original_index || index >= slot_count {
            return Err(Error::JsonParse {
                message: format!(
                    "{context}: drawOrder slot '{}' out of monotonic order (index {index}, cursor {original_index})",
                    off.slot
                ),
            });
        }
        while original_index != index {
            unchanged.push(original_index);
            original_index += 1;
        }
        let target = (original_index as isize)
            .checked_add(off.offset)
            .ok_or_else(|| Error::JsonParse {
                message: format!("{context}: drawOrder offset overflow"),
            })?;
        if target < 0 || (target as usize) >= slot_count {
            return Err(Error::JsonParse {
                message: format!(
                    "{context}: drawOrder target index {target} out of bounds (slots: {slot_count})"
                ),
            });
        }
        let target = target as usize;
        if draw_order[target].is_some() {
            return Err(Error::JsonParse {
                message: format!("{context}: duplicate drawOrder destination index {target}"),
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
            None => unchanged_iter.next().ok_or_else(|| Error::JsonParse {
                message: format!("{context}: drawOrder unchanged slot underflow"),
            })?,
        };
    }

    Ok(out)
}

fn parse_sequence_mode(name: &str, context: &str) -> Result<SequenceMode, Error> {
    match name {
        "hold" => Ok(SequenceMode::Hold),
        "once" => Ok(SequenceMode::Once),
        "loop" => Ok(SequenceMode::Loop),
        "pingpong" => Ok(SequenceMode::PingPong),
        "onceReverse" => Ok(SequenceMode::OnceReverse),
        "loopReverse" => Ok(SequenceMode::LoopReverse),
        "pingpongReverse" => Ok(SequenceMode::PingPongReverse),
        other => Err(Error::JsonParse {
            message: format!("{context}: unsupported sequence mode '{other}'"),
        }),
    }
}

fn as_object(value: Value, context: &str) -> Result<Map<String, Value>, Error> {
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(Error::JsonParse {
            message: format!("{context}: expected JSON object"),
        }),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "parses a Spine 4.3 animation directly into unified Vec<Timeline> in upstream section order"
)]
pub(crate) fn parse_animation(
    anim_name: String,
    anim_value: Value,
    data_id: SkeletonDataId,
    slot_count: usize,
    bone_index: &HashMap<String, usize>,
    slot_index: &HashMap<String, usize>,
    skin_index: &HashMap<String, usize>,
    skins: &[SkinData],
    constraints: &ParsedConstraints,
    events: &[Arc<EventData>],
    event_index: &HashMap<String, usize>,
    scale: f32,
    budget: &mut LoadBudget,
) -> Result<Arc<Animation>, Error> {
    let mut map = as_object(anim_value, &format!("animation '{anim_name}'"))?;
    let mut timelines: Vec<Timeline> = Vec::new();
    let mut affected_bones: Vec<usize> = Vec::new();
    let mut duration: f32 = 0.0;

    let color = match map.shift_remove("color") {
        Some(Value::String(s)) => {
            parse_hex_color_rgba(&s, &format!("animation '{anim_name}' color"))?
        }
        Some(Value::Null) | None => Animation::DEFAULT_COLOR,
        Some(_) => {
            return Err(Error::JsonParse {
                message: format!("animation '{anim_name}': color must be a hex string"),
            });
        }
    };

    // 1. Slot timelines.
    if let Some(slots_val) = map.shift_remove("slots") {
        let slots_map = as_object(slots_val, &format!("animation '{anim_name}'.slots"))?;
        for (slot_name, slot_tl_val) in slots_map {
            let slot_idx = *slot_index.get(&slot_name).ok_or_else(|| Error::JsonParse {
                message: format!("animation '{anim_name}': unknown slot '{slot_name}'"),
            })?;
            let tl_map = as_object(
                slot_tl_val,
                &format!("animation '{anim_name}'.slots.{slot_name}"),
            )?;
            for (tl_name, keys_val) in tl_map {
                if keys_val.as_array().is_some_and(Vec::is_empty) || keys_val.is_null() {
                    continue;
                }
                let ctx = format!("animation '{anim_name}'.slots.{slot_name}.{tl_name}");
                match tl_name.as_str() {
                    "attachment" => {
                        let keys: Vec<AttachmentKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<AttachmentFrame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for k in keys {
                            frames.push(AttachmentFrame {
                                time: k.time,
                                name: k.name.map(Arc::<str>::from),
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::SlotAttachment(AttachmentTimeline {
                            slot_index: slot_idx,
                            frames,
                        }));
                    }
                    "rgba" => {
                        let keys: Vec<ColorKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<ColorFrame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for (k, has_next) in timeline_keys_with_next(keys) {
                            let color = parse_hex_color_rgba(&k.color, &ctx)?;
                            let curve = parse_curve_n(
                                k.curve.as_ref(),
                                has_next,
                                [1.0, 1.0, 1.0, 1.0],
                                &ctx,
                            )?;
                            frames.push(ColorFrame {
                                time: k.time,
                                color,
                                curve,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::SlotColor(ColorTimeline {
                            slot_index: slot_idx,
                            frames,
                        }));
                    }
                    "rgb" => {
                        let keys: Vec<ColorKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<RgbFrame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for (k, has_next) in timeline_keys_with_next(keys) {
                            let color = parse_hex_color_rgb(&k.color, &ctx)?;
                            let curve =
                                parse_curve_n(k.curve.as_ref(), has_next, [1.0, 1.0, 1.0], &ctx)?;
                            frames.push(RgbFrame {
                                time: k.time,
                                color,
                                curve,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::SlotRgb(RgbTimeline {
                            slot_index: slot_idx,
                            frames,
                        }));
                    }
                    "alpha" => {
                        let keys: Vec<AlphaKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<AlphaFrame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for (k, has_next) in timeline_keys_with_next(keys) {
                            let curve = parse_curve_1(k.curve.as_ref(), has_next, 1.0, &ctx)?;
                            frames.push(AlphaFrame {
                                time: k.time,
                                alpha: k.value,
                                curve,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::SlotAlpha(AlphaTimeline {
                            slot_index: slot_idx,
                            frames,
                        }));
                    }
                    "rgba2" => {
                        let keys: Vec<TwoColorKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<Rgba2Frame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for (k, has_next) in timeline_keys_with_next(keys) {
                            let light = parse_hex_color_rgba(&k.light, &ctx)?;
                            let dark = parse_hex_color_rgb(&k.dark, &ctx)?;
                            let curve = parse_curve_n(k.curve.as_ref(), has_next, [1.0; 7], &ctx)?;
                            frames.push(Rgba2Frame {
                                time: k.time,
                                light,
                                dark,
                                curve,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::SlotRgba2(Rgba2Timeline {
                            slot_index: slot_idx,
                            frames,
                        }));
                    }
                    "rgb2" => {
                        let keys: Vec<TwoColorKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<Rgb2Frame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for (k, has_next) in timeline_keys_with_next(keys) {
                            let light = parse_hex_color_rgb(&k.light, &ctx)?;
                            let dark = parse_hex_color_rgb(&k.dark, &ctx)?;
                            let curve = parse_curve_n(k.curve.as_ref(), has_next, [1.0; 6], &ctx)?;
                            frames.push(Rgb2Frame {
                                time: k.time,
                                light,
                                dark,
                                curve,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        timelines.push(Timeline::SlotRgb2(Rgb2Timeline {
                            slot_index: slot_idx,
                            frames,
                        }));
                    }
                    other => {
                        return Err(Error::JsonParse {
                            message: format!("{ctx}: unsupported slot timeline '{other}'"),
                        });
                    }
                }
            }
        }
    }

    // 2. Bone timelines (records every bone group header in `affected_bones`, even if empty).
    if let Some(bones_val) = map.shift_remove("bones") {
        let bones_map = as_object(bones_val, &format!("animation '{anim_name}'.bones"))?;
        affected_bones.reserve(bones_map.len());
        for (bone_name, bone_tl_val) in bones_map {
            let bone_idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
                message: format!("animation '{anim_name}': unknown bone '{bone_name}'"),
            })?;
            affected_bones.push(bone_idx);
            let tl_map = as_object(
                bone_tl_val,
                &format!("animation '{anim_name}'.bones.{bone_name}"),
            )?;
            for (tl_name, keys_val) in tl_map {
                if keys_val.as_array().is_some_and(Vec::is_empty) || keys_val.is_null() {
                    continue;
                }
                let ctx = format!("animation '{anim_name}'.bones.{bone_name}.{tl_name}");
                let bone_tl = match tl_name.as_str() {
                    "rotate" => {
                        let keys: Vec<FloatKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<RotateFrame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for (k, has_next) in timeline_keys_with_next(keys) {
                            let curve = parse_curve_1(k.curve.as_ref(), has_next, 1.0, &ctx)?;
                            frames.push(RotateFrame {
                                time: k.time.unwrap_or(0.0),
                                angle: k.value.unwrap_or(0.0),
                                curve,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::Rotate(RotateTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "translate" => {
                        let frames = parse_vec2_frames(keys_val, 0.0, scale, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::Translate(TranslateTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "translatex" => {
                        let frames = parse_float_frames(keys_val, 0.0, scale, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::TranslateX(TranslateXTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "translatey" => {
                        let frames = parse_float_frames(keys_val, 0.0, scale, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::TranslateY(TranslateYTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "scale" => {
                        let frames = parse_vec2_frames(keys_val, 1.0, 1.0, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::Scale(ScaleTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "scalex" => {
                        let frames = parse_float_frames(keys_val, 1.0, 1.0, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::ScaleX(ScaleXTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "scaley" => {
                        let frames = parse_float_frames(keys_val, 1.0, 1.0, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::ScaleY(ScaleYTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "shear" => {
                        let frames = parse_vec2_frames(keys_val, 0.0, 1.0, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::Shear(ShearTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "shearx" => {
                        let frames = parse_float_frames(keys_val, 0.0, 1.0, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::ShearX(ShearXTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "sheary" => {
                        let frames = parse_float_frames(keys_val, 0.0, 1.0, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::ShearY(ShearYTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    "inherit" => {
                        let keys: Vec<InheritKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<InheritFrame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for k in keys {
                            let inherit = parse_inherit(k.inherit.as_deref().unwrap_or("normal"))?;
                            frames.push(InheritFrame {
                                time: k.time,
                                inherit,
                            });
                        }
                        if let Some(last) = frames.last() {
                            duration = duration.max(last.time);
                        }
                        BoneTimeline::Inherit(InheritTimeline {
                            bone_index: bone_idx,
                            frames,
                        })
                    }
                    other => {
                        return Err(Error::JsonParse {
                            message: format!("{ctx}: unsupported bone timeline '{other}'"),
                        });
                    }
                };
                timelines.push(Timeline::Bone(bone_tl));
            }
        }
    }

    // 3. IK constraint timelines.
    if let Some(ik_val) = map.shift_remove("ik") {
        let ik_map = as_object(ik_val, &format!("animation '{anim_name}'.ik"))?;
        for (constraint_name, keys_val) in ik_map {
            let ctx = format!("animation '{anim_name}'.ik.{constraint_name}");
            let keys: Vec<IkTimelineKey> = from_json_value(keys_val, &ctx)?;
            if keys.is_empty() {
                continue;
            }
            let constraint_index =
                *constraints
                    .ik_index
                    .get(&constraint_name)
                    .ok_or_else(|| Error::JsonParse {
                        message: format!("{ctx}: unknown IK constraint '{constraint_name}'"),
                    })?;
            check_timeline_budget(&timelines, budget, &anim_name)?;
            check_frame_budget::<IkFrame>(keys.len(), budget, &ctx)?;
            let mut frames = Vec::with_capacity(keys.len());
            for (k, has_next) in timeline_keys_with_next(keys) {
                let curve = parse_curve_n(k.curve.as_ref(), has_next, [1.0, scale], &ctx)?;
                frames.push(IkFrame {
                    time: k.time,
                    mix: k.mix.unwrap_or(1.0),
                    softness: k.softness.unwrap_or(0.0) * scale,
                    bend_direction: if k.bend_positive.unwrap_or(true) {
                        1
                    } else {
                        -1
                    },
                    compress: k.compress,
                    stretch: k.stretch,
                    curve,
                });
            }
            if let Some(last) = frames.last() {
                duration = duration.max(last.time);
            }
            timelines.push(Timeline::IkConstraint(IkConstraintTimeline {
                constraint_index,
                frames,
            }));
        }
    }

    // 4. Transform constraint timelines.
    if let Some(tf_val) = map.shift_remove("transform") {
        let tf_map = as_object(tf_val, &format!("animation '{anim_name}'.transform"))?;
        for (constraint_name, keys_val) in tf_map {
            let ctx = format!("animation '{anim_name}'.transform.{constraint_name}");
            let keys: Vec<TransformTimelineKey> = from_json_value(keys_val, &ctx)?;
            if keys.is_empty() {
                continue;
            }
            let constraint_index = *constraints
                .transform_index
                .get(&constraint_name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!("{ctx}: unknown transform constraint '{constraint_name}'"),
                })?;
            check_timeline_budget(&timelines, budget, &anim_name)?;
            check_frame_budget::<TransformFrame>(keys.len(), budget, &ctx)?;
            let mut frames = Vec::with_capacity(keys.len());
            for (k, has_next) in timeline_keys_with_next(keys) {
                let mix_x = k.mix_x.unwrap_or(1.0);
                // Matches SkeletonJson.cpp:1110-1111: mixY defaults to mixX; mixScaleY defaults to 1.
                let mix_y = k.mix_y.unwrap_or(mix_x);
                let curve = parse_curve_n(k.curve.as_ref(), has_next, [1.0; 6], &ctx)?;
                frames.push(TransformFrame {
                    time: k.time,
                    mix_rotate: k.mix_rotate.unwrap_or(1.0),
                    mix_x,
                    mix_y,
                    mix_scale_x: k.mix_scale_x.unwrap_or(1.0),
                    mix_scale_y: k.mix_scale_y.unwrap_or(1.0),
                    mix_shear_y: k.mix_shear_y.unwrap_or(1.0),
                    curve,
                });
            }
            if let Some(last) = frames.last() {
                duration = duration.max(last.time);
            }
            timelines.push(Timeline::TransformConstraint(TransformConstraintTimeline {
                constraint_index,
                frames,
            }));
        }
    }

    // 5. Path constraint timelines.
    if let Some(path_val) = map.shift_remove("path") {
        let path_map = as_object(path_val, &format!("animation '{anim_name}'.path"))?;
        for (constraint_name, tl_val) in path_map {
            let constraint_index =
                *constraints
                    .path_index
                    .get(&constraint_name)
                    .ok_or_else(|| Error::JsonParse {
                        message: format!(
                            "animation '{anim_name}': unknown path constraint '{constraint_name}'"
                        ),
                    })?;
            let path_data = &constraints.path_constraints[constraint_index];
            let tl_map = as_object(
                tl_val,
                &format!("animation '{anim_name}'.path.{constraint_name}"),
            )?;
            for (tl_name, keys_val) in tl_map {
                let ctx = format!("animation '{anim_name}'.path.{constraint_name}.{tl_name}");
                match tl_name.as_str() {
                    "position" => {
                        let s = if path_data.position_mode == PositionMode::Fixed {
                            scale
                        } else {
                            1.0
                        };
                        let frames = parse_float_frames(keys_val, 0.0, s, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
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
                    "spacing" => {
                        let s = if matches!(
                            path_data.spacing_mode,
                            SpacingMode::Length | SpacingMode::Fixed
                        ) {
                            scale
                        } else {
                            1.0
                        };
                        let frames = parse_float_frames(keys_val, 0.0, s, budget, &ctx)?;
                        if frames.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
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
                    "mix" => {
                        let keys: Vec<PathMixKey> = from_json_value(keys_val, &ctx)?;
                        if keys.is_empty() {
                            continue;
                        }
                        check_timeline_budget(&timelines, budget, &anim_name)?;
                        check_frame_budget::<PathMixFrame>(keys.len(), budget, &ctx)?;
                        let mut frames = Vec::with_capacity(keys.len());
                        for (k, has_next) in timeline_keys_with_next(keys) {
                            let mix_x = k.mix_x.unwrap_or(1.0);
                            let mix_y = k.mix_y.unwrap_or(mix_x);
                            let curve =
                                parse_curve_n(k.curve.as_ref(), has_next, [1.0, 1.0, 1.0], &ctx)?;
                            frames.push(PathMixFrame {
                                time: k.time,
                                mix_rotate: k.mix_rotate.unwrap_or(1.0),
                                mix_x,
                                mix_y,
                                curve,
                            });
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
                    _ => {}
                }
            }
        }
    }

    // 6. Physics constraint timelines.
    if let Some(phys_val) = map.shift_remove("physics") {
        let phys_map = as_object(phys_val, &format!("animation '{anim_name}'.physics"))?;
        for (constraint_name, tl_val) in phys_map {
            let constraint_index: i32 = if constraint_name.is_empty() {
                -1
            } else {
                let idx = *constraints
                    .physics_index
                    .get(&constraint_name)
                    .ok_or_else(|| Error::JsonParse {
                        message: format!(
                            "animation '{anim_name}': unknown physics constraint '{constraint_name}'"
                        ),
                    })?;
                idx as i32
            };
            let tl_map = as_object(
                tl_val,
                &format!("animation '{anim_name}'.physics.{constraint_name}"),
            )?;
            for (tl_name, keys_val) in tl_map {
                let ctx = format!("animation '{anim_name}'.physics.{constraint_name}.{tl_name}");
                if tl_name == "reset" {
                    let keys: Vec<PhysicsResetKey> = from_json_value(keys_val, &ctx)?;
                    if keys.is_empty() {
                        continue;
                    }
                    check_timeline_budget(&timelines, budget, &anim_name)?;
                    check_frame_budget::<f32>(keys.len(), budget, &ctx)?;
                    let frames: Vec<f32> = keys.into_iter().map(|k| k.time).collect();
                    if let Some(&last) = frames.last() {
                        duration = duration.max(last);
                    }
                    timelines.push(Timeline::PhysicsReset(PhysicsConstraintResetTimeline {
                        constraint_index,
                        frames,
                    }));
                    continue;
                }

                let default_value = if tl_name == "mix" { 1.0 } else { 0.0 };
                let ctor: fn(PhysicsConstraintFloatTimeline) -> PhysicsConstraintTimeline =
                    match tl_name.as_str() {
                        "inertia" => PhysicsConstraintTimeline::Inertia,
                        "strength" => PhysicsConstraintTimeline::Strength,
                        "damping" => PhysicsConstraintTimeline::Damping,
                        "mass" => PhysicsConstraintTimeline::Mass,
                        "wind" => PhysicsConstraintTimeline::Wind,
                        "gravity" => PhysicsConstraintTimeline::Gravity,
                        "mix" => PhysicsConstraintTimeline::Mix,
                        _ => continue,
                    };
                let frames = parse_float_frames(keys_val, default_value, 1.0, budget, &ctx)?;
                if frames.is_empty() {
                    continue;
                }
                check_timeline_budget(&timelines, budget, &anim_name)?;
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
    }

    // 7. Slider constraint timelines.
    if let Some(slider_val) = map.shift_remove("slider") {
        let slider_map = as_object(slider_val, &format!("animation '{anim_name}'.slider"))?;
        for (constraint_name, tl_val) in slider_map {
            let constraint_index =
                *constraints
                    .slider_index
                    .get(&constraint_name)
                    .ok_or_else(|| Error::JsonParse {
                        message: format!(
                            "animation '{anim_name}': unknown slider constraint '{constraint_name}'"
                        ),
                    })?;
            let tl_map = as_object(
                tl_val,
                &format!("animation '{anim_name}'.slider.{constraint_name}"),
            )?;
            for (tl_name, keys_val) in tl_map {
                let ctx = format!("animation '{anim_name}'.slider.{constraint_name}.{tl_name}");
                let is_time = match tl_name.as_str() {
                    "time" => true,
                    "mix" => false,
                    _ => continue,
                };
                // Matches SkeletonJson.cpp:1265-1267: both use defaultValue = 1.0, scale = 1.0.
                let frames = parse_float_frames(keys_val, 1.0, 1.0, budget, &ctx)?;
                if frames.is_empty() {
                    continue;
                }
                check_timeline_budget(&timelines, budget, &anim_name)?;
                if let Some(last) = frames.last() {
                    duration = duration.max(last.time);
                }
                let timeline = SliderConstraintTimeline {
                    constraint_index,
                    frames,
                };
                if is_time {
                    timelines.push(Timeline::SliderTime(timeline));
                } else {
                    timelines.push(Timeline::SliderMix(timeline));
                }
            }
        }
    }

    // 8. Attachment timelines (deform & sequence).
    if let Some(att_val) = map.shift_remove("attachments") {
        let skins_map = as_object(att_val, &format!("animation '{anim_name}'.attachments"))?;
        for (skin_name, slots_val) in skins_map {
            let skin_idx = *skin_index.get(&skin_name).ok_or_else(|| Error::JsonParse {
                message: format!(
                    "animation '{anim_name}': unknown skin '{skin_name}' in attachments"
                ),
            })?;
            let skin = &skins[skin_idx];
            let skin_arc: Arc<str> = Arc::clone(skin.name_arc());
            let slots_map = as_object(
                slots_val,
                &format!("animation '{anim_name}'.attachments.{skin_name}"),
            )?;
            for (slot_name, atts_val) in slots_map {
                let slot_idx = *slot_index.get(&slot_name).ok_or_else(|| Error::JsonParse {
                    message: format!(
                        "animation '{anim_name}': unknown slot '{slot_name}' in attachments"
                    ),
                })?;
                let atts_map = as_object(
                    atts_val,
                    &format!("animation '{anim_name}'.attachments.{skin_name}.{slot_name}"),
                )?;
                for (att_name, tl_val) in atts_map {
                    let attachment = skin.attachment(slot_idx, &att_name).ok_or_else(|| {
                        Error::JsonParse {
                            message: format!(
                                "animation '{anim_name}': attachment '{att_name}' not found in skin '{skin_name}' slot '{slot_name}'"
                            ),
                        }
                    })?;
                    let tl_map = as_object(
                        tl_val,
                        &format!(
                            "animation '{anim_name}'.attachments.{skin_name}.{slot_name}.{att_name}"
                        ),
                    )?;
                    let att_arc: Arc<str> = Arc::from(att_name.as_str());
                    for (tl_name, keys_val) in tl_map {
                        let ctx = format!(
                            "animation '{anim_name}'.attachments.{skin_name}.{slot_name}.{att_name}.{tl_name}"
                        );
                        match tl_name.as_str() {
                            "deform" => {
                                let keys: Vec<DeformKey> = from_json_value(keys_val, &ctx)?;
                                if keys.is_empty() {
                                    continue;
                                }
                                let (vertex_id, mesh_verts) = match attachment {
                                    AttachmentData::Mesh(m) => (m.vertex_id, m.vertices()),
                                    AttachmentData::Path(p) => (p.vertex_id, &p.vertices),
                                    AttachmentData::BoundingBox(b) => (b.vertex_id, &b.vertices),
                                    AttachmentData::Clipping(c) => (c.vertex_id, &c.vertices),
                                    _ => {
                                        return Err(Error::JsonParse {
                                            message: format!(
                                                "{ctx}: deform timeline targets non-vertex attachment"
                                            ),
                                        });
                                    }
                                };
                                let deform_len = mesh_verts.deform_len();
                                let setup_vertices: Option<Arc<[f32]>> = match mesh_verts {
                                    MeshVertices::Unweighted(pts) => {
                                        budget.charge_elements::<f32>(deform_len, &ctx)?;
                                        let mut flat = Vec::with_capacity(deform_len);
                                        for &[x, y] in pts {
                                            flat.push(x);
                                            flat.push(y);
                                        }
                                        Some(Arc::from(flat))
                                    }
                                    MeshVertices::Weighted(_) => None,
                                };

                                check_timeline_budget(&timelines, budget, &anim_name)?;
                                check_frame_budget::<DeformFrame>(keys.len(), budget, &ctx)?;
                                let mut frames = Vec::with_capacity(keys.len());
                                for (k, has_next) in timeline_keys_with_next(keys) {
                                    budget.charge_elements::<f32>(deform_len, &ctx)?;
                                    let vertices = match k.vertices {
                                        None => match &setup_vertices {
                                            Some(setup) => setup.to_vec(),
                                            None => vec![0.0; deform_len],
                                        },
                                        Some(delta) => {
                                            let end = k
                                                .offset
                                                .checked_add(delta.len())
                                                .ok_or_else(|| Error::JsonParse {
                                                    message: format!(
                                                        "{ctx}: deform offset overflow"
                                                    ),
                                                })?;
                                            if end > deform_len {
                                                return Err(Error::JsonParse {
                                                    message: format!(
                                                        "{ctx}: deform range {}..{end} exceeds vertex length {deform_len}",
                                                        k.offset
                                                    ),
                                                });
                                            }
                                            let mut deform = vec![0.0f32; deform_len];
                                            for (dst, src) in
                                                deform[k.offset..end].iter_mut().zip(delta)
                                            {
                                                *dst = src * scale;
                                            }
                                            if let Some(setup) = setup_vertices.as_deref() {
                                                for (dst, &s) in deform.iter_mut().zip(setup.iter())
                                                {
                                                    *dst += s;
                                                }
                                            }
                                            deform
                                        }
                                    };
                                    let curve =
                                        parse_curve_1(k.curve.as_ref(), has_next, 1.0, &ctx)?;
                                    frames.push(DeformFrame {
                                        time: k.time,
                                        vertices,
                                        curve,
                                    });
                                }
                                if let Some(last) = frames.last() {
                                    duration = duration.max(last.time);
                                }
                                timelines.push(Timeline::Deform(DeformTimeline {
                                    skin: Arc::clone(&skin_arc),
                                    slot_index: slot_idx,
                                    attachment: Arc::clone(&att_arc),
                                    timeline_attachment_id: attachment.attachment_id(),
                                    vertex_count: deform_len,
                                    property_id: deform_property_id(slot_idx, vertex_id),
                                    setup_vertices,
                                    frames,
                                }));
                            }
                            "sequence" => {
                                let keys: Vec<SequenceKey> = from_json_value(keys_val, &ctx)?;
                                if keys.is_empty() {
                                    continue;
                                }
                                let seq_id = attachment.sequence_id().ok_or_else(|| {
                                    Error::JsonParse {
                                        message: format!(
                                            "{ctx}: sequence timeline targets attachment without sequence"
                                        ),
                                    }
                                })?;
                                check_timeline_budget(&timelines, budget, &anim_name)?;
                                check_frame_budget::<SequenceFrame>(keys.len(), budget, &ctx)?;
                                let mut frames = Vec::with_capacity(keys.len());
                                let mut last_delay = 0.0f32;
                                for k in keys {
                                    let delay = k.delay.unwrap_or(last_delay);
                                    last_delay = delay;
                                    let mode = parse_sequence_mode(
                                        k.mode.as_deref().unwrap_or("hold"),
                                        &ctx,
                                    )?;
                                    frames.push(SequenceFrame {
                                        time: k.time,
                                        mode,
                                        index: k.index,
                                        delay,
                                    });
                                }
                                if let Some(last) = frames.last() {
                                    duration = duration.max(last.time);
                                }
                                timelines.push(Timeline::Sequence(SequenceTimeline {
                                    skin: Arc::clone(&skin_arc),
                                    slot_index: slot_idx,
                                    attachment: Arc::clone(&att_arc),
                                    timeline_attachment_id: attachment.attachment_id(),
                                    property_id: sequence_property_id(slot_idx, seq_id),
                                    frames,
                                }));
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    // 9. Draw order timeline.
    if let Some(draw_order_val) = map.shift_remove("drawOrder") {
        let ctx = format!("animation '{anim_name}'.drawOrder");
        let keys: Vec<DrawOrderKey> = from_json_value(draw_order_val, &ctx)?;
        if !keys.is_empty() {
            check_timeline_budget(&timelines, budget, &anim_name)?;
            check_frame_budget::<DrawOrderFrame>(keys.len(), budget, &ctx)?;
            let mut frames = Vec::with_capacity(keys.len());
            for k in keys {
                let order = match k.offsets {
                    Some(offsets) if !offsets.is_empty() => {
                        budget.charge_elements::<usize>(slot_count, &ctx)?;
                        Some(build_draw_order_offsets(
                            &offsets, slot_count, None, slot_index, &ctx,
                        )?)
                    }
                    _ => None,
                };
                frames.push(DrawOrderFrame {
                    time: k.time,
                    draw_order_to_setup_index: order,
                });
            }
            if let Some(last) = frames.last() {
                duration = duration.max(last.time);
            }
            timelines.push(Timeline::DrawOrder(DrawOrderTimeline { frames }));
        }
    }

    // 10. Draw order folder timelines.
    if let Some(folder_val) = map.shift_remove("drawOrderFolder") {
        let folder_map = as_object(
            folder_val,
            &format!("animation '{anim_name}'.drawOrderFolder"),
        )?;
        for (folder_name, def_val) in folder_map {
            let ctx = format!("animation '{anim_name}'.drawOrderFolder.{folder_name}");
            let def: DrawOrderFolderDef = from_json_value(def_val, &ctx)?;
            budget.charge_elements::<usize>(def.slots.len(), &ctx)?;
            let mut folder_slots = Vec::with_capacity(def.slots.len());
            for s in def.slots {
                let idx = *slot_index.get(&s).ok_or_else(|| Error::JsonParse {
                    message: format!("{ctx}: drawOrder folder slot '{s}' not found"),
                })?;
                folder_slots.push(idx);
            }
            let keys = def.keys.unwrap_or_default();
            check_timeline_budget(&timelines, budget, &anim_name)?;
            check_frame_budget::<DrawOrderFolderFrame>(keys.len(), budget, &ctx)?;
            let mut frames = Vec::with_capacity(keys.len());
            for k in keys {
                let order = match k.offsets {
                    Some(offsets) if !offsets.is_empty() => {
                        budget.charge_elements::<usize>(folder_slots.len(), &ctx)?;
                        Some(build_draw_order_offsets(
                            &offsets,
                            folder_slots.len(),
                            Some(&folder_slots),
                            slot_index,
                            &ctx,
                        )?)
                    }
                    _ => None,
                };
                frames.push(DrawOrderFolderFrame {
                    time: k.time,
                    folder_draw_order: order,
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
    }

    // 11. Event timeline.
    if let Some(events_val) = map.shift_remove("events") {
        let ctx = format!("animation '{anim_name}'.events");
        let keys: Vec<EventKey> = from_json_value(events_val, &ctx)?;
        if !keys.is_empty() {
            check_timeline_budget(&timelines, budget, &anim_name)?;
            check_frame_budget::<Event>(keys.len(), budget, &ctx)?;
            let mut event_list = Vec::with_capacity(keys.len());
            for k in keys {
                let ev_idx = *event_index.get(&k.name).ok_or_else(|| Error::JsonParse {
                    message: format!("{ctx}: unknown event '{}'", k.name),
                })?;
                let data = Arc::clone(&events[ev_idx]);
                let setup = data.setup_pose();
                let mut ev = Event::new(k.time, Arc::clone(&data));
                ev.set_int(k.int_value.unwrap_or_else(|| setup.int_value()));
                ev.set_float(k.float_value.unwrap_or_else(|| setup.float_value()));
                match k.string {
                    Some(s) => {
                        budget.charge_bytes(s.len(), &ctx)?;
                        ev.set_string(s);
                    }
                    None => ev.set_string(Arc::clone(setup.string_arc())),
                }
                if !data.audio_path().is_empty() {
                    ev.set_volume(k.volume.unwrap_or_else(|| setup.volume()));
                    ev.set_balance(k.balance.unwrap_or_else(|| setup.balance()));
                }
                event_list.push(ev);
            }
            if let Some(last) = event_list.last() {
                duration = duration.max(last.time());
            }
            timelines.push(Timeline::Event(EventTimeline::from_events(event_list)));
        }
    }

    Ok(Arc::new(Animation::from_timelines(
        anim_name,
        duration,
        color,
        timelines,
        affected_bones,
        Some(data_id),
    )))
}

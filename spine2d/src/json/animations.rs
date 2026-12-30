use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::{
    self, DeserializeOwned, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess,
    Visitor,
};

use crate::{
    AlphaFrame, AlphaTimeline, Animation, AttachmentFrame, AttachmentTimeline, BoneTimeline,
    ColorFrame, ColorTimeline, DeformFrame, DeformTimeline, DrawOrderFolderFrame,
    DrawOrderFolderTimeline, DrawOrderFrame, DrawOrderTimeline, Error, Event, EventData,
    EventTimeline, FloatFrame, IkConstraintTimeline, IkFrame, InheritFrame, InheritTimeline,
    LoadBudget, PathConstraintMixTimeline, PathConstraintPositionTimeline,
    PathConstraintSpacingTimeline, PathConstraintTimeline, PathMixFrame,
    PhysicsConstraintFloatTimeline, PhysicsConstraintResetTimeline, PhysicsConstraintTimeline,
    PositionMode, Rgb2Frame, Rgb2Timeline, RgbFrame, RgbTimeline, Rgba2Frame, Rgba2Timeline,
    RotateFrame, RotateTimeline, ScaleTimeline, ScaleXTimeline, ScaleYTimeline, SequenceFrame,
    SequenceMode, SequenceTimeline, ShearTimeline, ShearXTimeline, ShearYTimeline, SkeletonDataId,
    SkinData, SliderConstraintTimeline, SpacingMode, Timeline, TransformConstraintTimeline,
    TransformFrame, TranslateTimeline, TranslateXTimeline, TranslateYTimeline, Vec2Frame,
    deform_property_id, sequence_property_id,
};

use super::bounded::{
    BoundedCopyVecSeed, BoundedStringVecSeed, CountLimit, GuardedKeySeed, JsonBudget, OptSeed,
    charge_bytes_direct, charge_opt_str_direct, charge_str_direct, no_extra_charge,
};
use super::constraints::ParsedConstraints;
use super::curves::{RawCurve, parse_curve_1, parse_curve_n, timeline_keys_with_next};
use super::skeleton::parse_inherit;
use super::{parse_hex_color_rgb, parse_hex_color_rgba};

// ---------------------------------------------------------------------------
// Typed raw animation key structs (zero serde_json::Value)
// ---------------------------------------------------------------------------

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
    curve: Option<RawCurve>,
}

#[derive(Debug, Deserialize)]
struct AlphaKey {
    #[serde(default)]
    time: f32,
    #[serde(default)]
    value: f32,
    #[serde(default)]
    curve: Option<RawCurve>,
}

#[derive(Debug, Deserialize)]
struct TwoColorKey {
    #[serde(default)]
    time: f32,
    light: String,
    dark: String,
    #[serde(default)]
    curve: Option<RawCurve>,
}

#[derive(Debug, Deserialize)]
struct FloatKey {
    #[serde(default)]
    time: Option<f32>,
    #[serde(default)]
    value: Option<f32>,
    #[serde(default)]
    curve: Option<RawCurve>,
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
    curve: Option<RawCurve>,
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
    curve: Option<RawCurve>,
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
    curve: Option<RawCurve>,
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
    curve: Option<RawCurve>,
}

#[derive(Debug, Deserialize)]
struct PhysicsResetKey {
    #[serde(default)]
    time: f32,
}

#[derive(Debug)]
struct DeformKey {
    time: f32,
    offset: usize,
    vertices: Option<Vec<f32>>,
    curve: Option<RawCurve>,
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

#[derive(Debug)]
struct DrawOrderKey {
    time: f32,
    offsets: Option<Vec<DrawOrderOffset>>,
}

#[derive(Debug)]
struct DrawOrderFolderDef {
    slots: Vec<String>,
    keys: Vec<DrawOrderKey>,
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

#[derive(Debug)]
enum RawSlotTimeline {
    Attachment(Vec<AttachmentKey>),
    Rgba(Vec<ColorKey>),
    Rgb(Vec<ColorKey>),
    Alpha(Vec<AlphaKey>),
    Rgba2(Vec<TwoColorKey>),
    Rgb2(Vec<TwoColorKey>),
}

#[derive(Debug)]
enum RawBoneTimeline {
    Rotate(Vec<FloatKey>),
    Translate(Vec<Vec2Key>),
    TranslateX(Vec<FloatKey>),
    TranslateY(Vec<FloatKey>),
    Scale(Vec<Vec2Key>),
    ScaleX(Vec<FloatKey>),
    ScaleY(Vec<FloatKey>),
    Shear(Vec<Vec2Key>),
    ShearX(Vec<FloatKey>),
    ShearY(Vec<FloatKey>),
    Inherit(Vec<InheritKey>),
}

#[derive(Debug)]
enum RawPathTimeline {
    Position(Vec<FloatKey>),
    Spacing(Vec<FloatKey>),
    Mix(Vec<PathMixKey>),
}

#[derive(Debug)]
enum RawPhysicsTimeline {
    Inertia(Vec<FloatKey>),
    Strength(Vec<FloatKey>),
    Damping(Vec<FloatKey>),
    Mass(Vec<FloatKey>),
    Wind(Vec<FloatKey>),
    Gravity(Vec<FloatKey>),
    Mix(Vec<FloatKey>),
    Reset(Vec<PhysicsResetKey>),
}

#[derive(Debug)]
enum RawSliderTimeline {
    Time(Vec<FloatKey>),
    Mix(Vec<FloatKey>),
}

#[derive(Debug)]
enum RawAttachmentTimeline {
    Deform(Vec<DeformKey>),
    Sequence(Vec<SequenceKey>),
}

type RawSlotMap = IndexMap<String, IndexMap<String, RawSlotTimeline>>;
type RawBoneMap = IndexMap<String, IndexMap<String, RawBoneTimeline>>;
type RawAttachmentMap =
    IndexMap<String, IndexMap<String, IndexMap<String, IndexMap<String, RawAttachmentTimeline>>>>;

/// Typed, pre-budgeted raw animation parsed directly from the JSON stream without `serde_json::Value`.
#[derive(Debug, Default)]
pub(crate) struct RawAnimationDef {
    color: Option<String>,
    slots: RawSlotMap,
    bones: RawBoneMap,
    ik: IndexMap<String, Vec<IkTimelineKey>>,
    transform: IndexMap<String, Vec<TransformTimelineKey>>,
    path: IndexMap<String, IndexMap<String, RawPathTimeline>>,
    physics: IndexMap<String, IndexMap<String, RawPhysicsTimeline>>,
    slider: IndexMap<String, IndexMap<String, RawSliderTimeline>>,
    attachments: RawAttachmentMap,
    draw_order: Vec<DrawOrderKey>,
    draw_order_folder: IndexMap<String, DrawOrderFolderDef>,
    events: Vec<EventKey>,
}

// ---------------------------------------------------------------------------
// Streaming DeserializeSeed machinery for animations
// ---------------------------------------------------------------------------

fn charge_curve_opt(
    curve: Option<&RawCurve>,
    state: &mut JsonBudget,
    ctx: &str,
) -> Result<(), Error> {
    charge_bytes_direct(state, curve.map_or(0, RawCurve::heap_bytes), ctx)
}

fn charge_attachment_key(
    k: &AttachmentKey,
    state: &mut JsonBudget,
    ctx: &str,
) -> Result<(), Error> {
    charge_opt_str_direct(state, k.name.as_deref(), ctx)
}

fn charge_color_key(k: &ColorKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_str_direct(state, &k.color, ctx)?;
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_alpha_key(k: &AlphaKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_two_color_key(k: &TwoColorKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_str_direct(state, &k.light, ctx)?;
    charge_str_direct(state, &k.dark, ctx)?;
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_float_key(k: &FloatKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_vec2_key(k: &Vec2Key, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_inherit_key(k: &InheritKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_opt_str_direct(state, k.inherit.as_deref(), ctx)
}

fn charge_ik_key(k: &IkTimelineKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_transform_key(
    k: &TransformTimelineKey,
    state: &mut JsonBudget,
    ctx: &str,
) -> Result<(), Error> {
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_path_mix_key(k: &PathMixKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_curve_opt(k.curve.as_ref(), state, ctx)
}

fn charge_sequence_key(k: &SequenceKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_opt_str_direct(state, k.mode.as_deref(), ctx)
}

fn charge_event_key(k: &EventKey, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_str_direct(state, &k.name, ctx)?;
    charge_opt_str_direct(state, k.string.as_deref(), ctx)
}

fn charge_draw_order_offset(
    off: &DrawOrderOffset,
    state: &mut JsonBudget,
    ctx: &str,
) -> Result<(), Error> {
    charge_str_direct(state, &off.slot, ctx)
}

/// Streams a timeline keyframe array of `DeserializeOwned` keys, enforcing
/// `max_timelines_per_animation` on the first key (empty/null arrays do not count as timelines),
/// `max_frames_per_timeline` on every key, and `max_decoded_bytes` (`ChargeT` + `extra_charge`).
struct TimelineKeysSeed<'a, Key, ChargeT> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    tl_ctx: &'a str,
    extra_charge: fn(&Key, &mut JsonBudget, &str) -> Result<(), Error>,
    _marker: PhantomData<fn() -> (Key, ChargeT)>,
}

impl<'a, Key, ChargeT> TimelineKeysSeed<'a, Key, ChargeT> {
    fn new(
        state: &'a mut JsonBudget,
        timeline_count: &'a mut usize,
        anim_ctx: &'a str,
        tl_ctx: &'a str,
        extra_charge: fn(&Key, &mut JsonBudget, &str) -> Result<(), Error>,
    ) -> Self {
        Self {
            state,
            timeline_count,
            anim_ctx,
            tl_ctx,
            extra_charge,
            _marker: PhantomData,
        }
    }
}

impl<'de, Key: DeserializeOwned, ChargeT> DeserializeSeed<'de>
    for TimelineKeysSeed<'_, Key, ChargeT>
{
    type Value = Vec<Key>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<'a, Key, ChargeT> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            tl_ctx: &'a str,
            extra_charge: fn(&Key, &mut JsonBudget, &str) -> Result<(), Error>,
            _marker: PhantomData<fn() -> (Key, ChargeT)>,
        }

        struct FrameSeed<'a, Key, ChargeT> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            tl_ctx: &'a str,
            next_frame_index: usize,
            _marker: PhantomData<fn() -> (Key, ChargeT)>,
        }

        impl<'de, Key: DeserializeOwned, ChargeT> DeserializeSeed<'de> for FrameSeed<'_, Key, ChargeT> {
            type Value = Key;

            fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: Deserializer<'de>,
            {
                if self.next_frame_index == 1 {
                    let max_tl = self.state.limits().max_timelines_per_animation;
                    *self.timeline_count += 1;
                    self.state.check_count(
                        "max_timelines_per_animation",
                        *self.timeline_count,
                        max_tl,
                        self.anim_ctx,
                    )?;
                }
                let max_frames = self.state.limits().max_frames_per_timeline;
                self.state.check_count(
                    "max_frames_per_timeline",
                    self.next_frame_index,
                    max_frames,
                    self.tl_ctx,
                )?;
                self.state
                    .charge_elements::<ChargeT, D::Error>(1, self.tl_ctx)?;
                Key::deserialize(deserializer)
            }
        }

        impl<'de, Key: DeserializeOwned, ChargeT> Visitor<'de> for SeqVisitor<'_, Key, ChargeT> {
            type Value = Vec<Key>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of timeline keyframes")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = Vec::new();
                while let Some(key) = seq.next_element_seed(FrameSeed::<Key, ChargeT> {
                    state: self.state,
                    timeline_count: self.timeline_count,
                    anim_ctx: self.anim_ctx,
                    tl_ctx: self.tl_ctx,
                    next_frame_index: out.len() + 1,
                    _marker: PhantomData,
                })? {
                    if let Err(err) = (self.extra_charge)(&key, self.state, self.tl_ctx) {
                        return Err(self.state.fail(err));
                    }
                    out.push(key);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_seq(SeqVisitor::<Key, ChargeT> {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            tl_ctx: self.tl_ctx,
            extra_charge: self.extra_charge,
            _marker: PhantomData,
        })
    }
}

/// Streams a `DeformKey` with budgeted `vertices: Option<Vec<f32>>`.
struct DeformKeySeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    tl_ctx: &'a str,
    next_frame_index: usize,
}

impl<'de> DeserializeSeed<'de> for DeformKeySeed<'_> {
    type Value = DeformKey;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if self.next_frame_index == 1 {
            let max_tl = self.state.limits().max_timelines_per_animation;
            *self.timeline_count += 1;
            self.state.check_count(
                "max_timelines_per_animation",
                *self.timeline_count,
                max_tl,
                self.anim_ctx,
            )?;
        }
        let max_frames = self.state.limits().max_frames_per_timeline;
        self.state.check_count(
            "max_frames_per_timeline",
            self.next_frame_index,
            max_frames,
            self.tl_ctx,
        )?;
        self.state
            .charge_elements::<DeformFrame, D::Error>(1, self.tl_ctx)?;

        struct KeyVisitor<'a> {
            state: &'a mut JsonBudget,
            tl_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for KeyVisitor<'_> {
            type Value = DeformKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine deform keyframe object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut time = 0.0f32;
                let mut offset = 0usize;
                let mut vertices: Option<Vec<f32>> = None;
                let mut curve: Option<RawCurve> = None;
                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    match field.as_ref() {
                        "time" => time = map.next_value()?,
                        "offset" => offset = map.next_value()?,
                        "vertices" => {
                            vertices = map.next_value_seed(OptSeed(
                                BoundedCopyVecSeed::<f32>::new(self.state, self.tl_ctx),
                            ))?;
                        }
                        "curve" => {
                            let c: Option<RawCurve> = map.next_value()?;
                            if let Some(ref raw) = c {
                                let bytes = raw.heap_bytes();
                                if bytes > 0 {
                                    self.state.charge_bytes(bytes, self.tl_ctx)?;
                                }
                            }
                            curve = c;
                        }
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(DeformKey {
                    time,
                    offset,
                    vertices,
                    curve,
                })
            }
        }

        deserializer.deserialize_map(KeyVisitor {
            state: self.state,
            tl_ctx: self.tl_ctx,
        })
    }
}

struct DeformKeysSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    tl_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for DeformKeysSeed<'_> {
    type Value = Vec<DeformKey>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            tl_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for SeqVisitor<'_> {
            type Value = Vec<DeformKey>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of deform keyframes")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(k) = seq.next_element_seed(DeformKeySeed {
                    state: self.state,
                    timeline_count: self.timeline_count,
                    anim_ctx: self.anim_ctx,
                    tl_ctx: self.tl_ctx,
                    next_frame_index: out.len() + 1,
                })? {
                    out.push(k);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_seq(SeqVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            tl_ctx: self.tl_ctx,
        })
    }
}

/// Streams a `DrawOrderKey` with budgeted `offsets: Option<Vec<DrawOrderOffset>>`.
struct DrawOrderKeySeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: Option<&'a mut usize>,
    anim_ctx: &'a str,
    tl_ctx: &'a str,
    frame_size: usize,
    next_frame_index: usize,
}

impl<'de> DeserializeSeed<'de> for DrawOrderKeySeed<'_> {
    type Value = DrawOrderKey;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if self.next_frame_index == 1
            && let Some(tl_count) = self.timeline_count
        {
            let max_tl = self.state.limits().max_timelines_per_animation;
            *tl_count += 1;
            self.state.check_count(
                "max_timelines_per_animation",
                *tl_count,
                max_tl,
                self.anim_ctx,
            )?;
        }
        let max_frames = self.state.limits().max_frames_per_timeline;
        self.state.check_count(
            "max_frames_per_timeline",
            self.next_frame_index,
            max_frames,
            self.tl_ctx,
        )?;
        self.state.charge_bytes(self.frame_size, self.tl_ctx)?;

        struct KeyVisitor<'a> {
            state: &'a mut JsonBudget,
            tl_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for KeyVisitor<'_> {
            type Value = DrawOrderKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine drawOrder keyframe object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut time = 0.0f32;
                let mut offsets: Option<Vec<DrawOrderOffset>> = None;
                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    match field.as_ref() {
                        "time" => time = map.next_value()?,
                        "offsets" => {
                            offsets = map.next_value_seed(OptSeed(
                                super::bounded::BoundedRecordVecSeed::<
                                    DrawOrderOffset,
                                    DrawOrderOffset,
                                >::new(
                                    self.state, self.tl_ctx, None, charge_draw_order_offset
                                ),
                            ))?;
                        }
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(DrawOrderKey { time, offsets })
            }
        }

        deserializer.deserialize_map(KeyVisitor {
            state: self.state,
            tl_ctx: self.tl_ctx,
        })
    }
}

struct DrawOrderKeysSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: Option<&'a mut usize>,
    anim_ctx: &'a str,
    tl_ctx: &'a str,
    frame_size: usize,
}

impl<'de> DeserializeSeed<'de> for DrawOrderKeysSeed<'_> {
    type Value = Vec<DrawOrderKey>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: Option<&'a mut usize>,
            anim_ctx: &'a str,
            tl_ctx: &'a str,
            frame_size: usize,
        }

        impl<'de> Visitor<'de> for SeqVisitor<'_> {
            type Value = Vec<DrawOrderKey>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of drawOrder keyframes")
            }

            fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(k) = seq.next_element_seed(DrawOrderKeySeed {
                    state: self.state,
                    timeline_count: self.timeline_count.as_deref_mut(),
                    anim_ctx: self.anim_ctx,
                    tl_ctx: self.tl_ctx,
                    frame_size: self.frame_size,
                    next_frame_index: out.len() + 1,
                })? {
                    out.push(k);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_seq(SeqVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            tl_ctx: self.tl_ctx,
            frame_size: self.frame_size,
        })
    }
}

/// Rejects non-empty / non-null unsupported slot or bone timeline values in O(1) memory while
/// silently skipping `null` or `[]` to preserve Spine 4.3 JSON semantics.
struct UnsupportedTimelineSeed<'a> {
    state: &'a mut JsonBudget,
    message: String,
}

impl<'de> DeserializeSeed<'de> for UnsupportedTimelineSeed<'_> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct EmptyOrErrVisitor<'a> {
            state: &'a mut JsonBudget,
            message: String,
        }

        impl<'de> Visitor<'de> for EmptyOrErrVisitor<'_> {
            type Value = ();

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("null or an empty array")
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(())
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(())
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                if seq.next_element::<IgnoredAny>()?.is_some() {
                    return Err(self.state.fail(Error::JsonParse {
                        message: self.message,
                    }));
                }
                Ok(())
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: self.message,
                }))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: self.message,
                }))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: self.message,
                }))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: self.message,
                }))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: self.message,
                }))
            }

            fn visit_map<A: MapAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
                Err(self.state.fail(Error::JsonParse {
                    message: self.message,
                }))
            }
        }

        deserializer.deserialize_any(EmptyOrErrVisitor {
            state: self.state,
            message: self.message,
        })
    }
}

/// Validates `"color"` on an animation object: `null` -> `None`, string -> `Some(s)`, anything
/// else -> `Error::JsonParse`.
struct AnimationColorSeed<'a> {
    state: &'a mut JsonBudget,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for AnimationColorSeed<'_> {
    type Value = Option<String>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ColorVisitor<'a> {
            state: &'a mut JsonBudget,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for ColorVisitor<'_> {
            type Value = Option<String>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a hex color string or null")
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                self.state.charge_str(v, self.anim_ctx)?;
                Ok(Some(v.to_owned()))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: format!("{}: color must be a hex string", self.anim_ctx),
                }))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: format!("{}: color must be a hex string", self.anim_ctx),
                }))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: format!("{}: color must be a hex string", self.anim_ctx),
                }))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Err(self.state.fail(Error::JsonParse {
                    message: format!("{}: color must be a hex string", self.anim_ctx),
                }))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
                Err(self.state.fail(Error::JsonParse {
                    message: format!("{}: color must be a hex string", self.anim_ctx),
                }))
            }

            fn visit_map<A: MapAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
                Err(self.state.fail(Error::JsonParse {
                    message: format!("{}: color must be a hex string", self.anim_ctx),
                }))
            }
        }

        deserializer.deserialize_any(ColorVisitor {
            state: self.state,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct SlotTimelinesForSlotSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    slot_name: &'a str,
}

impl<'de> DeserializeSeed<'de> for SlotTimelinesForSlotSeed<'_> {
    type Value = IndexMap<String, RawSlotTimeline>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            slot_name: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, RawSlotTimeline>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of slot timeline names to keyframe arrays")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(tl_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx = format!("{}.slots.{}.{tl_name}", self.anim_ctx, self.slot_name);
                    let raw = match tl_name.as_str() {
                        "attachment" => map
                            .next_value_seed(OptSeed(TimelineKeysSeed::<
                                AttachmentKey,
                                AttachmentFrame,
                            >::new(
                                self.state,
                                self.timeline_count,
                                self.anim_ctx,
                                &tl_ctx,
                                charge_attachment_key,
                            )))?
                            .filter(|v| !v.is_empty())
                            .map(RawSlotTimeline::Attachment),
                        "rgba" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<ColorKey, ColorFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_color_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawSlotTimeline::Rgba),
                        "rgb" => map
                            .next_value_seed(OptSeed(TimelineKeysSeed::<ColorKey, RgbFrame>::new(
                                self.state,
                                self.timeline_count,
                                self.anim_ctx,
                                &tl_ctx,
                                charge_color_key,
                            )))?
                            .filter(|v| !v.is_empty())
                            .map(RawSlotTimeline::Rgb),
                        "alpha" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<AlphaKey, AlphaFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_alpha_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawSlotTimeline::Alpha),
                        "rgba2" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<TwoColorKey, Rgba2Frame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_two_color_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawSlotTimeline::Rgba2),
                        "rgb2" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<TwoColorKey, Rgb2Frame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_two_color_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawSlotTimeline::Rgb2),
                        other => {
                            map.next_value_seed(UnsupportedTimelineSeed {
                                state: self.state,
                                message: format!("{tl_ctx}: unsupported slot timeline '{other}'"),
                            })?;
                            None
                        }
                    };
                    if let Some(tl) = raw {
                        out.insert(tl_name, tl);
                    } else {
                        out.shift_remove(&tl_name);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            slot_name: self.slot_name,
        })
    }
}

struct SlotsSectionSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for SlotsSectionSeed<'_> {
    type Value = RawSlotMap;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = RawSlotMap;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of slot names to slot timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(slot_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let tls = map.next_value_seed(SlotTimelinesForSlotSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        slot_name: &slot_name,
                    })?;
                    out.insert(slot_name, tls);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct BoneTimelinesForBoneSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    bone_name: &'a str,
}

impl<'de> DeserializeSeed<'de> for BoneTimelinesForBoneSeed<'_> {
    type Value = IndexMap<String, RawBoneTimeline>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            bone_name: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, RawBoneTimeline>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of bone timeline names to keyframe arrays")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(tl_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx = format!("{}.bones.{}.{tl_name}", self.anim_ctx, self.bone_name);
                    macro_rules! read_tl {
                        ($key:ty, $frame:ty, $variant:ident, $extra:expr) => {
                            map.next_value_seed(OptSeed(TimelineKeysSeed::<$key, $frame>::new(
                                self.state,
                                self.timeline_count,
                                self.anim_ctx,
                                &tl_ctx,
                                $extra,
                            )))?
                            .filter(|v| !v.is_empty())
                            .map(RawBoneTimeline::$variant)
                        };
                    }
                    let raw = match tl_name.as_str() {
                        "rotate" => read_tl!(FloatKey, RotateFrame, Rotate, charge_float_key),
                        "translate" => read_tl!(Vec2Key, Vec2Frame, Translate, charge_vec2_key),
                        "translatex" => {
                            read_tl!(FloatKey, FloatFrame, TranslateX, charge_float_key)
                        }
                        "translatey" => {
                            read_tl!(FloatKey, FloatFrame, TranslateY, charge_float_key)
                        }
                        "scale" => read_tl!(Vec2Key, Vec2Frame, Scale, charge_vec2_key),
                        "scalex" => read_tl!(FloatKey, FloatFrame, ScaleX, charge_float_key),
                        "scaley" => read_tl!(FloatKey, FloatFrame, ScaleY, charge_float_key),
                        "shear" => read_tl!(Vec2Key, Vec2Frame, Shear, charge_vec2_key),
                        "shearx" => read_tl!(FloatKey, FloatFrame, ShearX, charge_float_key),
                        "sheary" => read_tl!(FloatKey, FloatFrame, ShearY, charge_float_key),
                        "inherit" => {
                            read_tl!(InheritKey, InheritFrame, Inherit, charge_inherit_key)
                        }
                        other => {
                            map.next_value_seed(UnsupportedTimelineSeed {
                                state: self.state,
                                message: format!("{tl_ctx}: unsupported bone timeline '{other}'"),
                            })?;
                            None
                        }
                    };
                    if let Some(tl) = raw {
                        out.insert(tl_name, tl);
                    } else {
                        out.shift_remove(&tl_name);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            bone_name: self.bone_name,
        })
    }
}

struct BonesSectionSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for BonesSectionSeed<'_> {
    type Value = RawBoneMap;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = RawBoneMap;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of bone names to bone timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(bone_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let tls = map.next_value_seed(BoneTimelinesForBoneSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        bone_name: &bone_name,
                    })?;
                    out.insert(bone_name, tls);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct NamedConstraintKeysMapSeed<'a, Key, ChargeT> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    section: &'static str,
    extra_charge: fn(&Key, &mut JsonBudget, &str) -> Result<(), Error>,
    _marker: PhantomData<fn() -> (Key, ChargeT)>,
}

impl<'de, Key: DeserializeOwned, ChargeT> DeserializeSeed<'de>
    for NamedConstraintKeysMapSeed<'_, Key, ChargeT>
{
    type Value = IndexMap<String, Vec<Key>>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a, Key, ChargeT> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            section: &'static str,
            extra_charge: fn(&Key, &mut JsonBudget, &str) -> Result<(), Error>,
            _marker: PhantomData<fn() -> (Key, ChargeT)>,
        }

        impl<'de, Key: DeserializeOwned, ChargeT> Visitor<'de> for MapVisitor<'_, Key, ChargeT> {
            type Value = IndexMap<String, Vec<Key>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of constraint names to keyframe arrays")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx = format!("{}.{}.{name}", self.anim_ctx, self.section);
                    if let Some(keys) = map
                        .next_value_seed(OptSeed(TimelineKeysSeed::<Key, ChargeT>::new(
                            self.state,
                            self.timeline_count,
                            self.anim_ctx,
                            &tl_ctx,
                            self.extra_charge,
                        )))?
                        .filter(|v| !v.is_empty())
                    {
                        out.insert(name, keys);
                    } else {
                        out.shift_remove(&name);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor::<Key, ChargeT> {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            section: self.section,
            extra_charge: self.extra_charge,
            _marker: PhantomData,
        })
    }
}

struct PathConstraintTimelinesSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    constraint_name: &'a str,
}

impl<'de> DeserializeSeed<'de> for PathConstraintTimelinesSeed<'_> {
    type Value = IndexMap<String, RawPathTimeline>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            constraint_name: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, RawPathTimeline>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of path constraint timeline names to keyframe arrays")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(tl_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx =
                        format!("{}.path.{}.{tl_name}", self.anim_ctx, self.constraint_name);
                    let raw = match tl_name.as_str() {
                        "position" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<FloatKey, FloatFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_float_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawPathTimeline::Position),
                        "spacing" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<FloatKey, FloatFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_float_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawPathTimeline::Spacing),
                        "mix" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<PathMixKey, PathMixFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_path_mix_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawPathTimeline::Mix),
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                            None
                        }
                    };
                    if let Some(tl) = raw {
                        out.insert(tl_name, tl);
                    } else {
                        out.shift_remove(&tl_name);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            constraint_name: self.constraint_name,
        })
    }
}

struct PathSectionSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for PathSectionSeed<'_> {
    type Value = IndexMap<String, IndexMap<String, RawPathTimeline>>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, IndexMap<String, RawPathTimeline>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of path constraint names to timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let tls = map.next_value_seed(PathConstraintTimelinesSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        constraint_name: &name,
                    })?;
                    out.insert(name, tls);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct PhysicsConstraintTimelinesSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    constraint_name: &'a str,
}

impl<'de> DeserializeSeed<'de> for PhysicsConstraintTimelinesSeed<'_> {
    type Value = IndexMap<String, RawPhysicsTimeline>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            constraint_name: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, RawPhysicsTimeline>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of physics constraint timeline names to keyframe arrays")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(tl_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx = format!(
                        "{}.physics.{}.{tl_name}",
                        self.anim_ctx, self.constraint_name
                    );
                    macro_rules! read_phys {
                        ($variant:ident) => {
                            map.next_value_seed(OptSeed(
                                TimelineKeysSeed::<FloatKey, FloatFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_float_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawPhysicsTimeline::$variant)
                        };
                    }
                    let raw = match tl_name.as_str() {
                        "inertia" => read_phys!(Inertia),
                        "strength" => read_phys!(Strength),
                        "damping" => read_phys!(Damping),
                        "mass" => read_phys!(Mass),
                        "wind" => read_phys!(Wind),
                        "gravity" => read_phys!(Gravity),
                        "mix" => read_phys!(Mix),
                        "reset" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<PhysicsResetKey, f32>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    no_extra_charge,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawPhysicsTimeline::Reset),
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                            None
                        }
                    };
                    if let Some(tl) = raw {
                        out.insert(tl_name, tl);
                    } else {
                        out.shift_remove(&tl_name);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            constraint_name: self.constraint_name,
        })
    }
}

struct PhysicsSectionSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for PhysicsSectionSeed<'_> {
    type Value = IndexMap<String, IndexMap<String, RawPhysicsTimeline>>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, IndexMap<String, RawPhysicsTimeline>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of physics constraint names to timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let tls = map.next_value_seed(PhysicsConstraintTimelinesSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        constraint_name: &name,
                    })?;
                    out.insert(name, tls);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct SliderConstraintTimelinesSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    constraint_name: &'a str,
}

impl<'de> DeserializeSeed<'de> for SliderConstraintTimelinesSeed<'_> {
    type Value = IndexMap<String, RawSliderTimeline>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            constraint_name: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, RawSliderTimeline>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of slider constraint timeline names to keyframe arrays")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(tl_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx = format!(
                        "{}.slider.{}.{tl_name}",
                        self.anim_ctx, self.constraint_name
                    );
                    let raw = match tl_name.as_str() {
                        "time" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<FloatKey, FloatFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_float_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawSliderTimeline::Time),
                        "mix" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<FloatKey, FloatFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_float_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawSliderTimeline::Mix),
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                            None
                        }
                    };
                    if let Some(tl) = raw {
                        out.insert(tl_name, tl);
                    } else {
                        out.shift_remove(&tl_name);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            constraint_name: self.constraint_name,
        })
    }
}

struct SliderSectionSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for SliderSectionSeed<'_> {
    type Value = IndexMap<String, IndexMap<String, RawSliderTimeline>>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, IndexMap<String, RawSliderTimeline>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of slider constraint names to timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let tls = map.next_value_seed(SliderConstraintTimelinesSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        constraint_name: &name,
                    })?;
                    out.insert(name, tls);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct AttachmentTimelinesForAttSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    prefix: &'a str,
}

impl<'de> DeserializeSeed<'de> for AttachmentTimelinesForAttSeed<'_> {
    type Value = IndexMap<String, RawAttachmentTimeline>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            prefix: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, RawAttachmentTimeline>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of attachment timeline names to keyframe arrays")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(tl_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx = format!("{}.{tl_name}", self.prefix);
                    let raw = match tl_name.as_str() {
                        "deform" => map
                            .next_value_seed(OptSeed(DeformKeysSeed {
                                state: self.state,
                                timeline_count: self.timeline_count,
                                anim_ctx: self.anim_ctx,
                                tl_ctx: &tl_ctx,
                            }))?
                            .filter(|v| !v.is_empty())
                            .map(RawAttachmentTimeline::Deform),
                        "sequence" => map
                            .next_value_seed(OptSeed(
                                TimelineKeysSeed::<SequenceKey, SequenceFrame>::new(
                                    self.state,
                                    self.timeline_count,
                                    self.anim_ctx,
                                    &tl_ctx,
                                    charge_sequence_key,
                                ),
                            ))?
                            .filter(|v| !v.is_empty())
                            .map(RawAttachmentTimeline::Sequence),
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                            None
                        }
                    };
                    if let Some(tl) = raw {
                        out.insert(tl_name, tl);
                    } else {
                        out.shift_remove(&tl_name);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            prefix: self.prefix,
        })
    }
}

struct AttachmentTimelinesForSlotSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    prefix: &'a str,
}

impl<'de> DeserializeSeed<'de> for AttachmentTimelinesForSlotSeed<'_> {
    type Value = IndexMap<String, IndexMap<String, RawAttachmentTimeline>>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            prefix: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, IndexMap<String, RawAttachmentTimeline>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of attachment names to timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(att_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let prefix = format!("{}.{att_name}", self.prefix);
                    let tls = map.next_value_seed(AttachmentTimelinesForAttSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        prefix: &prefix,
                    })?;
                    out.insert(att_name, tls);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            prefix: self.prefix,
        })
    }
}

struct AttachmentTimelinesForSkinSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    prefix: &'a str,
}

impl<'de> DeserializeSeed<'de> for AttachmentTimelinesForSkinSeed<'_> {
    type Value = IndexMap<String, IndexMap<String, IndexMap<String, RawAttachmentTimeline>>>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
            prefix: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value =
                IndexMap<String, IndexMap<String, IndexMap<String, RawAttachmentTimeline>>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of slot names to attachment timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(slot_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let prefix = format!("{}.{slot_name}", self.prefix);
                    let atts = map.next_value_seed(AttachmentTimelinesForSlotSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        prefix: &prefix,
                    })?;
                    out.insert(slot_name, atts);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
            prefix: self.prefix,
        })
    }
}

struct AttachmentsSectionSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for AttachmentsSectionSeed<'_> {
    type Value = RawAttachmentMap;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = RawAttachmentMap;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of skin names to attachment timelines")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(skin_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_bytes(std::mem::size_of::<IndexMap<String, ()>>(), self.anim_ctx)?;
                    let prefix = format!("{}.attachments.{skin_name}", self.anim_ctx);
                    let slots = map.next_value_seed(AttachmentTimelinesForSkinSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        prefix: &prefix,
                    })?;
                    out.insert(skin_name, slots);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct DrawOrderFolderDefSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
    tl_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for DrawOrderFolderDefSeed<'_> {
    type Value = DrawOrderFolderDef;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        let max_tl = self.state.limits().max_timelines_per_animation;
        *self.timeline_count += 1;
        self.state.check_count(
            "max_timelines_per_animation",
            *self.timeline_count,
            max_tl,
            self.anim_ctx,
        )?;
        self.state
            .charge_bytes(std::mem::size_of::<DrawOrderFolderDef>(), self.tl_ctx)?;

        struct FolderVisitor<'a> {
            state: &'a mut JsonBudget,
            anim_ctx: &'a str,
            tl_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for FolderVisitor<'_> {
            type Value = DrawOrderFolderDef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine drawOrderFolder object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut slots = Vec::new();
                let mut keys = Vec::new();
                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    match field.as_ref() {
                        "slots" => {
                            slots = map
                                .next_value_seed(OptSeed(BoundedStringVecSeed::<usize>::new(
                                    self.state,
                                    self.tl_ctx,
                                )))?
                                .unwrap_or_default();
                        }
                        "keys" => {
                            keys = map
                                .next_value_seed(OptSeed(DrawOrderKeysSeed {
                                    state: self.state,
                                    timeline_count: None,
                                    anim_ctx: self.anim_ctx,
                                    tl_ctx: self.tl_ctx,
                                    frame_size: std::mem::size_of::<DrawOrderFolderFrame>(),
                                }))?
                                .unwrap_or_default();
                        }
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(DrawOrderFolderDef { slots, keys })
            }
        }

        deserializer.deserialize_map(FolderVisitor {
            state: self.state,
            anim_ctx: self.anim_ctx,
            tl_ctx: self.tl_ctx,
        })
    }
}

struct DrawOrderFolderSectionSeed<'a> {
    state: &'a mut JsonBudget,
    timeline_count: &'a mut usize,
    anim_ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for DrawOrderFolderSectionSeed<'_> {
    type Value = IndexMap<String, DrawOrderFolderDef>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
            timeline_count: &'a mut usize,
            anim_ctx: &'a str,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, DrawOrderFolderDef>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of drawOrderFolder names to folder objects")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = IndexMap::new();
                while let Some(folder_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.anim_ctx,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    let tl_ctx = format!("{}.drawOrderFolder.{folder_name}", self.anim_ctx);
                    let def = map.next_value_seed(DrawOrderFolderDefSeed {
                        state: self.state,
                        timeline_count: self.timeline_count,
                        anim_ctx: self.anim_ctx,
                        tl_ctx: &tl_ctx,
                    })?;
                    out.insert(folder_name, def);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor {
            state: self.state,
            timeline_count: self.timeline_count,
            anim_ctx: self.anim_ctx,
        })
    }
}

struct RawAnimationDefSeed<'a> {
    state: &'a mut JsonBudget,
    anim_name: &'a str,
}

impl<'de> DeserializeSeed<'de> for RawAnimationDefSeed<'_> {
    type Value = RawAnimationDef;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct AnimVisitor<'a> {
            state: &'a mut JsonBudget,
            anim_ctx: String,
        }

        impl<'de> Visitor<'de> for AnimVisitor<'_> {
            type Value = RawAnimationDef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine animation JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut def = RawAnimationDef::default();
                let mut timeline_count = 0usize;
                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    match field.as_ref() {
                        "color" => {
                            def.color = map.next_value_seed(AnimationColorSeed {
                                state: self.state,
                                anim_ctx: &self.anim_ctx,
                            })?;
                        }
                        "slots" => {
                            def.slots = map
                                .next_value_seed(OptSeed(SlotsSectionSeed {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                }))?
                                .unwrap_or_default();
                        }
                        "bones" => {
                            def.bones = map
                                .next_value_seed(OptSeed(BonesSectionSeed {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                }))?
                                .unwrap_or_default();
                        }
                        "ik" => {
                            def.ik = map
                                .next_value_seed(OptSeed(NamedConstraintKeysMapSeed::<
                                    IkTimelineKey,
                                    IkFrame,
                                > {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                    section: "ik",
                                    extra_charge: charge_ik_key,
                                    _marker: PhantomData,
                                }))?
                                .unwrap_or_default();
                        }
                        "transform" => {
                            def.transform = map
                                .next_value_seed(OptSeed(NamedConstraintKeysMapSeed::<
                                    TransformTimelineKey,
                                    TransformFrame,
                                > {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                    section: "transform",
                                    extra_charge: charge_transform_key,
                                    _marker: PhantomData,
                                }))?
                                .unwrap_or_default();
                        }
                        "path" => {
                            def.path = map
                                .next_value_seed(OptSeed(PathSectionSeed {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                }))?
                                .unwrap_or_default();
                        }
                        "physics" => {
                            def.physics = map
                                .next_value_seed(OptSeed(PhysicsSectionSeed {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                }))?
                                .unwrap_or_default();
                        }
                        "slider" => {
                            def.slider = map
                                .next_value_seed(OptSeed(SliderSectionSeed {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                }))?
                                .unwrap_or_default();
                        }
                        "attachments" => {
                            def.attachments = map
                                .next_value_seed(OptSeed(AttachmentsSectionSeed {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                }))?
                                .unwrap_or_default();
                        }
                        "drawOrder" => {
                            let tl_ctx = format!("{}.drawOrder", self.anim_ctx);
                            def.draw_order = map
                                .next_value_seed(OptSeed(DrawOrderKeysSeed {
                                    state: self.state,
                                    timeline_count: Some(&mut timeline_count),
                                    anim_ctx: &self.anim_ctx,
                                    tl_ctx: &tl_ctx,
                                    frame_size: std::mem::size_of::<DrawOrderFrame>(),
                                }))?
                                .unwrap_or_default();
                        }
                        "drawOrderFolder" => {
                            def.draw_order_folder = map
                                .next_value_seed(OptSeed(DrawOrderFolderSectionSeed {
                                    state: self.state,
                                    timeline_count: &mut timeline_count,
                                    anim_ctx: &self.anim_ctx,
                                }))?
                                .unwrap_or_default();
                        }
                        "events" => {
                            let tl_ctx = format!("{}.events", self.anim_ctx);
                            def.events = map
                                .next_value_seed(OptSeed(
                                    TimelineKeysSeed::<EventKey, Event>::new(
                                        self.state,
                                        &mut timeline_count,
                                        &self.anim_ctx,
                                        &tl_ctx,
                                        charge_event_key,
                                    ),
                                ))?
                                .unwrap_or_default();
                        }
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(def)
            }
        }

        deserializer.deserialize_map(AnimVisitor {
            state: self.state,
            anim_ctx: format!("animation '{}'", self.anim_name),
        })
    }
}

pub(crate) struct AnimationsMapSeed<'a> {
    pub(crate) state: &'a mut JsonBudget,
}

impl<'de> DeserializeSeed<'de> for AnimationsMapSeed<'_> {
    type Value = IndexMap<String, RawAnimationDef>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a>(&'a mut JsonBudget);

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, RawAnimationDef>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of animation names to animation objects")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let max_anims = self.0.limits().max_animations;
                let mut out = IndexMap::new();
                let mut anims_seen = 0usize;
                while let Some(anim_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.0,
                    context: "json animations",
                    next_index: anims_seen + 1,
                    count_limit: Some(CountLimit {
                        limit: "max_animations",
                        max: max_anims,
                    }),
                })? {
                    anims_seen += 1;
                    self.0
                        .charge_elements::<Animation, A::Error>(1, "json animations")?;
                    let anim = map.next_value_seed(RawAnimationDefSeed {
                        state: self.0,
                        anim_name: &anim_name,
                    })?;
                    out.insert(anim_name, anim);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor(self.state))
    }
}

// ---------------------------------------------------------------------------
// Conversion from typed RawAnimationDef into compiled Animation
// ---------------------------------------------------------------------------

fn build_float_frames(
    keys: Vec<FloatKey>,
    default_value: f32,
    scale: f32,
    context: &str,
) -> Result<Vec<FloatFrame>, Error> {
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

fn build_vec2_frames(
    keys: Vec<Vec2Key>,
    default_value: f32,
    scale: f32,
    context: &str,
) -> Result<Vec<Vec2Frame>, Error> {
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
    let mut iter = offsets.iter();
    crate::codec::build_draw_order_permutation(
        slot_count,
        offsets.len(),
        || {
            let off = iter.next().expect("exact change count");
            let skeleton_slot = *slot_index.get(&off.slot).ok_or_else(|| Error::JsonParse {
                message: format!("{context}: drawOrder slot '{}' not found", off.slot),
            })?;
            let index = match folder_slots {
                None => skeleton_slot,
                Some(folder) => {
                    folder
                        .iter()
                        .position(|&s| s == skeleton_slot)
                        .ok_or_else(|| Error::JsonParse {
                            message: format!(
                                "{context}: slot '{}' not in drawOrder folder",
                                off.slot
                            ),
                        })?
                }
            };
            Ok((index, off.offset))
        },
        |message| Error::JsonParse { message },
        context,
    )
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

#[expect(
    clippy::too_many_arguments,
    reason = "parses a Spine 4.3 animation directly into unified Vec<Timeline> in upstream section order"
)]
pub(crate) fn parse_animation(
    anim_name: String,
    def: RawAnimationDef,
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
    let mut timelines: Vec<Timeline> = Vec::new();
    let mut affected_bones: Vec<usize> = Vec::new();
    let mut duration: f32 = 0.0;

    let color = match def.color {
        Some(s) => parse_hex_color_rgba(&s, &format!("animation '{anim_name}' color"))?,
        None => Animation::DEFAULT_COLOR,
    };

    // 1. Slot timelines.
    for (slot_name, tl_map) in def.slots {
        let slot_idx = *slot_index.get(&slot_name).ok_or_else(|| Error::JsonParse {
            message: format!("animation '{anim_name}': unknown slot '{slot_name}'"),
        })?;
        for (tl_name, raw) in tl_map {
            let ctx = format!("animation '{anim_name}'.slots.{slot_name}.{tl_name}");
            match raw {
                RawSlotTimeline::Attachment(keys) => {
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
                RawSlotTimeline::Rgba(keys) => {
                    let mut frames = Vec::with_capacity(keys.len());
                    for (k, has_next) in timeline_keys_with_next(keys) {
                        let color = parse_hex_color_rgba(&k.color, &ctx)?;
                        let curve =
                            parse_curve_n(k.curve.as_ref(), has_next, [1.0, 1.0, 1.0, 1.0], &ctx)?;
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
                RawSlotTimeline::Rgb(keys) => {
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
                RawSlotTimeline::Alpha(keys) => {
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
                RawSlotTimeline::Rgba2(keys) => {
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
                RawSlotTimeline::Rgb2(keys) => {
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
            }
        }
    }

    // 2. Bone timelines (records every bone group header in `affected_bones`, even if empty).
    affected_bones.reserve(def.bones.len());
    for (bone_name, tl_map) in def.bones {
        let bone_idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
            message: format!("animation '{anim_name}': unknown bone '{bone_name}'"),
        })?;
        affected_bones.push(bone_idx);
        for (tl_name, raw) in tl_map {
            let ctx = format!("animation '{anim_name}'.bones.{bone_name}.{tl_name}");
            let bone_tl = match raw {
                RawBoneTimeline::Rotate(keys) => {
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
                RawBoneTimeline::Translate(keys) => {
                    let frames = build_vec2_frames(keys, 0.0, scale, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::Translate(TranslateTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::TranslateX(keys) => {
                    let frames = build_float_frames(keys, 0.0, scale, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::TranslateX(TranslateXTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::TranslateY(keys) => {
                    let frames = build_float_frames(keys, 0.0, scale, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::TranslateY(TranslateYTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::Scale(keys) => {
                    let frames = build_vec2_frames(keys, 1.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::Scale(ScaleTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::ScaleX(keys) => {
                    let frames = build_float_frames(keys, 1.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ScaleX(ScaleXTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::ScaleY(keys) => {
                    let frames = build_float_frames(keys, 1.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ScaleY(ScaleYTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::Shear(keys) => {
                    let frames = build_vec2_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::Shear(ShearTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::ShearX(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ShearX(ShearXTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::ShearY(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    BoneTimeline::ShearY(ShearYTimeline {
                        bone_index: bone_idx,
                        frames,
                    })
                }
                RawBoneTimeline::Inherit(keys) => {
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
            };
            timelines.push(Timeline::Bone(bone_tl));
        }
    }

    // 3. IK constraint timelines.
    for (constraint_name, keys) in def.ik {
        let ctx = format!("animation '{anim_name}'.ik.{constraint_name}");
        let constraint_index =
            *constraints
                .ik_index
                .get(&constraint_name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!("{ctx}: unknown IK constraint '{constraint_name}'"),
                })?;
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

    // 4. Transform constraint timelines.
    for (constraint_name, keys) in def.transform {
        let ctx = format!("animation '{anim_name}'.transform.{constraint_name}");
        let constraint_index = *constraints
            .transform_index
            .get(&constraint_name)
            .ok_or_else(|| Error::JsonParse {
                message: format!("{ctx}: unknown transform constraint '{constraint_name}'"),
            })?;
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

    // 5. Path constraint timelines.
    for (constraint_name, tl_map) in def.path {
        let constraint_index = *constraints
            .path_index
            .get(&constraint_name)
            .ok_or_else(|| Error::JsonParse {
                message: format!(
                    "animation '{anim_name}': unknown path constraint '{constraint_name}'"
                ),
            })?;
        let path_data = &constraints.path_constraints[constraint_index];
        for (tl_name, raw) in tl_map {
            let ctx = format!("animation '{anim_name}'.path.{constraint_name}.{tl_name}");
            match raw {
                RawPathTimeline::Position(keys) => {
                    let s = if path_data.position_mode == PositionMode::Fixed {
                        scale
                    } else {
                        1.0
                    };
                    let frames = build_float_frames(keys, 0.0, s, &ctx)?;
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
                RawPathTimeline::Spacing(keys) => {
                    let s = if matches!(
                        path_data.spacing_mode,
                        SpacingMode::Length | SpacingMode::Fixed
                    ) {
                        scale
                    } else {
                        1.0
                    };
                    let frames = build_float_frames(keys, 0.0, s, &ctx)?;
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
                RawPathTimeline::Mix(keys) => {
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
            }
        }
    }

    // 6. Physics constraint timelines.
    for (constraint_name, tl_map) in def.physics {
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
        for (tl_name, raw) in tl_map {
            let ctx = format!("animation '{anim_name}'.physics.{constraint_name}.{tl_name}");
            match raw {
                RawPhysicsTimeline::Reset(keys) => {
                    let frames: Vec<f32> = keys.into_iter().map(|k| k.time).collect();
                    if let Some(&last) = frames.last() {
                        duration = duration.max(last);
                    }
                    timelines.push(Timeline::PhysicsReset(PhysicsConstraintResetTimeline {
                        constraint_index,
                        frames,
                    }));
                }
                RawPhysicsTimeline::Inertia(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PhysicsConstraint(
                        PhysicsConstraintTimeline::Inertia(PhysicsConstraintFloatTimeline {
                            constraint_index,
                            frames,
                        }),
                    ));
                }
                RawPhysicsTimeline::Strength(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PhysicsConstraint(
                        PhysicsConstraintTimeline::Strength(PhysicsConstraintFloatTimeline {
                            constraint_index,
                            frames,
                        }),
                    ));
                }
                RawPhysicsTimeline::Damping(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PhysicsConstraint(
                        PhysicsConstraintTimeline::Damping(PhysicsConstraintFloatTimeline {
                            constraint_index,
                            frames,
                        }),
                    ));
                }
                RawPhysicsTimeline::Mass(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PhysicsConstraint(
                        PhysicsConstraintTimeline::Mass(PhysicsConstraintFloatTimeline {
                            constraint_index,
                            frames,
                        }),
                    ));
                }
                RawPhysicsTimeline::Wind(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PhysicsConstraint(
                        PhysicsConstraintTimeline::Wind(PhysicsConstraintFloatTimeline {
                            constraint_index,
                            frames,
                        }),
                    ));
                }
                RawPhysicsTimeline::Gravity(keys) => {
                    let frames = build_float_frames(keys, 0.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PhysicsConstraint(
                        PhysicsConstraintTimeline::Gravity(PhysicsConstraintFloatTimeline {
                            constraint_index,
                            frames,
                        }),
                    ));
                }
                RawPhysicsTimeline::Mix(keys) => {
                    let frames = build_float_frames(keys, 1.0, 1.0, &ctx)?;
                    if let Some(last) = frames.last() {
                        duration = duration.max(last.time);
                    }
                    timelines.push(Timeline::PhysicsConstraint(PhysicsConstraintTimeline::Mix(
                        PhysicsConstraintFloatTimeline {
                            constraint_index,
                            frames,
                        },
                    )));
                }
            }
        }
    }

    // 7. Slider constraint timelines.
    for (constraint_name, tl_map) in def.slider {
        let constraint_index =
            *constraints
                .slider_index
                .get(&constraint_name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!(
                        "animation '{anim_name}': unknown slider constraint '{constraint_name}'"
                    ),
                })?;
        for (tl_name, raw) in tl_map {
            let ctx = format!("animation '{anim_name}'.slider.{constraint_name}.{tl_name}");
            // Matches SkeletonJson.cpp:1265-1267: both use defaultValue = 1.0, scale = 1.0.
            let (is_time, keys) = match raw {
                RawSliderTimeline::Time(keys) => (true, keys),
                RawSliderTimeline::Mix(keys) => (false, keys),
            };
            let frames = build_float_frames(keys, 1.0, 1.0, &ctx)?;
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

    // 8. Attachment timelines (deform & sequence).
    for (skin_name, slots_map) in def.attachments {
        let skin_idx = *skin_index.get(&skin_name).ok_or_else(|| Error::JsonParse {
            message: format!("animation '{anim_name}': unknown skin '{skin_name}' in attachments"),
        })?;
        let skin = &skins[skin_idx];
        let skin_arc: Arc<str> = Arc::clone(skin.name_arc());
        for (slot_name, atts_map) in slots_map {
            let slot_idx = *slot_index.get(&slot_name).ok_or_else(|| Error::JsonParse {
                message: format!(
                    "animation '{anim_name}': unknown slot '{slot_name}' in attachments"
                ),
            })?;
            for (att_name, tl_map) in atts_map {
                let attachment = skin.attachment(slot_idx, &att_name).ok_or_else(|| {
                    Error::JsonParse {
                        message: format!(
                            "animation '{anim_name}': attachment '{att_name}' not found in skin '{skin_name}' slot '{slot_name}'"
                        ),
                    }
                })?;
                let att_arc: Arc<str> = Arc::from(att_name.as_str());
                for (tl_name, raw) in tl_map {
                    let ctx = format!(
                        "animation '{anim_name}'.attachments.{skin_name}.{slot_name}.{att_name}.{tl_name}"
                    );
                    match raw {
                        RawAttachmentTimeline::Deform(keys) => {
                            let crate::codec::DeformSetup {
                                vertex_id,
                                deform_len,
                                setup_vertices,
                            } = crate::codec::extract_deform_setup(
                                attachment,
                                budget,
                                |message| Error::JsonParse { message },
                                &ctx,
                            )?;

                            let mut frames = Vec::with_capacity(keys.len());
                            for (k, has_next) in timeline_keys_with_next(keys) {
                                // Charge sparse-to-dense expansion delta beyond floats already
                                // charged while streaming `k.vertices`.
                                let streamed_len = k.vertices.as_ref().map_or(0, Vec::len);
                                let expansion = deform_len.saturating_sub(streamed_len);
                                if expansion > 0 {
                                    budget.charge_elements::<f32>(expansion, &ctx)?;
                                }
                                let vertices = match k.vertices {
                                    None => match &setup_vertices {
                                        Some(setup) => setup.to_vec(),
                                        None => vec![0.0; deform_len],
                                    },
                                    Some(delta) => {
                                        let end =
                                            k.offset.checked_add(delta.len()).ok_or_else(|| {
                                                Error::JsonParse {
                                                    message: format!(
                                                        "{ctx}: deform offset overflow"
                                                    ),
                                                }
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
                                            for (dst, &s) in deform.iter_mut().zip(setup.iter()) {
                                                *dst += s;
                                            }
                                        }
                                        deform
                                    }
                                };
                                let curve = parse_curve_1(k.curve.as_ref(), has_next, 1.0, &ctx)?;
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
                        RawAttachmentTimeline::Sequence(keys) => {
                            let seq_id = attachment.sequence_id().ok_or_else(|| {
                                Error::JsonParse {
                                    message: format!(
                                        "{ctx}: sequence timeline targets attachment without sequence"
                                    ),
                                }
                            })?;
                            let mut frames = Vec::with_capacity(keys.len());
                            let mut last_delay = 0.0f32;
                            for k in keys {
                                let delay = k.delay.unwrap_or(last_delay);
                                last_delay = delay;
                                let mode =
                                    parse_sequence_mode(k.mode.as_deref().unwrap_or("hold"), &ctx)?;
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
                    }
                }
            }
        }
    }

    // 9. Draw order timeline.
    if !def.draw_order.is_empty() {
        let ctx = format!("animation '{anim_name}'.drawOrder");
        let mut frames = Vec::with_capacity(def.draw_order.len());
        for k in def.draw_order {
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

    // 10. Draw order folder timelines.
    for (folder_name, folder_def) in def.draw_order_folder {
        let ctx = format!("animation '{anim_name}'.drawOrderFolder.{folder_name}");
        let mut folder_slots = Vec::with_capacity(folder_def.slots.len());
        for s in folder_def.slots {
            let idx = *slot_index.get(&s).ok_or_else(|| Error::JsonParse {
                message: format!("{ctx}: drawOrder folder slot '{s}' not found"),
            })?;
            folder_slots.push(idx);
        }
        let mut frames = Vec::with_capacity(folder_def.keys.len());
        for k in folder_def.keys {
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

    // 11. Event timeline.
    if !def.events.is_empty() {
        let ctx = format!("animation '{anim_name}'.events");
        let mut event_list = Vec::with_capacity(def.events.len());
        for k in def.events {
            let ev_idx = *event_index.get(&k.name).ok_or_else(|| Error::JsonParse {
                message: format!("{ctx}: unknown event '{}'", k.name),
            })?;
            let data = Arc::clone(&events[ev_idx]);
            let setup = data.setup_pose();
            let mut ev = Event::new(k.time, Arc::clone(&data));
            ev.set_int(k.int_value.unwrap_or_else(|| setup.int_value()));
            ev.set_float(k.float_value.unwrap_or_else(|| setup.float_value()));
            match k.string {
                Some(s) => ev.set_string(s),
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

    Ok(Arc::new(Animation::from_timelines(
        anim_name,
        duration,
        color,
        timelines,
        affected_bones,
        Some(data_id),
    )))
}

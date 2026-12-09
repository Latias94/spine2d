use std::sync::Arc;

use crate::Skeleton;
use crate::runtime::{MixFrom, PublicAnimationApply, apply_animation_public};

use super::{Curve, Event, EventTimeline, Inherit, SkeletonDataId};

/// Matches all 32 `spine::Property` discriminants in upstream `spine-cpp/include/spine/Property.h`.
///
/// Encoded in the top 6 bits (`(kind as u64) << 58`) so single-index payloads have 32+ bits and
/// `(slot_index, id)` payloads (`Deform`, `Sequence`) have 26 bits for slot index and 32 bits for
/// local attachment/sequence IDs — completely eliminating the 16-bit overflow bug (U7).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum PropertyKind {
    Rotate = 0,
    X = 1,
    Y = 2,
    ScaleX = 3,
    ScaleY = 4,
    ShearX = 5,
    ShearY = 6,
    Inherit = 7,
    Rgb = 8,
    Alpha = 9,
    Rgb2 = 10,
    Attachment = 11,
    Deform = 12,
    Event = 13,
    DrawOrder = 14,
    IkConstraint = 15,
    TransformConstraint = 16,
    PathConstraintPosition = 17,
    PathConstraintSpacing = 18,
    PathConstraintMix = 19,
    PhysicsConstraintInertia = 20,
    PhysicsConstraintStrength = 21,
    PhysicsConstraintDamping = 22,
    PhysicsConstraintMass = 23,
    PhysicsConstraintWind = 24,
    PhysicsConstraintGravity = 25,
    PhysicsConstraintMix = 26,
    PhysicsConstraintReset = 27,
    Sequence = 28,
    SliderTime = 29,
    SliderMix = 30,
    DrawOrderFolder = 31,
}

const PROPERTY_SHIFT: u32 = 58;
const SLOT_PAYLOAD_MASK: u64 = (1u64 << 26) - 1;

#[inline]
pub const fn property_id(kind: PropertyKind, data: u32) -> u64 {
    ((kind as u64) << PROPERTY_SHIFT) | (data as u64)
}

#[inline]
pub const fn signed_property_id(kind: PropertyKind, index: i32) -> u64 {
    property_id(kind, index as u32)
}

#[inline]
pub const fn draw_order_property_id() -> u64 {
    property_id(PropertyKind::DrawOrder, 0)
}

#[inline]
pub const fn event_property_id() -> u64 {
    property_id(PropertyKind::Event, 0)
}

#[inline]
pub const fn deform_property_id(slot_index: usize, vertex_attachment_id: u32) -> u64 {
    ((PropertyKind::Deform as u64) << PROPERTY_SHIFT)
        | (((slot_index as u64) & SLOT_PAYLOAD_MASK) << 32)
        | (vertex_attachment_id as u64)
}

#[inline]
pub const fn sequence_property_id(slot_index: usize, sequence_id: u32) -> u64 {
    ((PropertyKind::Sequence as u64) << PROPERTY_SHIFT)
        | (((slot_index as u64) & SLOT_PAYLOAD_MASK) << 32)
        | (sequence_id as u64)
}

/// Zero-allocation view over the property IDs touched by a [`Timeline`].
#[derive(Copy, Clone, Debug)]
pub enum TimelinePropertyIds<'a> {
    Inline { ids: [u64; 3], len: usize },
    Slice(&'a [u64]),
}

impl<'a> TimelinePropertyIds<'a> {
    #[inline]
    pub const fn one(a: u64) -> Self {
        Self::Inline {
            ids: [a, 0, 0],
            len: 1,
        }
    }

    #[inline]
    pub const fn two(a: u64, b: u64) -> Self {
        Self::Inline {
            ids: [a, b, 0],
            len: 2,
        }
    }

    #[inline]
    pub const fn three(a: u64, b: u64, c: u64) -> Self {
        Self::Inline {
            ids: [a, b, c],
            len: 3,
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[u64] {
        match self {
            Self::Inline { ids, len } => &ids[..*len],
            Self::Slice(s) => s,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FloatFrame {
    pub time: f32,
    pub value: f32,
    pub curve: Curve,
}

#[derive(Clone, Debug)]
pub struct IkFrame {
    pub time: f32,
    pub mix: f32,
    pub softness: f32,
    pub bend_direction: i32,
    pub compress: bool,
    pub stretch: bool,
    pub curve: [Curve; 2],
}

#[derive(Clone, Debug)]
pub struct IkConstraintTimeline {
    pub constraint_index: usize,
    pub frames: Vec<IkFrame>,
}

#[derive(Clone, Debug)]
pub struct TransformFrame {
    pub time: f32,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
    pub mix_scale_x: f32,
    pub mix_scale_y: f32,
    pub mix_shear_y: f32,
    pub curve: [Curve; 6],
}

#[derive(Clone, Debug)]
pub struct TransformConstraintTimeline {
    pub constraint_index: usize,
    pub frames: Vec<TransformFrame>,
}

#[derive(Clone, Debug)]
pub struct PhysicsConstraintResetTimeline {
    /// `-1` means apply to all active constraints (upstream semantics).
    pub constraint_index: i32,
    pub frames: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct PhysicsConstraintFloatTimeline {
    /// `-1` means apply to all active constraints with the corresponding global flag set.
    pub constraint_index: i32,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub enum PhysicsConstraintTimeline {
    Inertia(PhysicsConstraintFloatTimeline),
    Strength(PhysicsConstraintFloatTimeline),
    Damping(PhysicsConstraintFloatTimeline),
    Mass(PhysicsConstraintFloatTimeline),
    Wind(PhysicsConstraintFloatTimeline),
    Gravity(PhysicsConstraintFloatTimeline),
    Mix(PhysicsConstraintFloatTimeline),
}

#[derive(Clone, Debug)]
pub struct PathConstraintPositionTimeline {
    pub constraint_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct PathConstraintSpacingTimeline {
    pub constraint_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct PathMixFrame {
    pub time: f32,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
    pub curve: [Curve; 3],
}

#[derive(Clone, Debug)]
pub struct PathConstraintMixTimeline {
    pub constraint_index: usize,
    pub frames: Vec<PathMixFrame>,
}

#[derive(Clone, Debug)]
pub enum PathConstraintTimeline {
    Position(PathConstraintPositionTimeline),
    Spacing(PathConstraintSpacingTimeline),
    Mix(PathConstraintMixTimeline),
}

#[derive(Clone, Debug)]
pub struct SliderConstraintTimeline {
    pub constraint_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct DeformFrame {
    pub time: f32,
    pub vertices: Vec<f32>,
    pub curve: Curve,
}

#[derive(Clone, Debug)]
pub struct DeformTimeline {
    pub skin: Arc<str>,
    pub slot_index: usize,
    pub attachment: Arc<str>,
    pub timeline_attachment_id: u32,
    pub vertex_count: usize,
    pub(crate) property_id: u64,
    pub setup_vertices: Option<Arc<[f32]>>,
    pub frames: Vec<DeformFrame>,
}

impl DeformTimeline {
    pub fn property_id(&self) -> u64 {
        self.property_id
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SequenceMode {
    Hold,
    Once,
    Loop,
    PingPong,
    OnceReverse,
    LoopReverse,
    PingPongReverse,
}

#[derive(Clone, Debug)]
pub struct SequenceFrame {
    pub time: f32,
    pub mode: SequenceMode,
    pub index: i32,
    pub delay: f32,
}

#[derive(Clone, Debug)]
pub struct SequenceTimeline {
    pub skin: Arc<str>,
    pub slot_index: usize,
    pub attachment: Arc<str>,
    pub timeline_attachment_id: u32,
    pub(crate) property_id: u64,
    pub frames: Vec<SequenceFrame>,
}

impl SequenceTimeline {
    pub fn property_id(&self) -> u64 {
        self.property_id
    }
}

#[derive(Clone, Debug)]
pub struct AttachmentFrame {
    pub time: f32,
    pub name: Option<Arc<str>>,
}

#[derive(Clone, Debug)]
pub struct AttachmentTimeline {
    pub slot_index: usize,
    pub frames: Vec<AttachmentFrame>,
}

#[derive(Clone, Debug)]
pub struct DrawOrderFrame {
    pub time: f32,
    pub draw_order_to_setup_index: Option<Vec<usize>>,
}

#[derive(Clone, Debug)]
pub struct DrawOrderTimeline {
    pub frames: Vec<DrawOrderFrame>,
}

#[derive(Clone, Debug)]
pub struct DrawOrderFolderFrame {
    pub time: f32,
    pub folder_draw_order: Option<Vec<usize>>,
}

#[derive(Clone, Debug)]
pub struct DrawOrderFolderTimeline {
    pub slots: Vec<usize>,
    pub frames: Vec<DrawOrderFolderFrame>,
    pub(crate) property_ids: Box<[u64]>,
}

impl DrawOrderFolderTimeline {
    pub fn new(slots: Vec<usize>, frames: Vec<DrawOrderFolderFrame>) -> Self {
        let property_ids = slots
            .iter()
            .map(|&slot| property_id(PropertyKind::DrawOrderFolder, slot as u32))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            slots,
            frames,
            property_ids,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ColorFrame {
    pub time: f32,
    pub color: [f32; 4],
    pub curve: [Curve; 4],
}

#[derive(Clone, Debug)]
pub struct ColorTimeline {
    pub slot_index: usize,
    pub frames: Vec<ColorFrame>,
}

#[derive(Clone, Debug)]
pub struct RgbFrame {
    pub time: f32,
    pub color: [f32; 3],
    pub curve: [Curve; 3],
}

#[derive(Clone, Debug)]
pub struct RgbTimeline {
    pub slot_index: usize,
    pub frames: Vec<RgbFrame>,
}

#[derive(Clone, Debug)]
pub struct AlphaFrame {
    pub time: f32,
    pub alpha: f32,
    pub curve: Curve,
}

#[derive(Clone, Debug)]
pub struct AlphaTimeline {
    pub slot_index: usize,
    pub frames: Vec<AlphaFrame>,
}

#[derive(Clone, Debug)]
pub struct Rgba2Frame {
    pub time: f32,
    pub light: [f32; 4],
    pub dark: [f32; 3],
    pub curve: [Curve; 7],
}

#[derive(Clone, Debug)]
pub struct Rgba2Timeline {
    pub slot_index: usize,
    pub frames: Vec<Rgba2Frame>,
}

#[derive(Clone, Debug)]
pub struct Rgb2Frame {
    pub time: f32,
    pub light: [f32; 3],
    pub dark: [f32; 3],
    pub curve: [Curve; 6],
}

#[derive(Clone, Debug)]
pub struct Rgb2Timeline {
    pub slot_index: usize,
    pub frames: Vec<Rgb2Frame>,
}

#[derive(Clone, Debug)]
pub struct RotateFrame {
    pub time: f32,
    pub angle: f32,
    pub curve: Curve,
}

#[derive(Clone, Debug)]
pub struct RotateTimeline {
    pub bone_index: usize,
    pub frames: Vec<RotateFrame>,
}

#[derive(Clone, Debug)]
pub struct Vec2Frame {
    pub time: f32,
    pub x: f32,
    pub y: f32,
    pub curve: [Curve; 2],
}

#[derive(Clone, Debug)]
pub struct TranslateTimeline {
    pub bone_index: usize,
    pub frames: Vec<Vec2Frame>,
}

#[derive(Clone, Debug)]
pub struct TranslateXTimeline {
    pub bone_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct TranslateYTimeline {
    pub bone_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct ScaleTimeline {
    pub bone_index: usize,
    pub frames: Vec<Vec2Frame>,
}

#[derive(Clone, Debug)]
pub struct ScaleXTimeline {
    pub bone_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct ScaleYTimeline {
    pub bone_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct ShearTimeline {
    pub bone_index: usize,
    pub frames: Vec<Vec2Frame>,
}

#[derive(Clone, Debug)]
pub struct ShearXTimeline {
    pub bone_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct ShearYTimeline {
    pub bone_index: usize,
    pub frames: Vec<FloatFrame>,
}

#[derive(Clone, Debug)]
pub struct InheritFrame {
    pub time: f32,
    pub inherit: Inherit,
}

#[derive(Clone, Debug)]
pub struct InheritTimeline {
    pub bone_index: usize,
    pub frames: Vec<InheritFrame>,
}

#[derive(Clone, Debug)]
pub enum BoneTimeline {
    Rotate(RotateTimeline),
    Translate(TranslateTimeline),
    TranslateX(TranslateXTimeline),
    TranslateY(TranslateYTimeline),
    Scale(ScaleTimeline),
    ScaleX(ScaleXTimeline),
    ScaleY(ScaleYTimeline),
    Shear(ShearTimeline),
    ShearX(ShearXTimeline),
    ShearY(ShearYTimeline),
    Inherit(InheritTimeline),
}

impl BoneTimeline {
    pub fn bone_index(&self) -> usize {
        match self {
            Self::Rotate(t) => t.bone_index,
            Self::Translate(t) => t.bone_index,
            Self::TranslateX(t) => t.bone_index,
            Self::TranslateY(t) => t.bone_index,
            Self::Scale(t) => t.bone_index,
            Self::ScaleX(t) => t.bone_index,
            Self::ScaleY(t) => t.bone_index,
            Self::Shear(t) => t.bone_index,
            Self::ShearX(t) => t.bone_index,
            Self::ShearY(t) => t.bone_index,
            Self::Inherit(t) => t.bone_index,
        }
    }
}

/// Unified Spine 4.3 timeline enum replacing 18 parallel `Vec`s + `TimelineKind`.
#[derive(Clone, Debug)]
pub enum Timeline {
    Event(EventTimeline),
    SlotAttachment(AttachmentTimeline),
    Deform(DeformTimeline),
    Sequence(SequenceTimeline),
    Bone(BoneTimeline),
    SlotColor(ColorTimeline),
    SlotRgb(RgbTimeline),
    SlotAlpha(AlphaTimeline),
    SlotRgba2(Rgba2Timeline),
    SlotRgb2(Rgb2Timeline),
    IkConstraint(IkConstraintTimeline),
    TransformConstraint(TransformConstraintTimeline),
    PathConstraint(PathConstraintTimeline),
    PhysicsConstraint(PhysicsConstraintTimeline),
    PhysicsReset(PhysicsConstraintResetTimeline),
    SliderTime(SliderConstraintTimeline),
    SliderMix(SliderConstraintTimeline),
    DrawOrder(DrawOrderTimeline),
    DrawOrderFolder(DrawOrderFolderTimeline),
}

impl Timeline {
    /// Zero-allocation property IDs for this timeline.
    pub fn property_ids(&self) -> TimelinePropertyIds<'_> {
        match self {
            Self::Event(_) => TimelinePropertyIds::one(event_property_id()),
            Self::SlotAttachment(t) => {
                TimelinePropertyIds::one(property_id(PropertyKind::Attachment, t.slot_index as u32))
            }
            Self::Deform(t) => TimelinePropertyIds::one(t.property_id),
            Self::Sequence(t) => TimelinePropertyIds::one(t.property_id),
            Self::Bone(b) => match b {
                BoneTimeline::Rotate(t) => {
                    TimelinePropertyIds::one(property_id(PropertyKind::Rotate, t.bone_index as u32))
                }
                BoneTimeline::Translate(t) => TimelinePropertyIds::two(
                    property_id(PropertyKind::X, t.bone_index as u32),
                    property_id(PropertyKind::Y, t.bone_index as u32),
                ),
                BoneTimeline::TranslateX(t) => {
                    TimelinePropertyIds::one(property_id(PropertyKind::X, t.bone_index as u32))
                }
                BoneTimeline::TranslateY(t) => {
                    TimelinePropertyIds::one(property_id(PropertyKind::Y, t.bone_index as u32))
                }
                BoneTimeline::Scale(t) => TimelinePropertyIds::two(
                    property_id(PropertyKind::ScaleX, t.bone_index as u32),
                    property_id(PropertyKind::ScaleY, t.bone_index as u32),
                ),
                BoneTimeline::ScaleX(t) => {
                    TimelinePropertyIds::one(property_id(PropertyKind::ScaleX, t.bone_index as u32))
                }
                BoneTimeline::ScaleY(t) => {
                    TimelinePropertyIds::one(property_id(PropertyKind::ScaleY, t.bone_index as u32))
                }
                BoneTimeline::Shear(t) => TimelinePropertyIds::two(
                    property_id(PropertyKind::ShearX, t.bone_index as u32),
                    property_id(PropertyKind::ShearY, t.bone_index as u32),
                ),
                BoneTimeline::ShearX(t) => {
                    TimelinePropertyIds::one(property_id(PropertyKind::ShearX, t.bone_index as u32))
                }
                BoneTimeline::ShearY(t) => {
                    TimelinePropertyIds::one(property_id(PropertyKind::ShearY, t.bone_index as u32))
                }
                BoneTimeline::Inherit(t) => TimelinePropertyIds::one(property_id(
                    PropertyKind::Inherit,
                    t.bone_index as u32,
                )),
            },
            Self::SlotColor(t) => TimelinePropertyIds::two(
                property_id(PropertyKind::Rgb, t.slot_index as u32),
                property_id(PropertyKind::Alpha, t.slot_index as u32),
            ),
            Self::SlotRgb(t) => {
                TimelinePropertyIds::one(property_id(PropertyKind::Rgb, t.slot_index as u32))
            }
            Self::SlotAlpha(t) => {
                TimelinePropertyIds::one(property_id(PropertyKind::Alpha, t.slot_index as u32))
            }
            Self::SlotRgba2(t) => TimelinePropertyIds::three(
                property_id(PropertyKind::Rgb, t.slot_index as u32),
                property_id(PropertyKind::Alpha, t.slot_index as u32),
                property_id(PropertyKind::Rgb2, t.slot_index as u32),
            ),
            Self::SlotRgb2(t) => TimelinePropertyIds::two(
                property_id(PropertyKind::Rgb, t.slot_index as u32),
                property_id(PropertyKind::Rgb2, t.slot_index as u32),
            ),
            Self::IkConstraint(t) => TimelinePropertyIds::one(property_id(
                PropertyKind::IkConstraint,
                t.constraint_index as u32,
            )),
            Self::TransformConstraint(t) => TimelinePropertyIds::one(property_id(
                PropertyKind::TransformConstraint,
                t.constraint_index as u32,
            )),
            Self::PathConstraint(p) => match p {
                PathConstraintTimeline::Position(t) => TimelinePropertyIds::one(property_id(
                    PropertyKind::PathConstraintPosition,
                    t.constraint_index as u32,
                )),
                PathConstraintTimeline::Spacing(t) => TimelinePropertyIds::one(property_id(
                    PropertyKind::PathConstraintSpacing,
                    t.constraint_index as u32,
                )),
                PathConstraintTimeline::Mix(t) => TimelinePropertyIds::one(property_id(
                    PropertyKind::PathConstraintMix,
                    t.constraint_index as u32,
                )),
            },
            Self::PhysicsConstraint(p) => match p {
                PhysicsConstraintTimeline::Inertia(t) => TimelinePropertyIds::one(
                    signed_property_id(PropertyKind::PhysicsConstraintInertia, t.constraint_index),
                ),
                PhysicsConstraintTimeline::Strength(t) => TimelinePropertyIds::one(
                    signed_property_id(PropertyKind::PhysicsConstraintStrength, t.constraint_index),
                ),
                PhysicsConstraintTimeline::Damping(t) => TimelinePropertyIds::one(
                    signed_property_id(PropertyKind::PhysicsConstraintDamping, t.constraint_index),
                ),
                PhysicsConstraintTimeline::Mass(t) => TimelinePropertyIds::one(signed_property_id(
                    PropertyKind::PhysicsConstraintMass,
                    t.constraint_index,
                )),
                PhysicsConstraintTimeline::Wind(t) => TimelinePropertyIds::one(signed_property_id(
                    PropertyKind::PhysicsConstraintWind,
                    t.constraint_index,
                )),
                PhysicsConstraintTimeline::Gravity(t) => TimelinePropertyIds::one(
                    signed_property_id(PropertyKind::PhysicsConstraintGravity, t.constraint_index),
                ),
                PhysicsConstraintTimeline::Mix(t) => TimelinePropertyIds::one(signed_property_id(
                    PropertyKind::PhysicsConstraintMix,
                    t.constraint_index,
                )),
            },
            Self::PhysicsReset(t) => TimelinePropertyIds::one(signed_property_id(
                PropertyKind::PhysicsConstraintReset,
                t.constraint_index,
            )),
            Self::SliderTime(t) => TimelinePropertyIds::one(property_id(
                PropertyKind::SliderTime,
                t.constraint_index as u32,
            )),
            Self::SliderMix(t) => TimelinePropertyIds::one(property_id(
                PropertyKind::SliderMix,
                t.constraint_index as u32,
            )),
            Self::DrawOrder(_) => TimelinePropertyIds::one(draw_order_property_id()),
            Self::DrawOrderFolder(t) => TimelinePropertyIds::Slice(&t.property_ids),
        }
    }

    pub fn is_additive_supported(&self) -> bool {
        match self {
            Self::Deform(_) | Self::TransformConstraint(_) | Self::SliderMix(_) => true,
            Self::Bone(b) => !matches!(b, BoneTimeline::Inherit(_)),
            Self::PathConstraint(p) => matches!(p, PathConstraintTimeline::Position(_)),
            Self::PhysicsConstraint(p) => matches!(
                p,
                PhysicsConstraintTimeline::Wind(_) | PhysicsConstraintTimeline::Gravity(_)
            ),
            Self::Event(_)
            | Self::SlotAttachment(_)
            | Self::Sequence(_)
            | Self::SlotColor(_)
            | Self::SlotRgb(_)
            | Self::SlotAlpha(_)
            | Self::SlotRgba2(_)
            | Self::SlotRgb2(_)
            | Self::IkConstraint(_)
            | Self::PhysicsReset(_)
            | Self::SliderTime(_)
            | Self::DrawOrder(_)
            | Self::DrawOrderFolder(_) => false,
        }
    }

    pub fn is_instant(&self) -> bool {
        match self {
            Self::Event(_)
            | Self::SlotAttachment(_)
            | Self::Sequence(_)
            | Self::DrawOrder(_)
            | Self::DrawOrderFolder(_)
            | Self::PhysicsReset(_) => true,
            Self::Bone(b) => matches!(b, BoneTimeline::Inherit(_)),
            Self::Deform(_)
            | Self::SlotColor(_)
            | Self::SlotRgb(_)
            | Self::SlotAlpha(_)
            | Self::SlotRgba2(_)
            | Self::SlotRgb2(_)
            | Self::IkConstraint(_)
            | Self::TransformConstraint(_)
            | Self::PathConstraint(_)
            | Self::PhysicsConstraint(_)
            | Self::SliderTime(_)
            | Self::SliderMix(_) => false,
        }
    }
}

/// Compiled Spine animation with O(log T) zero-allocation `has_timeline` queries,
/// preserved file-order timelines, explicit `affected_bones` list (including empty bone groups),
/// and multi-`EventTimeline` support.
#[derive(Clone, Debug)]
pub struct Animation {
    pub(crate) skeleton_data_id: Option<SkeletonDataId>,
    pub(crate) name: String,
    pub(crate) duration: f32,
    pub(crate) color: [f32; 4],
    pub(crate) timelines: Vec<Timeline>,
    pub(crate) timeline_ids: Box<[u64]>,
    pub(crate) affected_bones: Vec<usize>,
    pub(crate) event_timeline_indices: Box<[usize]>,
    pub(crate) has_draw_order: bool,
}

impl Animation {
    pub const DEFAULT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

    pub fn new(name: impl Into<String>) -> Self {
        Self {
            skeleton_data_id: None,
            name: name.into(),
            duration: 0.0,
            color: Self::DEFAULT_COLOR,
            timelines: Vec::new(),
            timeline_ids: Box::new([]),
            affected_bones: Vec::new(),
            event_timeline_indices: Box::new([]),
            has_draw_order: false,
        }
    }

    /// Constructs an animation from ordered `timelines` and explicit `affected_bones`.
    pub fn from_timelines(
        name: impl Into<String>,
        duration: f32,
        color: [f32; 4],
        timelines: Vec<Timeline>,
        affected_bones: Vec<usize>,
        skeleton_data_id: Option<SkeletonDataId>,
    ) -> Self {
        let mut anim = Self {
            skeleton_data_id,
            name: name.into(),
            duration,
            color,
            timelines,
            timeline_ids: Box::new([]),
            affected_bones,
            event_timeline_indices: Box::new([]),
            has_draw_order: false,
        };
        anim.rebuild_indices();
        anim
    }

    pub(crate) fn rebuild_indices(&mut self) {
        let mut ids = Vec::with_capacity(self.timelines.len() * 2);
        let mut event_indices = Vec::new();
        let mut has_draw_order = false;
        let mut seen_bones: std::collections::HashSet<usize> =
            self.affected_bones.iter().copied().collect();

        for (idx, tl) in self.timelines.iter().enumerate() {
            ids.extend_from_slice(tl.property_ids().as_slice());
            match tl {
                Timeline::Event(_) => event_indices.push(idx),
                Timeline::DrawOrder(_) | Timeline::DrawOrderFolder(_) => has_draw_order = true,
                Timeline::Bone(b) => {
                    let bone_idx = b.bone_index();
                    if seen_bones.insert(bone_idx) {
                        self.affected_bones.push(bone_idx);
                    }
                }
                _ => {}
            }
        }
        ids.sort_unstable();
        ids.dedup();
        self.timeline_ids = ids.into_boxed_slice();
        self.event_timeline_indices = event_indices.into_boxed_slice();
        self.has_draw_order = has_draw_order;
    }

    pub fn skeleton_data_id(&self) -> Option<SkeletonDataId> {
        self.skeleton_data_id
    }

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn duration(&self) -> f32 {
        self.duration
    }

    pub fn set_duration(&mut self, duration: f32) {
        self.duration = duration;
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    pub fn timelines(&self) -> &[Timeline] {
        &self.timelines
    }

    /// Returns the bone indices declared by this animation (preserving file bone-group order,
    /// including empty bone groups, matching upstream `Animation::getBones()`).
    pub fn bones(&self) -> &[usize] {
        &self.affected_bones
    }

    pub fn event_timeline_indices(&self) -> &[usize] {
        &self.event_timeline_indices
    }

    pub fn has_draw_order(&self) -> bool {
        self.has_draw_order
    }

    /// Replaces the animation's timelines and explicit affected bones and recomputes indices.
    pub fn set_timelines(&mut self, timelines: Vec<Timeline>, affected_bones: Vec<usize>) {
        self.timelines = timelines;
        self.affected_bones = affected_bones;
        self.rebuild_indices();
    }

    /// Returns `true` if any property ID in `ids` is animated by this animation (O(k log T),
    /// zero allocations). Matches upstream `Animation::hasTimeline(Array<PropertyId>&)`.
    pub fn has_timeline(&self, ids: &[u64]) -> bool {
        for id in ids {
            if self.timeline_ids.binary_search(id).is_ok() {
                return true;
            }
        }
        false
    }

    /// Directly applies this animation to `skeleton` (mirroring upstream `Animation::apply`).
    ///
    /// If this animation was loaded from a different [`crate::SkeletonData`], returns without
    /// mutating `skeleton`. Use [`Self::try_apply`] for explicit mismatch error reporting.
    #[expect(
        clippy::too_many_arguments,
        reason = "public API mirrors upstream spine-cpp Animation::apply semantics"
    )]
    pub fn apply(
        &self,
        skeleton: &mut Skeleton,
        last_time: f32,
        time: f32,
        looped: bool,
        events: Option<&mut Vec<Event>>,
        alpha: f32,
        from: MixFrom,
        add: bool,
        out: bool,
        applied_pose: bool,
    ) {
        let _ = self.try_apply(
            skeleton,
            last_time,
            time,
            looped,
            events,
            alpha,
            from,
            add,
            out,
            applied_pose,
        );
    }

    /// Directly applies this animation to `skeleton`, returning
    /// [`crate::Error::SkeletonDataMismatch`] if this animation belongs to a different
    /// [`crate::SkeletonData`].
    #[expect(
        clippy::too_many_arguments,
        reason = "public API mirrors upstream spine-cpp Animation::apply semantics"
    )]
    pub fn try_apply(
        &self,
        skeleton: &mut Skeleton,
        last_time: f32,
        time: f32,
        looped: bool,
        events: Option<&mut Vec<Event>>,
        alpha: f32,
        from: MixFrom,
        add: bool,
        out: bool,
        applied_pose: bool,
    ) -> Result<(), crate::Error> {
        if let Some(owner) = self.skeleton_data_id
            && owner != skeleton.data().id()
        {
            return Err(crate::Error::SkeletonDataMismatch {
                context: "Animation::try_apply",
            });
        }
        apply_animation_public(
            self,
            skeleton,
            PublicAnimationApply {
                last_time,
                time,
                looped,
                events,
                alpha,
                from,
                add,
                out,
                applied_pose,
            },
        );
        Ok(())
    }

    /// Linear frame search matching upstream `Animation::search(frames, target)`.
    pub fn search(frames: &[f32], target: f32) -> i32 {
        Self::search_with_step(frames, target, 1)
    }

    /// Strided linear frame search matching upstream `Animation::search(frames, target, step)`.
    pub fn search_with_step(frames: &[f32], target: f32, step: i32) -> i32 {
        assert!(step > 0, "step must be greater than zero");
        let step = step as usize;
        let n = frames.len();
        let mut i = step;
        while i < n {
            if frames[i] > target {
                return (i - step) as i32;
            }
            i += step;
        }
        (n as isize - step as isize) as i32
    }
}

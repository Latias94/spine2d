use std::sync::Arc;

use crate::Skeleton;
use crate::runtime::{MixFrom, PublicAnimationApply, apply_animation_public};

use super::{Curve, Event, EventTimeline, Inherit, SkeletonDataId};

/// The kind of animated property, encoded in the top six bits of each timeline property ID.
/// The mixer compares [`Timeline::property_ids`] to detect timelines that affect the same property.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum PropertyKind {
    /// Bone rotation.
    Rotate = 0,
    /// Bone X translation.
    X = 1,
    /// Bone Y translation.
    Y = 2,
    /// Bone X scale.
    ScaleX = 3,
    /// Bone Y scale.
    ScaleY = 4,
    /// Bone X shear.
    ShearX = 5,
    /// Bone Y shear.
    ShearY = 6,
    /// Bone transform inheritance mode.
    Inherit = 7,
    /// Slot light RGB tint.
    Rgb = 8,
    /// Slot alpha.
    Alpha = 9,
    /// Slot dark RGB tint.
    Rgb2 = 10,
    /// Slot attachment selection.
    Attachment = 11,
    /// Attachment vertex deformation.
    Deform = 12,
    /// Keyed animation events.
    Event = 13,
    /// Skeleton-wide slot draw order.
    DrawOrder = 14,
    /// IK constraint parameters.
    IkConstraint = 15,
    /// Transform constraint blend weights.
    TransformConstraint = 16,
    /// Path constraint starting position.
    PathConstraintPosition = 17,
    /// Path constraint spacing.
    PathConstraintSpacing = 18,
    /// Path constraint blend weights.
    PathConstraintMix = 19,
    /// Physics constraint inertia.
    PhysicsConstraintInertia = 20,
    /// Physics constraint strength.
    PhysicsConstraintStrength = 21,
    /// Physics constraint damping.
    PhysicsConstraintDamping = 22,
    /// Physics constraint mass.
    PhysicsConstraintMass = 23,
    /// Physics constraint wind.
    PhysicsConstraintWind = 24,
    /// Physics constraint gravity.
    PhysicsConstraintGravity = 25,
    /// Physics constraint mix.
    PhysicsConstraintMix = 26,
    /// Physics constraint reset keys.
    PhysicsConstraintReset = 27,
    /// Attachment sequence playback.
    Sequence = 28,
    /// Slider constraint sample time.
    SliderTime = 29,
    /// Slider constraint mix.
    SliderMix = 30,
    /// Draw order for slots within a folder.
    DrawOrderFolder = 31,
}

const PROPERTY_SHIFT: u32 = 58;
const SLOT_PAYLOAD_MASK: u64 = (1u64 << 26) - 1;

/// Encodes a property kind and a 32-bit payload such as a bone, slot, or constraint index.
#[inline]
pub const fn property_id(kind: PropertyKind, data: u32) -> u64 {
    ((kind as u64) << PROPERTY_SHIFT) | (data as u64)
}

/// Encodes a property kind with a signed index, including the `-1` global physics target.
#[inline]
pub const fn signed_property_id(kind: PropertyKind, index: i32) -> u64 {
    property_id(kind, index as u32)
}

/// Returns the skeleton-wide draw order property ID.
#[inline]
pub const fn draw_order_property_id() -> u64 {
    property_id(PropertyKind::DrawOrder, 0)
}

/// Returns the shared property ID for all event timelines.
#[inline]
pub const fn event_property_id() -> u64 {
    property_id(PropertyKind::Event, 0)
}

/// Returns the shared property ID for all physics reset timelines.
#[inline]
pub const fn physics_reset_property_id() -> u64 {
    property_id(PropertyKind::PhysicsConstraintReset, 0)
}

/// Encodes a deform property using the low 26 bits of the slot index and the full vertex ID.
#[inline]
pub const fn deform_property_id(slot_index: usize, vertex_attachment_id: u32) -> u64 {
    ((PropertyKind::Deform as u64) << PROPERTY_SHIFT)
        | (((slot_index as u64) & SLOT_PAYLOAD_MASK) << 32)
        | (vertex_attachment_id as u64)
}

/// Encodes a sequence property using the low 26 bits of the slot index and the full sequence ID.
#[inline]
pub const fn sequence_property_id(slot_index: usize, sequence_id: u32) -> u64 {
    ((PropertyKind::Sequence as u64) << PROPERTY_SHIFT)
        | (((slot_index as u64) & SLOT_PAYLOAD_MASK) << 32)
        | (sequence_id as u64)
}

/// Zero-allocation view over the property IDs touched by a [`Timeline`].
#[derive(Copy, Clone, Debug)]
pub enum TimelinePropertyIds<'a> {
    /// Stores up to three property IDs inline.
    Inline {
        /// ID storage, with entries after `len` unused.
        ids: [u64; 3],
        /// Number of valid IDs, from zero through three.
        len: usize,
    },
    /// Borrows IDs from the timeline's stored property table.
    Slice(&'a [u64]),
}

impl<'a> TimelinePropertyIds<'a> {
    /// Stores one property ID inline.
    #[inline]
    pub const fn one(a: u64) -> Self {
        Self::Inline {
            ids: [a, 0, 0],
            len: 1,
        }
    }

    /// Stores two property IDs inline in the order given.
    #[inline]
    pub const fn two(a: u64, b: u64) -> Self {
        Self::Inline {
            ids: [a, b, 0],
            len: 2,
        }
    }

    /// Stores three property IDs inline in the order given.
    #[inline]
    pub const fn three(a: u64, b: u64, c: u64) -> Self {
        Self::Inline {
            ids: [a, b, c],
            len: 3,
        }
    }

    /// Borrows the valid property IDs from either representation.
    ///
    /// # Panics
    ///
    /// Panics if an inline value was constructed with `len` larger than its capacity.
    #[inline]
    pub fn as_slice(&self) -> &[u64] {
        match self {
            Self::Inline { ids, len } => &ids[..*len],
            Self::Slice(s) => s,
        }
    }
}

/// Scalar keyframe used for a single animated channel.
#[derive(Clone, Debug)]
pub struct FloatFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Key value in the timeline channel's units.
    pub value: f32,
    /// Curve from this key to the next.
    pub curve: Curve,
}

/// Keyed blend, softness, and discrete solve options for an IK constraint.
#[derive(Clone, Debug)]
pub struct IkFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Weight of the solved pose, with `1.0` applying the full IK result.
    pub mix: f32,
    /// Distance in skeleton units over which two-bone IK eases near full extension.
    pub softness: f32,
    /// Sign selecting the bend direction for a two-bone chain.
    pub bend_direction: i32,
    /// Whether one-bone IK may shorten the bone.
    pub compress: bool,
    /// Whether the chain may stretch toward an out-of-reach target.
    pub stretch: bool,
    /// Curves to the next key, in mix and softness order.
    pub curve: [Curve; 2],
}

/// Keys for one inverse kinematics constraint.
#[derive(Clone, Debug)]
pub struct IkConstraintTimeline {
    /// Index in [`crate::SkeletonData::ik_constraints`].
    pub constraint_index: usize,
    /// IK parameter keys in nondecreasing time order.
    pub frames: Vec<IkFrame>,
}

/// Keyed weights for the six channels of a transform constraint.
#[derive(Clone, Debug)]
pub struct TransformFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Weight for the constrained rotation.
    pub mix_rotate: f32,
    /// Weight for the constrained X translation.
    pub mix_x: f32,
    /// Weight for the constrained Y translation.
    pub mix_y: f32,
    /// Weight for the constrained X scale.
    pub mix_scale_x: f32,
    /// Weight for the constrained Y scale.
    pub mix_scale_y: f32,
    /// Weight for the constrained Y shear.
    pub mix_shear_y: f32,
    /// Curves to the next key in rotation, X, Y, X scale, Y scale, and Y shear order.
    pub curve: [Curve; 6],
}

/// Animates the per-channel influence of one transform constraint.
#[derive(Clone, Debug)]
pub struct TransformConstraintTimeline {
    /// Index in [`crate::SkeletonData::transform_constraints`].
    pub constraint_index: usize,
    /// Transform mix keys in nondecreasing time order.
    pub frames: Vec<TransformFrame>,
}

/// Discrete keys that clear accumulated simulation state.
#[derive(Clone, Debug)]
pub struct PhysicsConstraintResetTimeline {
    /// `-1` means apply to all active constraints (upstream semantics).
    pub constraint_index: i32,
    /// Reset times in seconds, in nondecreasing order.
    pub frames: Vec<f32>,
}

/// Scalar keys for one physics parameter on a single constraint or a group of constraints.
#[derive(Clone, Debug)]
pub struct PhysicsConstraintFloatTimeline {
    /// `-1` means apply to all active constraints with the corresponding global flag set.
    pub constraint_index: i32,
    /// Parameter keys in nondecreasing time order.
    pub frames: Vec<FloatFrame>,
}

/// Selects which physics parameter a scalar timeline controls.
#[derive(Clone, Debug)]
pub enum PhysicsConstraintTimeline {
    /// Multiplier for inertia from the bone's pose changes.
    Inertia(PhysicsConstraintFloatTimeline),
    /// Spring strength toward the unconstrained pose.
    Strength(PhysicsConstraintFloatTimeline),
    /// Velocity retention per 1/60 of a second.
    Damping(PhysicsConstraintFloatTimeline),
    /// Simulated mass. The runtime pose stores its reciprocal.
    Mass(PhysicsConstraintFloatTimeline),
    /// Multiplier for the skeleton wind vector.
    Wind(PhysicsConstraintFloatTimeline),
    /// Multiplier for the skeleton gravity vector.
    Gravity(PhysicsConstraintFloatTimeline),
    /// Weight of the simulated offsets in the resulting pose.
    Mix(PhysicsConstraintFloatTimeline),
}

impl PhysicsConstraintTimeline {
    /// Returns the number of keyframes in this physics timeline.
    pub fn frame_count(&self) -> usize {
        match self {
            Self::Inertia(t)
            | Self::Strength(t)
            | Self::Damping(t)
            | Self::Mass(t)
            | Self::Wind(t)
            | Self::Gravity(t)
            | Self::Mix(t) => t.frames.len(),
        }
    }

    /// Returns the timestamp of the last keyframe, or zero for an empty timeline.
    pub fn duration(&self) -> f32 {
        match self {
            Self::Inertia(t)
            | Self::Strength(t)
            | Self::Damping(t)
            | Self::Mass(t)
            | Self::Wind(t)
            | Self::Gravity(t)
            | Self::Mix(t) => t.frames.last().map_or(0.0, |f| f.time),
        }
    }
}

/// Animates the start position along the target path.
#[derive(Clone, Debug)]
pub struct PathConstraintPositionTimeline {
    /// Index in [`crate::SkeletonData::path_constraints`].
    pub constraint_index: usize,
    /// Position keys in time order, in skeleton units or fractions of path length per the position
    /// mode.
    pub frames: Vec<FloatFrame>,
}

/// Animates the distance between sampled bone positions along the path.
#[derive(Clone, Debug)]
pub struct PathConstraintSpacingTimeline {
    /// Index in [`crate::SkeletonData::path_constraints`].
    pub constraint_index: usize,
    /// Spacing keys in time order, in the units selected by the spacing mode.
    pub frames: Vec<FloatFrame>,
}

/// Keyed blend weights for placing a bone chain along a path.
#[derive(Clone, Debug)]
pub struct PathMixFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Weight for the constrained rotation.
    pub mix_rotate: f32,
    /// Weight for the constrained X translation.
    pub mix_x: f32,
    /// Weight for the constrained Y translation.
    pub mix_y: f32,
    /// Curves to the next key in rotation, X, and Y order.
    pub curve: [Curve; 3],
}

/// Animates how strongly the path affects bone rotation and translation.
#[derive(Clone, Debug)]
pub struct PathConstraintMixTimeline {
    /// Index in [`crate::SkeletonData::path_constraints`].
    pub constraint_index: usize,
    /// Mix keys in nondecreasing time order.
    pub frames: Vec<PathMixFrame>,
}

/// Keyed channels of a path constraint.
#[derive(Clone, Debug)]
pub enum PathConstraintTimeline {
    /// Start position along the path.
    Position(PathConstraintPositionTimeline),
    /// Spacing between sampled points.
    Spacing(PathConstraintSpacingTimeline),
    /// Rotation and translation blend weights.
    Mix(PathConstraintMixTimeline),
}

impl PathConstraintTimeline {
    /// Returns the number of keyframes in this path timeline.
    pub fn frame_count(&self) -> usize {
        match self {
            Self::Position(t) => t.frames.len(),
            Self::Spacing(t) => t.frames.len(),
            Self::Mix(t) => t.frames.len(),
        }
    }

    /// Returns the timestamp of the last keyframe, or zero for an empty timeline.
    pub fn duration(&self) -> f32 {
        match self {
            Self::Position(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Spacing(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Mix(t) => t.frames.last().map_or(0.0, |f| f.time),
        }
    }
}

/// Scalar animation of a slider's sample time or blend weight.
#[derive(Clone, Debug)]
pub struct SliderConstraintTimeline {
    /// Index in [`crate::SkeletonData::slider_constraints`].
    pub constraint_index: usize,
    /// Time or mix keys in nondecreasing time order. Time values are in seconds.
    pub frames: Vec<FloatFrame>,
}

/// Vertex pose at one deform key.
#[derive(Clone, Debug)]
pub struct DeformFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Interleaved local XY values. These are absolute positions for unweighted geometry or offsets
    /// per bone influence for weighted geometry.
    pub vertices: Vec<f32>,
    /// Curve to the next key, interpolating the fraction between the two vertex poses.
    pub curve: Curve,
}

/// Deformation keys for vertex geometry selected by skin, slot, and attachment.
#[derive(Clone, Debug)]
pub struct DeformTimeline {
    /// Skin name used to resolve the source attachment.
    pub skin: Arc<str>,
    /// Index of the source slot in the skeleton data.
    pub slot_index: usize,
    /// Placeholder name of the source attachment within that skin and slot.
    pub attachment: Arc<str>,
    /// Identity used to match active attachments, including linked copies that share timelines.
    pub timeline_attachment_id: u32,
    /// Number of scalar deform components per key, including all bone influences.
    pub vertex_count: usize,
    pub(crate) property_id: u64,
    /// Flat unweighted setup positions, or `None` for weighted geometry whose setup offsets are
    /// zero.
    pub setup_vertices: Option<Arc<[f32]>>,
    /// Deform keys in nondecreasing time order.
    pub frames: Vec<DeformFrame>,
}

impl DeformTimeline {
    /// Returns the property ID used to group this slot's deformation during mixing.
    pub fn property_id(&self) -> u64 {
        self.property_id
    }
}

/// Playback rule used to select a sequence image after a key.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SequenceMode {
    /// Holds the keyed frame until the next key.
    Hold,
    /// Advances forward and holds the last frame when it reaches the end.
    Once,
    /// Advances forward and wraps to the first frame.
    Loop,
    /// Alternates forward and backward without repeating endpoint frames.
    PingPong,
    /// Advances backward and holds the first frame when it reaches the start.
    OnceReverse,
    /// Advances backward and wraps to the last frame.
    LoopReverse,
    /// Alternates backward and forward without repeating endpoint frames.
    PingPongReverse,
}

/// Key specifying how the attachment sequence runs until the next key.
#[derive(Clone, Debug)]
pub struct SequenceFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Playback rule for evaluating the elapsed time since this key.
    pub mode: SequenceMode,
    /// Zero-based starting index or offset into the selected playback mode.
    pub index: i32,
    /// Seconds between sequence frame advances.
    pub delay: f32,
}

/// Sequence playback keys for an attachment selected by skin and slot.
#[derive(Clone, Debug)]
pub struct SequenceTimeline {
    /// Skin name used to resolve the source attachment.
    pub skin: Arc<str>,
    /// Index of the source slot in the skeleton data.
    pub slot_index: usize,
    /// Placeholder name of the source attachment within that skin and slot.
    pub attachment: Arc<str>,
    /// Identity used to match active attachments, including linked copies that share timelines.
    pub timeline_attachment_id: u32,
    pub(crate) property_id: u64,
    /// Sequence keys in nondecreasing time order.
    pub frames: Vec<SequenceFrame>,
}

impl SequenceTimeline {
    /// Returns the property ID used to group this slot's sequence during mixing.
    pub fn property_id(&self) -> u64 {
        self.property_id
    }
}

/// Discrete key selecting a skin attachment for a slot.
#[derive(Clone, Debug)]
pub struct AttachmentFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Skin placeholder to select, or `None` to clear the slot.
    pub name: Option<Arc<str>>,
}

/// Attachment selection keys for one slot.
#[derive(Clone, Debug)]
pub struct AttachmentTimeline {
    /// Index in [`crate::SkeletonData::slots`].
    pub slot_index: usize,
    /// Attachment keys in nondecreasing time order.
    pub frames: Vec<AttachmentFrame>,
}

/// Discrete change to the order in which all slots render.
#[derive(Clone, Debug)]
pub struct DrawOrderFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Permutation from draw positions to setup slot indices, or `None` to restore setup order.
    pub draw_order_to_setup_index: Option<Vec<usize>>,
}

/// Draw order keys that address all skeleton slots.
#[derive(Clone, Debug)]
pub struct DrawOrderTimeline {
    /// Draw order keys in nondecreasing time order.
    pub frames: Vec<DrawOrderFrame>,
}

/// Discrete change to the relative draw order of the slots in one folder.
#[derive(Clone, Debug)]
pub struct DrawOrderFolderFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Permutation of indices into [`DrawOrderFolderTimeline::slots`], or `None` for folder setup
    /// order.
    pub folder_draw_order: Option<Vec<usize>>,
}

/// Orders a group of slots within the draw positions those slots already occupy.
#[derive(Clone, Debug)]
pub struct DrawOrderFolderTimeline {
    /// Skeleton slot indices in the folder's setup order.
    pub slots: Vec<usize>,
    /// Folder draw order keys in nondecreasing time order.
    pub frames: Vec<DrawOrderFolderFrame>,
    pub(crate) property_ids: Box<[u64]>,
}

impl DrawOrderFolderTimeline {
    /// Takes ownership of folder slots in setup order and their time-ordered keys.
    /// Computes the property IDs used for mixing the folder's draw order.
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

/// Keyed light RGBA tint for a slot.
#[derive(Clone, Debug)]
pub struct ColorFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// RGBA components of the light tint.
    pub color: [f32; 4],
    /// Channel curves to the next key in RGBA order.
    pub curve: [Curve; 4],
}

/// Keys for a slot's light tint and opacity together.
#[derive(Clone, Debug)]
pub struct ColorTimeline {
    /// Index in [`crate::SkeletonData::slots`].
    pub slot_index: usize,
    /// RGBA keys in nondecreasing time order.
    pub frames: Vec<ColorFrame>,
}

/// Keyed light RGB tint for a slot.
#[derive(Clone, Debug)]
pub struct RgbFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// RGB components of the light tint.
    pub color: [f32; 3],
    /// Channel curves to the next key in RGB order.
    pub curve: [Curve; 3],
}

/// Keys for a slot's light tint with alpha evaluated separately.
#[derive(Clone, Debug)]
pub struct RgbTimeline {
    /// Index in [`crate::SkeletonData::slots`].
    pub slot_index: usize,
    /// RGB keys in nondecreasing time order.
    pub frames: Vec<RgbFrame>,
}

/// Keyed opacity for a slot.
#[derive(Clone, Debug)]
pub struct AlphaFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Alpha, with `0.0` transparent and `1.0` opaque.
    pub alpha: f32,
    /// Curve from this key to the next.
    pub curve: Curve,
}

/// Keys for a slot's alpha channel independently of its RGB tint.
#[derive(Clone, Debug)]
pub struct AlphaTimeline {
    /// Index in [`crate::SkeletonData::slots`].
    pub slot_index: usize,
    /// Alpha keys in nondecreasing time order.
    pub frames: Vec<AlphaFrame>,
}

/// Keyed light RGBA and dark RGB tints for two-color rendering.
#[derive(Clone, Debug)]
pub struct Rgba2Frame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Light RGBA tint, including slot opacity.
    pub light: [f32; 4],
    /// Dark RGB tint for two-color rendering.
    pub dark: [f32; 3],
    /// Curves to the next key in light RGBA then dark RGB order.
    pub curve: [Curve; 7],
}

/// Keys for all seven channels of a slot's two-color tint.
#[derive(Clone, Debug)]
pub struct Rgba2Timeline {
    /// Index in [`crate::SkeletonData::slots`].
    pub slot_index: usize,
    /// Two-color RGBA keys in nondecreasing time order.
    pub frames: Vec<Rgba2Frame>,
}

/// Keyed light and dark RGB tints for two-color rendering.
#[derive(Clone, Debug)]
pub struct Rgb2Frame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Light RGB tint with alpha evaluated separately.
    pub light: [f32; 3],
    /// Dark RGB tint for two-color rendering.
    pub dark: [f32; 3],
    /// Curves to the next key in light RGB then dark RGB order.
    pub curve: [Curve; 6],
}

/// Keys for both RGB tints of a slot without keying its opacity.
#[derive(Clone, Debug)]
pub struct Rgb2Timeline {
    /// Index in [`crate::SkeletonData::slots`].
    pub slot_index: usize,
    /// Two-color RGB keys in nondecreasing time order.
    pub frames: Vec<Rgb2Frame>,
}

/// Keyed local bone rotation relative to the setup angle.
#[derive(Clone, Debug)]
pub struct RotateFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Rotation offset in degrees.
    pub angle: f32,
    /// Curve from this key to the next.
    pub curve: Curve,
}

/// Animates the local rotation of one bone.
#[derive(Clone, Debug)]
pub struct RotateTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// Rotation keys in nondecreasing time order.
    pub frames: Vec<RotateFrame>,
}

/// Keyframe with two independently interpolated channels for a bone transform.
#[derive(Clone, Debug)]
pub struct Vec2Frame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// X channel value in the timeline's units.
    pub x: f32,
    /// Y channel value in the timeline's units.
    pub y: f32,
    /// Curves to the next key in X and Y order.
    pub curve: [Curve; 2],
}

/// Animates both axes of local translation relative to the setup position.
#[derive(Clone, Debug)]
pub struct TranslateTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// XY translation offsets in skeleton units, in nondecreasing time order.
    pub frames: Vec<Vec2Frame>,
}

/// Animates the X axis of local translation.
#[derive(Clone, Debug)]
pub struct TranslateXTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// X translation offsets from setup in skeleton units, in time order.
    pub frames: Vec<FloatFrame>,
}

/// Animates the Y axis of local translation.
#[derive(Clone, Debug)]
pub struct TranslateYTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// Y translation offsets from setup in skeleton units, in time order.
    pub frames: Vec<FloatFrame>,
}

/// Animates both local scale multipliers relative to the setup scales.
#[derive(Clone, Debug)]
pub struct ScaleTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// XY scale multiplier keys in nondecreasing time order.
    pub frames: Vec<Vec2Frame>,
}

/// Animates the local X scale relative to setup.
#[derive(Clone, Debug)]
pub struct ScaleXTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// X scale multiplier keys in nondecreasing time order.
    pub frames: Vec<FloatFrame>,
}

/// Animates the local Y scale relative to setup.
#[derive(Clone, Debug)]
pub struct ScaleYTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// Y scale multiplier keys in nondecreasing time order.
    pub frames: Vec<FloatFrame>,
}

/// Animates shear angles on both local axes.
#[derive(Clone, Debug)]
pub struct ShearTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// XY shear offsets from setup in degrees, in time order.
    pub frames: Vec<Vec2Frame>,
}

/// Animates the shear angle on the local X axis.
#[derive(Clone, Debug)]
pub struct ShearXTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// X shear offsets from setup in degrees, in time order.
    pub frames: Vec<FloatFrame>,
}

/// Animates the shear angle on the local Y axis.
#[derive(Clone, Debug)]
pub struct ShearYTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// Y shear offsets from setup in degrees, in time order.
    pub frames: Vec<FloatFrame>,
}

/// Discrete key switching how a bone inherits its parent's transform.
#[derive(Clone, Debug)]
pub struct InheritFrame {
    /// Key time in seconds from the start of the animation.
    pub time: f32,
    /// Inheritance rule selected when this key takes effect.
    pub inherit: Inherit,
}

/// Transform inheritance mode changes for one bone.
#[derive(Clone, Debug)]
pub struct InheritTimeline {
    /// Index in [`crate::SkeletonData::bones`].
    pub bone_index: usize,
    /// Inheritance keys in nondecreasing time order.
    pub frames: Vec<InheritFrame>,
}

/// Animated local transform channel or inheritance rule for a single bone.
#[derive(Clone, Debug)]
pub enum BoneTimeline {
    /// Rotation in degrees.
    Rotate(RotateTimeline),
    /// Translation on both axes.
    Translate(TranslateTimeline),
    /// Translation on the X axis.
    TranslateX(TranslateXTimeline),
    /// Translation on the Y axis.
    TranslateY(TranslateYTimeline),
    /// Scale on both axes.
    Scale(ScaleTimeline),
    /// Scale along the X axis.
    ScaleX(ScaleXTimeline),
    /// Scale along the Y axis.
    ScaleY(ScaleYTimeline),
    /// Shear on both axes.
    Shear(ShearTimeline),
    /// X-axis shear angle.
    ShearX(ShearXTimeline),
    /// Y-axis shear angle.
    ShearY(ShearYTimeline),
    /// Discrete parent transform inheritance.
    Inherit(InheritTimeline),
}

impl BoneTimeline {
    /// Returns the index of the affected bone in the skeleton data.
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

    /// Returns the number of keyframes in this bone timeline.
    pub fn frame_count(&self) -> usize {
        match self {
            Self::Rotate(t) => t.frames.len(),
            Self::Translate(t) => t.frames.len(),
            Self::TranslateX(t) => t.frames.len(),
            Self::TranslateY(t) => t.frames.len(),
            Self::Scale(t) => t.frames.len(),
            Self::ScaleX(t) => t.frames.len(),
            Self::ScaleY(t) => t.frames.len(),
            Self::Shear(t) => t.frames.len(),
            Self::ShearX(t) => t.frames.len(),
            Self::ShearY(t) => t.frames.len(),
            Self::Inherit(t) => t.frames.len(),
        }
    }

    /// Returns the timestamp of the last keyframe, or zero for an empty timeline.
    pub fn duration(&self) -> f32 {
        match self {
            Self::Rotate(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Translate(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::TranslateX(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::TranslateY(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Scale(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::ScaleX(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::ScaleY(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Shear(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::ShearX(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::ShearY(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Inherit(t) => t.frames.last().map_or(0.0, |f| f.time),
        }
    }
}

/// Time-ordered keys for an animation property or group of related properties.
#[derive(Clone, Debug)]
pub enum Timeline {
    /// Keyed event payloads.
    Event(EventTimeline),
    /// Attachment selection for a slot.
    SlotAttachment(AttachmentTimeline),
    /// Deformation of vertex geometry.
    Deform(DeformTimeline),
    /// Playback of an attachment sequence.
    Sequence(SequenceTimeline),
    /// Local bone transform or inheritance.
    Bone(BoneTimeline),
    /// Slot light tint including opacity.
    SlotColor(ColorTimeline),
    /// Slot light RGB channels.
    SlotRgb(RgbTimeline),
    /// Slot opacity.
    SlotAlpha(AlphaTimeline),
    /// Slot light RGBA and dark RGB channels.
    SlotRgba2(Rgba2Timeline),
    /// Slot light and dark RGB channels.
    SlotRgb2(Rgb2Timeline),
    /// IK solve parameters.
    IkConstraint(IkConstraintTimeline),
    /// Transform constraint channel weights.
    TransformConstraint(TransformConstraintTimeline),
    /// Path constraint position, spacing, or mix.
    PathConstraint(PathConstraintTimeline),
    /// Animated physics constraint parameter.
    PhysicsConstraint(PhysicsConstraintTimeline),
    /// Discrete reset of physics simulation state.
    PhysicsReset(PhysicsConstraintResetTimeline),
    /// Sample time of a slider's driven animation.
    SliderTime(SliderConstraintTimeline),
    /// Pose blend weight of a slider.
    SliderMix(SliderConstraintTimeline),
    /// Skeleton-wide slot reordering.
    DrawOrder(DrawOrderTimeline),
    /// Relative reordering of slots within a folder.
    DrawOrderFolder(DrawOrderFolderTimeline),
}

impl Timeline {
    /// Returns the number of keyframes in this timeline.
    pub fn frame_count(&self) -> usize {
        match self {
            Self::Event(t) => t.frame_count(),
            Self::SlotAttachment(t) => t.frames.len(),
            Self::Deform(t) => t.frames.len(),
            Self::Sequence(t) => t.frames.len(),
            Self::Bone(t) => t.frame_count(),
            Self::SlotColor(t) => t.frames.len(),
            Self::SlotRgb(t) => t.frames.len(),
            Self::SlotAlpha(t) => t.frames.len(),
            Self::SlotRgba2(t) => t.frames.len(),
            Self::SlotRgb2(t) => t.frames.len(),
            Self::IkConstraint(t) => t.frames.len(),
            Self::TransformConstraint(t) => t.frames.len(),
            Self::PathConstraint(t) => t.frame_count(),
            Self::PhysicsConstraint(t) => t.frame_count(),
            Self::PhysicsReset(t) => t.frames.len(),
            Self::SliderTime(t) | Self::SliderMix(t) => t.frames.len(),
            Self::DrawOrder(t) => t.frames.len(),
            Self::DrawOrderFolder(t) => t.frames.len(),
        }
    }

    /// Returns the timestamp of the last keyframe, or zero for an empty timeline.
    pub fn duration(&self) -> f32 {
        match self {
            Self::Event(t) => t.events().last().map_or(0.0, Event::time),
            Self::SlotAttachment(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Deform(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Sequence(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::Bone(t) => t.duration(),
            Self::SlotColor(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::SlotRgb(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::SlotAlpha(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::SlotRgba2(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::SlotRgb2(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::IkConstraint(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::TransformConstraint(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::PathConstraint(t) => t.duration(),
            Self::PhysicsConstraint(t) => t.duration(),
            Self::PhysicsReset(t) => t.frames.last().copied().unwrap_or(0.0),
            Self::SliderTime(t) | Self::SliderMix(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::DrawOrder(t) => t.frames.last().map_or(0.0, |f| f.time),
            Self::DrawOrderFolder(t) => t.frames.last().map_or(0.0, |f| f.time),
        }
    }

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
            Self::PhysicsReset(_) => TimelinePropertyIds::one(physics_reset_property_id()),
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

    /// Returns whether the runtime supports additive blending for this timeline's values.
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

    /// Returns whether this timeline is treated as discrete during animation mixing.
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

/// A compiled Spine animation containing ordered timelines, duration, and asset identity.
/// Use [`Self::has_timeline`] to query which properties it affects without allocating.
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
    /// Default RGBA display color for an animation.
    pub const DEFAULT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

    /// Creates an empty, zero-duration animation with no skeleton data binding.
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

    /// Returns the source asset's identity when this animation is bound to skeleton data.
    pub fn skeleton_data_id(&self) -> Option<SkeletonDataId> {
        self.skeleton_data_id
    }

    /// Returns the animation name used for track selection.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the playback duration in seconds.
    pub fn duration(&self) -> f32 {
        self.duration
    }

    /// Sets the playback duration in seconds, which controls looping and completion.
    pub fn set_duration(&mut self, duration: f32) {
        self.duration = duration;
    }

    /// Returns the exported RGBA display color of the animation.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the animation's display color mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    /// Borrows the compiled timelines in evaluation order.
    pub fn timelines(&self) -> &[Timeline] {
        &self.timelines
    }

    /// Returns the bone indices declared by this animation (preserving file bone-group order,
    /// including empty bone groups, matching upstream `Animation::getBones()`).
    pub fn bones(&self) -> &[usize] {
        &self.affected_bones
    }

    /// Returns indices of event timelines within [`Self::timelines`], in evaluation order.
    pub fn event_timeline_indices(&self) -> &[usize] {
        &self.event_timeline_indices
    }

    /// Returns whether the animation includes skeleton-wide or folder draw order keys.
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

    /// Samples this animation directly and blends it into `skeleton`.
    ///
    /// Pass the previous and current sample times in seconds. With `looped`, times wrap at the
    /// duration. If supplied, `events` receives keys crossed since `last_time`.
    /// `alpha` controls the blend weight, `from` selects the base pose, and `add` requests
    /// additive blending on supported timelines. `out` selects mix-out rules for scale and
    /// discrete keys. With `applied_pose`, evaluation writes to the pose used by constraints.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::SkeletonDataMismatch`] when the animation is bound to another asset.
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

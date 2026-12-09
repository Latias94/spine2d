use std::sync::Arc;

use super::{Animation, BoneData, SkeletonData, SlotData};

/// Controls how IK and physics adjustments to X scale affect Y scale.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum ScaleYMode {
    /// Leaves Y scale unchanged when X scale changes.
    #[default]
    None,
    /// Applies the same scale factor to both axes.
    Uniform,
    /// Compensates on Y to approximately preserve area as X scale changes.
    Volume,
}

impl ScaleYMode {
    #[cfg(feature = "json")]
    pub(crate) fn from_name(name: &str) -> Self {
        match name {
            "uniform" => Self::Uniform,
            "volume" => Self::Volume,
            _ => Self::None,
        }
    }
}

/// Setup parameters for solving a one- or two-bone chain toward a target bone.
#[derive(Clone, Debug)]
pub struct IkConstraintData {
    pub(crate) name: String,
    pub(crate) order: i32,
    pub(crate) skin_required: bool,
    pub(crate) bones: Vec<usize>,
    pub(crate) target: usize,
    pub(crate) scale_y_mode: ScaleYMode,
    pub(crate) mix: f32,
    pub(crate) softness: f32,
    pub(crate) compress: bool,
    pub(crate) stretch: bool,
    pub(crate) bend_direction: i32,
}

impl IkConstraintData {
    /// Creates a named IK setup with an empty chain and zero mix.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            order: 0,
            skin_required: false,
            bones: Vec::new(),
            target: 0,
            scale_y_mode: ScaleYMode::None,
            mix: 0.0,
            softness: 0.0,
            compress: false,
            stretch: false,
            bend_direction: 0,
        }
    }

    /// Returns the exported constraint name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the constraint's position in the skeleton's solve order.
    pub fn order(&self) -> i32 {
        self.order
    }

    /// Returns whether the active skin must enable this constraint.
    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    /// Sets whether a skin must enable this constraint.
    pub fn set_skin_required(&mut self, skin_required: bool) {
        self.skin_required = skin_required;
    }

    /// Returns the indices of the constrained bones in chain order.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Borrows the chain indices mutably. Put the parent before the child for two-bone IK.
    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    /// Returns the index of the goal bone whose world origin the chain follows.
    pub fn target_index(&self) -> usize {
        self.target
    }

    /// Borrows the goal bone from the supplied skeleton data.
    ///
    /// # Panics
    ///
    /// Panics if the target index is out of range for `skeleton_data`.
    pub fn target<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a BoneData {
        &skeleton_data.bones[self.target]
    }

    /// Sets the goal from a bone in the same skeleton data.
    pub fn set_target(&mut self, target: &BoneData) {
        self.target = target.index;
    }

    /// Returns the Y-scale response to IK compression or stretching.
    pub fn scale_y_mode(&self) -> ScaleYMode {
        self.scale_y_mode
    }

    /// Sets how Y scale responds to IK compression or stretching.
    pub fn set_scale_y_mode(&mut self, scale_y_mode: ScaleYMode) {
        self.scale_y_mode = scale_y_mode;
    }

    /// Returns the setup IK blend weight, with `0.0` disabling the solve.
    pub fn mix(&self) -> f32 {
        self.mix
    }

    /// Sets the setup IK blend weight, with `1.0` applying the full solve.
    pub fn set_mix(&mut self, mix: f32) {
        self.mix = mix;
    }

    /// Returns the distance in skeleton units over which two-bone IK eases near full extension.
    pub fn softness(&self) -> f32 {
        self.softness
    }

    /// Sets the soft reach distance for two-bone IK in skeleton units.
    pub fn set_softness(&mut self, softness: f32) {
        self.softness = softness;
    }

    /// Returns the bend direction for a two-bone chain, selected by sign.
    pub fn bend_direction(&self) -> i32 {
        self.bend_direction
    }

    /// Selects the bend direction for a two-bone chain. A negative value reverses the bend.
    pub fn set_bend_direction(&mut self, bend_direction: i32) {
        self.bend_direction = bend_direction;
    }

    /// Returns whether one-bone IK can shorten the bone to reach a nearer goal.
    pub fn compress(&self) -> bool {
        self.compress
    }

    /// Enables or disables shortening under one-bone IK.
    pub fn set_compress(&mut self, compress: bool) {
        self.compress = compress;
    }

    /// Returns whether the IK solver can lengthen a bone to reach a distant goal.
    pub fn stretch(&self) -> bool {
        self.stretch
    }

    /// Enables or disables stretching toward a goal beyond the chain's reach.
    pub fn set_stretch(&mut self, stretch: bool) {
        self.stretch = stretch;
    }
}

/// Bone transform channel that can drive or receive a constraint mapping.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum TransformProperty {
    /// Rotation angle in degrees.
    Rotate,
    /// X translation in skeleton units.
    X,
    /// Y translation in skeleton units.
    Y,
    /// X scale multiplier.
    ScaleX,
    /// Y scale multiplier.
    ScaleY,
    /// Y-axis shear angle in degrees.
    ShearY,
}

impl TransformProperty {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Rotate => 0,
            Self::X => 1,
            Self::Y => 2,
            Self::ScaleX => 3,
            Self::ScaleY => 4,
            Self::ShearY => 5,
        }
    }

    #[cfg(feature = "json")]
    pub(crate) fn from_json_name(name: &str) -> Option<Self> {
        match name {
            "rotate" => Some(Self::Rotate),
            "x" => Some(Self::X),
            "y" => Some(Self::Y),
            "scaleX" => Some(Self::ScaleX),
            "scaleY" => Some(Self::ScaleY),
            "shearY" => Some(Self::ShearY),
            _ => None,
        }
    }
}

/// Maps a source channel's displacement to one target channel.
#[derive(Clone, Debug)]
pub struct TransformToProperty {
    /// Channel to modify on the constrained bones.
    pub property: TransformProperty,
    /// Target value at the source mapping's origin, in the target channel's units.
    pub offset: f32,
    /// Other endpoint of the target range when clamping is enabled.
    pub max: f32,
    /// Target-channel units per source-channel unit.
    pub scale: f32,
}

/// Maps one source channel to one or more target channels.
#[derive(Clone, Debug)]
pub struct TransformFromProperty {
    /// Channel read from the source bone.
    pub property: TransformProperty,
    /// Origin subtracted from the measured source value, in the source channel's units.
    pub offset: f32,
    /// Target mappings driven by this source channel, applied in the order given.
    pub to: Vec<TransformToProperty>,
}

/// Setup data for mapping a source bone's transform onto one or more bones.
#[derive(Clone, Debug)]
pub struct TransformConstraintData {
    pub(crate) name: String,
    pub(crate) order: i32,
    pub(crate) skin_required: bool,
    pub(crate) bones: Vec<usize>,
    pub(crate) source: usize,
    pub(crate) local_source: bool,
    pub(crate) local_target: bool,
    pub(crate) additive: bool,
    pub(crate) clamp: bool,
    /// `[rotate, x, y, scaleX, scaleY, shearY]`
    pub(crate) offsets: [f32; 6],
    pub(crate) properties: Vec<TransformFromProperty>,
    pub(crate) mix_rotate: f32,
    pub(crate) mix_x: f32,
    pub(crate) mix_y: f32,
    pub(crate) mix_scale_x: f32,
    pub(crate) mix_scale_y: f32,
    pub(crate) mix_shear_y: f32,
}

impl TransformConstraintData {
    /// Rotation channel index in [`Self::offsets`].
    pub const ROTATION: usize = 0;
    /// X translation channel index in [`Self::offsets`].
    pub const X: usize = 1;
    /// Y translation channel index in [`Self::offsets`].
    pub const Y: usize = 2;
    /// X scale channel index in [`Self::offsets`].
    pub const SCALE_X: usize = 3;
    /// Y scale channel index in [`Self::offsets`].
    pub const SCALE_Y: usize = 4;
    /// Y shear channel index in [`Self::offsets`].
    pub const SHEAR_Y: usize = 5;

    /// Creates a named transform constraint with no target bones or channel mappings.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            order: 0,
            skin_required: false,
            bones: Vec::new(),
            source: 0,
            local_source: false,
            local_target: false,
            additive: false,
            clamp: false,
            offsets: [0.0; 6],
            properties: Vec::new(),
            mix_rotate: 0.0,
            mix_x: 0.0,
            mix_y: 0.0,
            mix_scale_x: 0.0,
            mix_scale_y: 0.0,
            mix_shear_y: 0.0,
        }
    }

    /// Returns the exported constraint name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the constraint's position in the skeleton's solve order.
    pub fn order(&self) -> i32 {
        self.order
    }

    /// Returns whether the active skin must enable this constraint.
    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    /// Sets whether a skin must enable this constraint.
    pub fn set_skin_required(&mut self, skin_required: bool) {
        self.skin_required = skin_required;
    }

    /// Returns indices of the bones modified by the constraint.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Borrows the constrained bone indices mutably.
    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    /// Returns the index of the bone whose pose drives the constraint.
    pub fn source_index(&self) -> usize {
        self.source
    }

    /// Borrows the source bone from the supplied skeleton data.
    ///
    /// # Panics
    ///
    /// Panics if the source index is out of range for `skeleton_data`.
    pub fn source<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a BoneData {
        &skeleton_data.bones[self.source]
    }

    /// Sets the source from a bone in the same skeleton data.
    pub fn set_source(&mut self, source: &BoneData) {
        self.source = source.index;
    }

    /// Returns source offsets in rotation, X, Y, X scale, Y scale, and Y shear order.
    pub fn offsets(&self) -> [f32; 6] {
        self.offsets
    }

    /// Returns the source rotation offset in degrees.
    pub fn offset_rotation(&self) -> f32 {
        self.offsets[Self::ROTATION]
    }

    /// Sets the source rotation offset in degrees.
    pub fn set_offset_rotation(&mut self, v: f32) {
        self.offsets[Self::ROTATION] = v;
    }

    /// Returns the source point's X offset in bone-local skeleton units.
    pub fn offset_x(&self) -> f32 {
        self.offsets[Self::X]
    }

    /// Sets the source point's X offset in bone-local skeleton units.
    pub fn set_offset_x(&mut self, v: f32) {
        self.offsets[Self::X] = v;
    }

    /// Returns the source point's Y offset in bone-local skeleton units.
    pub fn offset_y(&self) -> f32 {
        self.offsets[Self::Y]
    }

    /// Sets the source point's Y offset in bone-local skeleton units.
    pub fn set_offset_y(&mut self, v: f32) {
        self.offsets[Self::Y] = v;
    }

    /// Returns the value added to the measured X scale.
    pub fn offset_scale_x(&self) -> f32 {
        self.offsets[Self::SCALE_X]
    }

    /// Sets the value added to the measured X scale.
    pub fn set_offset_scale_x(&mut self, v: f32) {
        self.offsets[Self::SCALE_X] = v;
    }

    /// Returns the value added to the measured Y scale.
    pub fn offset_scale_y(&self) -> f32 {
        self.offsets[Self::SCALE_Y]
    }

    /// Sets the value added to the measured Y scale.
    pub fn set_offset_scale_y(&mut self, v: f32) {
        self.offsets[Self::SCALE_Y] = v;
    }

    /// Returns the source Y-axis shear offset in degrees.
    pub fn offset_shear_y(&self) -> f32 {
        self.offsets[Self::SHEAR_Y]
    }

    /// Sets the source Y-axis shear offset in degrees.
    pub fn set_offset_shear_y(&mut self, v: f32) {
        self.offsets[Self::SHEAR_Y] = v;
    }

    /// Returns whether source channels are measured in local space.
    pub fn local_source(&self) -> bool {
        self.local_source
    }

    /// Selects local or world-space source channels.
    pub fn set_local_source(&mut self, v: bool) {
        self.local_source = v;
    }

    /// Returns whether the constraint modifies the target bones in local space.
    pub fn local_target(&self) -> bool {
        self.local_target
    }

    /// Selects local or world-space application on the constrained bones.
    pub fn set_local_target(&mut self, v: bool) {
        self.local_target = v;
    }

    /// Returns whether the mapping applies deltas to the target's current transform.
    pub fn additive(&self) -> bool {
        self.additive
    }

    /// Enables additive application of the mapped transform.
    pub fn set_additive(&mut self, v: bool) {
        self.additive = v;
    }

    /// Returns whether mapped values are clamped to their target ranges.
    pub fn clamp(&self) -> bool {
        self.clamp
    }

    /// Enables clamping between each target mapping's `offset` and `max` values.
    pub fn set_clamp(&mut self, v: bool) {
        self.clamp = v;
    }

    /// Returns the ordered source-to-target channel mappings.
    pub fn properties(&self) -> &[TransformFromProperty] {
        &self.properties
    }

    /// Borrows the channel mappings for editing in evaluation order.
    pub fn properties_mut(&mut self) -> &mut Vec<TransformFromProperty> {
        &mut self.properties
    }

    /// Returns the setup blend weight for rotation.
    pub fn mix_rotate(&self) -> f32 {
        self.mix_rotate
    }

    /// Sets the setup blend weight for rotation.
    pub fn set_mix_rotate(&mut self, v: f32) {
        self.mix_rotate = v;
    }

    /// Returns the setup blend weight for X translation.
    pub fn mix_x(&self) -> f32 {
        self.mix_x
    }

    /// Sets the setup blend weight for X translation.
    pub fn set_mix_x(&mut self, v: f32) {
        self.mix_x = v;
    }

    /// Returns the setup blend weight for Y translation.
    pub fn mix_y(&self) -> f32 {
        self.mix_y
    }

    /// Sets the setup blend weight for Y translation.
    pub fn set_mix_y(&mut self, v: f32) {
        self.mix_y = v;
    }

    /// Returns the setup blend weight for X scale.
    pub fn mix_scale_x(&self) -> f32 {
        self.mix_scale_x
    }

    /// Sets the setup blend weight for X scale.
    pub fn set_mix_scale_x(&mut self, v: f32) {
        self.mix_scale_x = v;
    }

    /// Returns the setup blend weight for Y scale.
    pub fn mix_scale_y(&self) -> f32 {
        self.mix_scale_y
    }

    /// Sets the setup blend weight for Y scale.
    pub fn set_mix_scale_y(&mut self, v: f32) {
        self.mix_scale_y = v;
    }

    /// Returns the setup blend weight for Y-axis shear.
    pub fn mix_shear_y(&self) -> f32 {
        self.mix_shear_y
    }

    /// Sets the setup blend weight for Y-axis shear.
    pub fn set_mix_shear_y(&mut self, v: f32) {
        self.mix_shear_y = v;
    }
}

/// Units for the starting position of a path constraint.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PositionMode {
    /// Distance along the path in skeleton units.
    Fixed,
    /// Fraction of the full path length, with `1.0` reaching its end.
    Percent,
}

/// Rule for spacing constrained bones along a path.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SpacingMode {
    /// Adds the spacing to each bone's length, in skeleton units before bone scaling.
    Length,
    /// Uses a fixed spacing in skeleton units.
    Fixed,
    /// Uses spacing as a fraction of the full path length.
    Percent,
    /// Distributes spacing in proportion to the bones' relative lengths along the path.
    Proportional,
}

/// Controls how a path constraint aligns bones with the curve.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RotateMode {
    /// Rotates each bone to the tangent at its sampled position.
    Tangent,
    /// Aligns each bone with the segment toward the next sampled position.
    Chain,
    /// Aligns and scales each bone to fit the distance to the next sampled position.
    ChainScale,
}

/// Setup data for placing and orienting bones along the path attachment in a target slot.
#[derive(Clone, Debug)]
pub struct PathConstraintData {
    pub(crate) name: String,
    pub(crate) order: i32,
    pub(crate) bones: Vec<usize>,
    pub(crate) target: usize,
    pub(crate) position_mode: PositionMode,
    pub(crate) spacing_mode: SpacingMode,
    pub(crate) rotate_mode: RotateMode,
    pub(crate) offset_rotation: f32,
    pub(crate) position: f32,
    pub(crate) spacing: f32,
    pub(crate) mix_rotate: f32,
    pub(crate) mix_x: f32,
    pub(crate) mix_y: f32,
    pub(crate) skin_required: bool,
}

impl PathConstraintData {
    /// Creates a named path constraint with an empty bone chain.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            order: 0,
            bones: Vec::new(),
            target: 0,
            position_mode: PositionMode::Fixed,
            spacing_mode: SpacingMode::Length,
            rotate_mode: RotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.0,
            spacing: 0.0,
            mix_rotate: 0.0,
            mix_x: 0.0,
            mix_y: 0.0,
            skin_required: false,
        }
    }

    /// Returns the exported constraint name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the constraint's position in the skeleton's solve order.
    pub fn order(&self) -> i32 {
        self.order
    }

    /// Returns whether the active skin must enable this constraint.
    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    /// Sets whether a skin must enable this constraint.
    pub fn set_skin_required(&mut self, v: bool) {
        self.skin_required = v;
    }

    /// Returns the bone indices in the order they follow the path.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Borrows the path chain for editing in traversal order.
    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    /// Returns the index of the slot that supplies the path attachment.
    pub fn slot_index(&self) -> usize {
        self.target
    }

    /// Borrows the path's target slot from the supplied skeleton data.
    ///
    /// # Panics
    ///
    /// Panics if the target slot index is out of range for `skeleton_data`.
    pub fn slot<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a SlotData {
        &skeleton_data.slots[self.target]
    }

    /// Sets the slot from which the constraint takes its current path attachment.
    pub fn set_slot(&mut self, slot: &SlotData) {
        self.target = slot.index;
    }

    /// Returns the interpretation of the starting position.
    pub fn position_mode(&self) -> PositionMode {
        self.position_mode
    }

    /// Changes the starting position's units without converting its stored value.
    pub fn set_position_mode(&mut self, v: PositionMode) {
        self.position_mode = v;
    }

    /// Returns the rule used to space bones along the path.
    pub fn spacing_mode(&self) -> SpacingMode {
        self.spacing_mode
    }

    /// Changes the spacing rule without converting the stored spacing value.
    pub fn set_spacing_mode(&mut self, v: SpacingMode) {
        self.spacing_mode = v;
    }

    /// Returns the rule used to orient bones along the path.
    pub fn rotate_mode(&self) -> RotateMode {
        self.rotate_mode
    }

    /// Selects how the bones align with the path and whether their lengths are scaled.
    pub fn set_rotate_mode(&mut self, v: RotateMode) {
        self.rotate_mode = v;
    }

    /// Returns the rotation offset from the path alignment in degrees.
    pub fn offset_rotation(&self) -> f32 {
        self.offset_rotation
    }

    /// Sets the rotation offset from the path alignment in degrees.
    pub fn set_offset_rotation(&mut self, v: f32) {
        self.offset_rotation = v;
    }

    /// Returns the setup distance or fraction along the path, according to [`Self::position_mode`].
    pub fn position(&self) -> f32 {
        self.position
    }

    /// Sets the setup position in the units selected by [`Self::position_mode`].
    pub fn set_position(&mut self, v: f32) {
        self.position = v;
    }

    /// Returns the setup spacing value interpreted by [`Self::spacing_mode`].
    pub fn spacing(&self) -> f32 {
        self.spacing
    }

    /// Sets the setup spacing in the units selected by [`Self::spacing_mode`].
    pub fn set_spacing(&mut self, v: f32) {
        self.spacing = v;
    }

    /// Returns the setup blend weight for rotation.
    pub fn mix_rotate(&self) -> f32 {
        self.mix_rotate
    }

    /// Sets the setup blend weight for rotation.
    pub fn set_mix_rotate(&mut self, v: f32) {
        self.mix_rotate = v;
    }

    /// Returns the setup blend weight for X translation.
    pub fn mix_x(&self) -> f32 {
        self.mix_x
    }

    /// Sets the setup blend weight for X translation.
    pub fn set_mix_x(&mut self, v: f32) {
        self.mix_x = v;
    }

    /// Returns the setup blend weight for Y translation.
    pub fn mix_y(&self) -> f32 {
        self.mix_y
    }

    /// Sets the setup blend weight for Y translation.
    pub fn set_mix_y(&mut self, v: f32) {
        self.mix_y = v;
    }
}

/// Setup data for a secondary-motion simulation on one bone.
#[derive(Clone, Debug)]
pub struct PhysicsConstraintData {
    pub(crate) name: String,
    pub(crate) order: i32,
    pub(crate) skin_required: bool,
    pub(crate) bone: usize,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) rotate: f32,
    pub(crate) scale_x: f32,
    pub(crate) scale_y_mode: ScaleYMode,
    pub(crate) shear_x: f32,
    pub(crate) limit: f32,
    pub(crate) step: f32,
    pub(crate) inertia: f32,
    pub(crate) strength: f32,
    pub(crate) damping: f32,
    pub(crate) mass_inverse: f32,
    pub(crate) wind: f32,
    pub(crate) gravity: f32,
    pub(crate) mix: f32,
    pub(crate) inertia_global: bool,
    pub(crate) strength_global: bool,
    pub(crate) damping_global: bool,
    pub(crate) mass_global: bool,
    pub(crate) wind_global: bool,
    pub(crate) gravity_global: bool,
    pub(crate) mix_global: bool,
}

impl PhysicsConstraintData {
    /// Creates a named physics setup with physics influence disabled on all bone channels.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            order: 0,
            skin_required: false,
            bone: 0,
            x: 0.0,
            y: 0.0,
            rotate: 0.0,
            scale_x: 0.0,
            scale_y_mode: ScaleYMode::None,
            shear_x: 0.0,
            limit: 0.0,
            step: 0.0,
            inertia: 0.0,
            strength: 0.0,
            damping: 0.0,
            mass_inverse: 0.0,
            wind: 0.0,
            gravity: 0.0,
            mix: 0.0,
            inertia_global: false,
            strength_global: false,
            damping_global: false,
            mass_global: false,
            wind_global: false,
            gravity_global: false,
            mix_global: false,
        }
    }

    /// Returns the exported constraint name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the constraint's position in the skeleton's solve order.
    pub fn order(&self) -> i32 {
        self.order
    }

    /// Returns whether the active skin must enable this constraint.
    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    /// Sets whether a skin must enable this constraint.
    pub fn set_skin_required(&mut self, v: bool) {
        self.skin_required = v;
    }

    /// Returns the index of the simulated bone.
    pub fn bone_index(&self) -> usize {
        self.bone
    }

    /// Borrows the simulated bone from the supplied skeleton data.
    ///
    /// # Panics
    ///
    /// Panics if the bone index is out of range for `skeleton_data`.
    pub fn bone<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a BoneData {
        &skeleton_data.bones[self.bone]
    }

    /// Sets the bone that receives this constraint's simulation offsets.
    pub fn set_bone(&mut self, bone: &BoneData) {
        self.bone = bone.index;
    }

    /// Returns the fixed simulation step in seconds.
    pub fn step(&self) -> f32 {
        self.step
    }

    /// Sets the positive fixed simulation step in seconds.
    pub fn set_step(&mut self, v: f32) {
        self.step = v;
    }

    /// Returns the physics influence on X translation.
    pub fn x(&self) -> f32 {
        self.x
    }

    /// Sets the physics influence on X translation.
    pub fn set_x(&mut self, v: f32) {
        self.x = v;
    }

    /// Returns the physics influence on Y translation.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// Sets the physics influence on Y translation.
    pub fn set_y(&mut self, v: f32) {
        self.y = v;
    }

    /// Returns the physics influence on rotation.
    pub fn rotate(&self) -> f32 {
        self.rotate
    }

    /// Sets the physics influence on rotation.
    pub fn set_rotate(&mut self, v: f32) {
        self.rotate = v;
    }

    /// Returns the physics influence on X scale.
    pub fn scale_x(&self) -> f32 {
        self.scale_x
    }

    /// Sets the physics influence on X scale.
    pub fn set_scale_x(&mut self, v: f32) {
        self.scale_x = v;
    }

    /// Returns the Y-scale response when physics changes X scale.
    pub fn scale_y_mode(&self) -> ScaleYMode {
        self.scale_y_mode
    }

    /// Sets how Y scale responds to simulated X scaling.
    pub fn set_scale_y_mode(&mut self, v: ScaleYMode) {
        self.scale_y_mode = v;
    }

    /// Returns the physics influence on X-axis shear.
    pub fn shear_x(&self) -> f32 {
        self.shear_x
    }

    /// Sets the physics influence on X-axis shear.
    pub fn set_shear_x(&mut self, v: f32) {
        self.shear_x = v;
    }

    /// Returns the rate limit for motion entering the simulation, in skeleton units per second.
    pub fn limit(&self) -> f32 {
        self.limit
    }

    /// Sets the nonnegative motion rate limit in skeleton units per second.
    pub fn set_limit(&mut self, v: f32) {
        self.limit = v;
    }

    /// Returns the setup multiplier for motion inherited from changes in the bone's pose.
    pub fn inertia(&self) -> f32 {
        self.inertia
    }

    /// Sets the setup inertia multiplier.
    pub fn set_inertia(&mut self, v: f32) {
        self.inertia = v;
    }

    /// Returns the setup spring strength that pulls simulated offsets back toward the pose.
    pub fn strength(&self) -> f32 {
        self.strength
    }

    /// Sets the setup spring strength.
    pub fn set_strength(&mut self, v: f32) {
        self.strength = v;
    }

    /// Returns the setup fraction of velocity retained per 1/60 of a second.
    pub fn damping(&self) -> f32 {
        self.damping
    }

    /// Sets the setup velocity retention factor per 1/60 of a second.
    pub fn set_damping(&mut self, v: f32) {
        self.damping = v;
    }

    /// Returns the reciprocal of the setup mass, which scales acceleration.
    pub fn mass_inverse(&self) -> f32 {
        self.mass_inverse
    }

    /// Sets the reciprocal of the setup mass.
    pub fn set_mass_inverse(&mut self, v: f32) {
        self.mass_inverse = v;
    }

    /// Returns the setup multiplier for the skeleton's wind vector.
    pub fn wind(&self) -> f32 {
        self.wind
    }

    /// Sets the setup wind multiplier.
    pub fn set_wind(&mut self, v: f32) {
        self.wind = v;
    }

    /// Returns the setup multiplier for the skeleton's gravity vector.
    pub fn gravity(&self) -> f32 {
        self.gravity
    }

    /// Sets the setup gravity multiplier.
    pub fn set_gravity(&mut self, v: f32) {
        self.gravity = v;
    }

    /// Returns the setup blend weight between the bone pose and simulation offsets.
    pub fn mix(&self) -> f32 {
        self.mix
    }

    /// Sets the setup blend weight for the simulation's effect on the bone.
    pub fn set_mix(&mut self, v: f32) {
        self.mix = v;
    }

    /// Returns whether global physics timelines can key this constraint's inertia.
    pub fn inertia_global(&self) -> bool {
        self.inertia_global
    }

    /// Controls whether global inertia timelines affect this constraint.
    pub fn set_inertia_global(&mut self, v: bool) {
        self.inertia_global = v;
    }

    /// Returns whether global physics timelines can key this constraint's strength.
    pub fn strength_global(&self) -> bool {
        self.strength_global
    }

    /// Controls whether global strength timelines affect this constraint.
    pub fn set_strength_global(&mut self, v: bool) {
        self.strength_global = v;
    }

    /// Returns whether global physics timelines can key this constraint's damping.
    pub fn damping_global(&self) -> bool {
        self.damping_global
    }

    /// Controls whether global damping timelines affect this constraint.
    pub fn set_damping_global(&mut self, v: bool) {
        self.damping_global = v;
    }

    /// Returns whether global physics timelines can key this constraint's mass.
    pub fn mass_global(&self) -> bool {
        self.mass_global
    }

    /// Controls whether global mass timelines affect this constraint.
    pub fn set_mass_global(&mut self, v: bool) {
        self.mass_global = v;
    }

    /// Returns whether global physics timelines can key this constraint's wind.
    pub fn wind_global(&self) -> bool {
        self.wind_global
    }

    /// Controls whether global wind timelines affect this constraint.
    pub fn set_wind_global(&mut self, v: bool) {
        self.wind_global = v;
    }

    /// Returns whether global physics timelines can key this constraint's gravity.
    pub fn gravity_global(&self) -> bool {
        self.gravity_global
    }

    /// Controls whether global gravity timelines affect this constraint.
    pub fn set_gravity_global(&mut self, v: bool) {
        self.gravity_global = v;
    }

    /// Returns whether global physics timelines can key this constraint's mix.
    pub fn mix_global(&self) -> bool {
        self.mix_global
    }

    /// Controls whether global mix timelines affect this constraint.
    pub fn set_mix_global(&mut self, v: bool) {
        self.mix_global = v;
    }
}

/// Setup data for sampling an animation at a keyed time or a time derived from a bone transform.
#[derive(Clone, Debug)]
pub struct SliderConstraintData {
    pub(crate) name: String,
    pub(crate) order: i32,
    pub(crate) skin_required: bool,
    pub(crate) setup_time: f32,
    pub(crate) setup_mix: f32,
    pub(crate) additive: bool,
    pub(crate) looped: bool,
    pub(crate) bone: Option<usize>,
    pub(crate) property: Option<TransformProperty>,
    pub(crate) property_offset: f32,
    pub(crate) offset: f32,
    pub(crate) max: f32,
    pub(crate) scale: f32,
    pub(crate) local: bool,
    pub(crate) animation: Option<usize>,
    pub(crate) animation_name: Option<String>,
}

impl SliderConstraintData {
    /// Creates an unbound slider constraint with zero setup mix.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            order: 0,
            skin_required: false,
            setup_time: 0.0,
            setup_mix: 0.0,
            additive: false,
            looped: false,
            bone: None,
            property: None,
            property_offset: 0.0,
            offset: 0.0,
            max: 0.0,
            scale: 0.0,
            local: false,
            animation: None,
            animation_name: None,
        }
    }

    /// Returns the exported constraint name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the constraint's position in the skeleton's solve order.
    pub fn order(&self) -> i32 {
        self.order
    }

    /// Returns whether the active skin must enable this constraint.
    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    /// Sets whether a skin must enable this constraint.
    pub fn set_skin_required(&mut self, v: bool) {
        self.skin_required = v;
    }

    /// Resolves the driven animation in the supplied skeleton data by stored index or name.
    pub fn animation<'a>(&self, skeleton_data: &'a SkeletonData) -> Option<&'a Arc<Animation>> {
        self.animation
            .and_then(|index| skeleton_data.animations.get(index))
            .or_else(|| {
                self.animation_name
                    .as_deref()
                    .and_then(|name| skeleton_data.find_animation(name))
            })
    }

    /// Selects the driven animation by name for lookup in the skeleton data.
    pub fn set_animation(&mut self, animation: &Animation) {
        self.animation_name = Some(animation.name().to_string());
        self.animation = None;
    }

    /// Returns whether the sampled pose is blended additively.
    pub fn additive(&self) -> bool {
        self.additive
    }

    /// Selects additive blending for the sampled animation.
    pub fn set_additive(&mut self, v: bool) {
        self.additive = v;
    }

    /// Returns whether the sample time wraps over the animation duration.
    pub fn looped(&self) -> bool {
        self.looped
    }

    /// Controls whether the driven animation loops when sampled.
    pub fn set_looped(&mut self, v: bool) {
        self.looped = v;
    }

    /// Returns the index of the driver bone, if the slider is bone-driven.
    pub fn bone_index(&self) -> Option<usize> {
        self.bone
    }

    /// Borrows the driver bone from the supplied skeleton data, if present.
    pub fn bone<'a>(&self, skeleton_data: &'a SkeletonData) -> Option<&'a BoneData> {
        self.bone.and_then(|index| skeleton_data.bones.get(index))
    }

    /// Selects a driver bone by index. `None` lets the slider use its pose time.
    pub fn set_bone(&mut self, bone: Option<&BoneData>) {
        self.bone = bone.map(BoneData::index);
    }

    /// Returns the driver transform channel, if configured.
    pub fn property(&self) -> Option<TransformProperty> {
        self.property
    }

    /// Selects the bone transform channel that drives the sample time.
    pub fn set_property(&mut self, v: Option<TransformProperty>) {
        self.property = v;
    }

    /// Returns the sample time in seconds at the driver property's origin.
    pub fn offset(&self) -> f32 {
        self.offset
    }

    /// Sets the output time offset in seconds for the bone-driven mapping.
    pub fn set_offset(&mut self, v: f32) {
        self.offset = v;
    }

    /// Returns the origin subtracted from the driver value, in that channel's units.
    pub fn property_offset(&self) -> f32 {
        self.property_offset
    }

    /// Sets the driver origin in the selected transform channel's units.
    pub fn set_property_offset(&mut self, v: f32) {
        self.property_offset = v;
    }

    /// Returns the conversion factor in seconds per unit of the driver property.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Sets the conversion factor from driver property units to seconds.
    pub fn set_scale(&mut self, v: f32) {
        self.scale = v;
    }

    /// Returns the exported upper time endpoint of the bone-driven mapping, in seconds.
    pub fn max(&self) -> f32 {
        self.max
    }

    /// Sets the stored upper time endpoint in seconds.
    pub fn set_max(&mut self, v: f32) {
        self.max = v;
    }

    /// Returns whether the driver property is read in local space.
    pub fn local(&self) -> bool {
        self.local
    }

    /// Selects local or world-space measurement of the driver property.
    pub fn set_local(&mut self, v: bool) {
        self.local = v;
    }

    /// Returns the setup sample time in seconds for a slider driven by its pose.
    pub fn setup_time(&self) -> f32 {
        self.setup_time
    }

    /// Sets the setup sample time in seconds.
    pub fn set_setup_time(&mut self, v: f32) {
        self.setup_time = v;
    }

    /// Returns the setup blend weight for the sampled animation.
    pub fn setup_mix(&self) -> f32 {
        self.setup_mix
    }

    /// Sets the setup blend weight for the sampled animation.
    pub fn set_setup_mix(&mut self, v: f32) {
        self.setup_mix = v;
    }
}

/// Borrowed constraint setup data paired with its index in the corresponding table.
#[derive(Copy, Clone, Debug)]
pub enum ConstraintDataRef<'a> {
    /// Inverse kinematics constraint index and setup.
    Ik(usize, &'a IkConstraintData),
    /// Transform constraint index and setup.
    Transform(usize, &'a TransformConstraintData),
    /// Path constraint index and setup.
    Path(usize, &'a PathConstraintData),
    /// Physics constraint index and setup.
    Physics(usize, &'a PhysicsConstraintData),
    /// Slider constraint index and setup.
    Slider(usize, &'a SliderConstraintData),
}

impl ConstraintDataRef<'_> {
    /// Returns the exported constraint name.
    pub fn name(&self) -> &str {
        match self {
            Self::Ik(_, d) => d.name.as_str(),
            Self::Transform(_, d) => d.name.as_str(),
            Self::Path(_, d) => d.name.as_str(),
            Self::Physics(_, d) => d.name.as_str(),
            Self::Slider(_, d) => d.name.as_str(),
        }
    }

    /// Returns whether the active skin must enable this constraint.
    pub fn skin_required(&self) -> bool {
        match self {
            Self::Ik(_, d) => d.skin_required,
            Self::Transform(_, d) => d.skin_required,
            Self::Path(_, d) => d.skin_required,
            Self::Physics(_, d) => d.skin_required,
            Self::Slider(_, d) => d.skin_required,
        }
    }

    /// Returns the constraint's position in the skeleton's solve order.
    pub fn order(&self) -> i32 {
        match self {
            Self::Ik(_, d) => d.order,
            Self::Transform(_, d) => d.order,
            Self::Path(_, d) => d.order,
            Self::Physics(_, d) => d.order,
            Self::Slider(_, d) => d.order,
        }
    }
}

/// Type-specific name lookup for [`SkeletonData::find_constraint`].
#[doc(hidden)]
pub trait SkeletonDataConstraintLookup: Sized {
    /// Finds the named constraint in this type's setup table.
    fn find_in<'a>(data: &'a SkeletonData, name: &str) -> Option<&'a Self>;
}

macro_rules! impl_skeleton_data_constraint_lookup {
    ($ty:ty, $field:ident) => {
        impl SkeletonDataConstraintLookup for $ty {
            fn find_in<'a>(data: &'a SkeletonData, name: &str) -> Option<&'a Self> {
                if name.is_empty() {
                    return None;
                }
                data.$field
                    .iter()
                    .find(|constraint| constraint.name == name)
            }
        }
    };
}

impl_skeleton_data_constraint_lookup!(IkConstraintData, ik_constraints);
impl_skeleton_data_constraint_lookup!(TransformConstraintData, transform_constraints);
impl_skeleton_data_constraint_lookup!(PathConstraintData, path_constraints);
impl_skeleton_data_constraint_lookup!(PhysicsConstraintData, physics_constraints);
impl_skeleton_data_constraint_lookup!(SliderConstraintData, slider_constraints);

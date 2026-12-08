use std::sync::Arc;

use super::{Animation, BoneData, SkeletonData, SlotData};

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum ScaleYMode {
    #[default]
    None,
    Uniform,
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

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn order(&self) -> i32 {
        self.order
    }

    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    pub fn set_skin_required(&mut self, skin_required: bool) {
        self.skin_required = skin_required;
    }

    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    pub fn target_index(&self) -> usize {
        self.target
    }

    pub fn target<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a BoneData {
        &skeleton_data.bones[self.target]
    }

    pub fn set_target(&mut self, target: &BoneData) {
        self.target = target.index;
    }

    pub fn scale_y_mode(&self) -> ScaleYMode {
        self.scale_y_mode
    }

    pub fn set_scale_y_mode(&mut self, scale_y_mode: ScaleYMode) {
        self.scale_y_mode = scale_y_mode;
    }

    pub fn mix(&self) -> f32 {
        self.mix
    }

    pub fn set_mix(&mut self, mix: f32) {
        self.mix = mix;
    }

    pub fn softness(&self) -> f32 {
        self.softness
    }

    pub fn set_softness(&mut self, softness: f32) {
        self.softness = softness;
    }

    pub fn bend_direction(&self) -> i32 {
        self.bend_direction
    }

    pub fn set_bend_direction(&mut self, bend_direction: i32) {
        self.bend_direction = bend_direction;
    }

    pub fn compress(&self) -> bool {
        self.compress
    }

    pub fn set_compress(&mut self, compress: bool) {
        self.compress = compress;
    }

    pub fn stretch(&self) -> bool {
        self.stretch
    }

    pub fn set_stretch(&mut self, stretch: bool) {
        self.stretch = stretch;
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum TransformProperty {
    Rotate,
    X,
    Y,
    ScaleX,
    ScaleY,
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

#[derive(Clone, Debug)]
pub struct TransformToProperty {
    pub property: TransformProperty,
    pub offset: f32,
    pub max: f32,
    pub scale: f32,
}

#[derive(Clone, Debug)]
pub struct TransformFromProperty {
    pub property: TransformProperty,
    pub offset: f32,
    pub to: Vec<TransformToProperty>,
}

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
    pub const ROTATION: usize = 0;
    pub const X: usize = 1;
    pub const Y: usize = 2;
    pub const SCALE_X: usize = 3;
    pub const SCALE_Y: usize = 4;
    pub const SHEAR_Y: usize = 5;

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

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn order(&self) -> i32 {
        self.order
    }

    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    pub fn set_skin_required(&mut self, skin_required: bool) {
        self.skin_required = skin_required;
    }

    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    pub fn source_index(&self) -> usize {
        self.source
    }

    pub fn source<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a BoneData {
        &skeleton_data.bones[self.source]
    }

    pub fn set_source(&mut self, source: &BoneData) {
        self.source = source.index;
    }

    pub fn offsets(&self) -> [f32; 6] {
        self.offsets
    }

    pub fn offset_rotation(&self) -> f32 {
        self.offsets[Self::ROTATION]
    }

    pub fn set_offset_rotation(&mut self, v: f32) {
        self.offsets[Self::ROTATION] = v;
    }

    pub fn offset_x(&self) -> f32 {
        self.offsets[Self::X]
    }

    pub fn set_offset_x(&mut self, v: f32) {
        self.offsets[Self::X] = v;
    }

    pub fn offset_y(&self) -> f32 {
        self.offsets[Self::Y]
    }

    pub fn set_offset_y(&mut self, v: f32) {
        self.offsets[Self::Y] = v;
    }

    pub fn offset_scale_x(&self) -> f32 {
        self.offsets[Self::SCALE_X]
    }

    pub fn set_offset_scale_x(&mut self, v: f32) {
        self.offsets[Self::SCALE_X] = v;
    }

    pub fn offset_scale_y(&self) -> f32 {
        self.offsets[Self::SCALE_Y]
    }

    pub fn set_offset_scale_y(&mut self, v: f32) {
        self.offsets[Self::SCALE_Y] = v;
    }

    pub fn offset_shear_y(&self) -> f32 {
        self.offsets[Self::SHEAR_Y]
    }

    pub fn set_offset_shear_y(&mut self, v: f32) {
        self.offsets[Self::SHEAR_Y] = v;
    }

    pub fn local_source(&self) -> bool {
        self.local_source
    }

    pub fn set_local_source(&mut self, v: bool) {
        self.local_source = v;
    }

    pub fn local_target(&self) -> bool {
        self.local_target
    }

    pub fn set_local_target(&mut self, v: bool) {
        self.local_target = v;
    }

    pub fn additive(&self) -> bool {
        self.additive
    }

    pub fn set_additive(&mut self, v: bool) {
        self.additive = v;
    }

    pub fn clamp(&self) -> bool {
        self.clamp
    }

    pub fn set_clamp(&mut self, v: bool) {
        self.clamp = v;
    }

    pub fn properties(&self) -> &[TransformFromProperty] {
        &self.properties
    }

    pub fn properties_mut(&mut self) -> &mut Vec<TransformFromProperty> {
        &mut self.properties
    }

    pub fn mix_rotate(&self) -> f32 {
        self.mix_rotate
    }

    pub fn set_mix_rotate(&mut self, v: f32) {
        self.mix_rotate = v;
    }

    pub fn mix_x(&self) -> f32 {
        self.mix_x
    }

    pub fn set_mix_x(&mut self, v: f32) {
        self.mix_x = v;
    }

    pub fn mix_y(&self) -> f32 {
        self.mix_y
    }

    pub fn set_mix_y(&mut self, v: f32) {
        self.mix_y = v;
    }

    pub fn mix_scale_x(&self) -> f32 {
        self.mix_scale_x
    }

    pub fn set_mix_scale_x(&mut self, v: f32) {
        self.mix_scale_x = v;
    }

    pub fn mix_scale_y(&self) -> f32 {
        self.mix_scale_y
    }

    pub fn set_mix_scale_y(&mut self, v: f32) {
        self.mix_scale_y = v;
    }

    pub fn mix_shear_y(&self) -> f32 {
        self.mix_shear_y
    }

    pub fn set_mix_shear_y(&mut self, v: f32) {
        self.mix_shear_y = v;
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PositionMode {
    Fixed,
    Percent,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SpacingMode {
    Length,
    Fixed,
    Percent,
    Proportional,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RotateMode {
    Tangent,
    Chain,
    ChainScale,
}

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

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn order(&self) -> i32 {
        self.order
    }

    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    pub fn set_skin_required(&mut self, v: bool) {
        self.skin_required = v;
    }

    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    pub fn bones_mut(&mut self) -> &mut Vec<usize> {
        &mut self.bones
    }

    pub fn slot_index(&self) -> usize {
        self.target
    }

    pub fn slot<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a SlotData {
        &skeleton_data.slots[self.target]
    }

    pub fn set_slot(&mut self, slot: &SlotData) {
        self.target = slot.index;
    }

    pub fn position_mode(&self) -> PositionMode {
        self.position_mode
    }

    pub fn set_position_mode(&mut self, v: PositionMode) {
        self.position_mode = v;
    }

    pub fn spacing_mode(&self) -> SpacingMode {
        self.spacing_mode
    }

    pub fn set_spacing_mode(&mut self, v: SpacingMode) {
        self.spacing_mode = v;
    }

    pub fn rotate_mode(&self) -> RotateMode {
        self.rotate_mode
    }

    pub fn set_rotate_mode(&mut self, v: RotateMode) {
        self.rotate_mode = v;
    }

    pub fn offset_rotation(&self) -> f32 {
        self.offset_rotation
    }

    pub fn set_offset_rotation(&mut self, v: f32) {
        self.offset_rotation = v;
    }

    pub fn position(&self) -> f32 {
        self.position
    }

    pub fn set_position(&mut self, v: f32) {
        self.position = v;
    }

    pub fn spacing(&self) -> f32 {
        self.spacing
    }

    pub fn set_spacing(&mut self, v: f32) {
        self.spacing = v;
    }

    pub fn mix_rotate(&self) -> f32 {
        self.mix_rotate
    }

    pub fn set_mix_rotate(&mut self, v: f32) {
        self.mix_rotate = v;
    }

    pub fn mix_x(&self) -> f32 {
        self.mix_x
    }

    pub fn set_mix_x(&mut self, v: f32) {
        self.mix_x = v;
    }

    pub fn mix_y(&self) -> f32 {
        self.mix_y
    }

    pub fn set_mix_y(&mut self, v: f32) {
        self.mix_y = v;
    }
}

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

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn order(&self) -> i32 {
        self.order
    }

    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    pub fn set_skin_required(&mut self, v: bool) {
        self.skin_required = v;
    }

    pub fn bone_index(&self) -> usize {
        self.bone
    }

    pub fn bone<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a BoneData {
        &skeleton_data.bones[self.bone]
    }

    pub fn set_bone(&mut self, bone: &BoneData) {
        self.bone = bone.index;
    }

    pub fn step(&self) -> f32 {
        self.step
    }

    pub fn set_step(&mut self, v: f32) {
        self.step = v;
    }

    pub fn x(&self) -> f32 {
        self.x
    }

    pub fn set_x(&mut self, v: f32) {
        self.x = v;
    }

    pub fn y(&self) -> f32 {
        self.y
    }

    pub fn set_y(&mut self, v: f32) {
        self.y = v;
    }

    pub fn rotate(&self) -> f32 {
        self.rotate
    }

    pub fn set_rotate(&mut self, v: f32) {
        self.rotate = v;
    }

    pub fn scale_x(&self) -> f32 {
        self.scale_x
    }

    pub fn set_scale_x(&mut self, v: f32) {
        self.scale_x = v;
    }

    pub fn scale_y_mode(&self) -> ScaleYMode {
        self.scale_y_mode
    }

    pub fn set_scale_y_mode(&mut self, v: ScaleYMode) {
        self.scale_y_mode = v;
    }

    pub fn shear_x(&self) -> f32 {
        self.shear_x
    }

    pub fn set_shear_x(&mut self, v: f32) {
        self.shear_x = v;
    }

    pub fn limit(&self) -> f32 {
        self.limit
    }

    pub fn set_limit(&mut self, v: f32) {
        self.limit = v;
    }

    pub fn inertia(&self) -> f32 {
        self.inertia
    }

    pub fn set_inertia(&mut self, v: f32) {
        self.inertia = v;
    }

    pub fn strength(&self) -> f32 {
        self.strength
    }

    pub fn set_strength(&mut self, v: f32) {
        self.strength = v;
    }

    pub fn damping(&self) -> f32 {
        self.damping
    }

    pub fn set_damping(&mut self, v: f32) {
        self.damping = v;
    }

    pub fn mass_inverse(&self) -> f32 {
        self.mass_inverse
    }

    pub fn set_mass_inverse(&mut self, v: f32) {
        self.mass_inverse = v;
    }

    pub fn wind(&self) -> f32 {
        self.wind
    }

    pub fn set_wind(&mut self, v: f32) {
        self.wind = v;
    }

    pub fn gravity(&self) -> f32 {
        self.gravity
    }

    pub fn set_gravity(&mut self, v: f32) {
        self.gravity = v;
    }

    pub fn mix(&self) -> f32 {
        self.mix
    }

    pub fn set_mix(&mut self, v: f32) {
        self.mix = v;
    }

    pub fn inertia_global(&self) -> bool {
        self.inertia_global
    }

    pub fn set_inertia_global(&mut self, v: bool) {
        self.inertia_global = v;
    }

    pub fn strength_global(&self) -> bool {
        self.strength_global
    }

    pub fn set_strength_global(&mut self, v: bool) {
        self.strength_global = v;
    }

    pub fn damping_global(&self) -> bool {
        self.damping_global
    }

    pub fn set_damping_global(&mut self, v: bool) {
        self.damping_global = v;
    }

    pub fn mass_global(&self) -> bool {
        self.mass_global
    }

    pub fn set_mass_global(&mut self, v: bool) {
        self.mass_global = v;
    }

    pub fn wind_global(&self) -> bool {
        self.wind_global
    }

    pub fn set_wind_global(&mut self, v: bool) {
        self.wind_global = v;
    }

    pub fn gravity_global(&self) -> bool {
        self.gravity_global
    }

    pub fn set_gravity_global(&mut self, v: bool) {
        self.gravity_global = v;
    }

    pub fn mix_global(&self) -> bool {
        self.mix_global
    }

    pub fn set_mix_global(&mut self, v: bool) {
        self.mix_global = v;
    }
}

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

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn order(&self) -> i32 {
        self.order
    }

    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    pub fn set_skin_required(&mut self, v: bool) {
        self.skin_required = v;
    }

    pub fn animation<'a>(&self, skeleton_data: &'a SkeletonData) -> Option<&'a Arc<Animation>> {
        self.animation
            .and_then(|index| skeleton_data.animations.get(index))
            .or_else(|| {
                self.animation_name
                    .as_deref()
                    .and_then(|name| skeleton_data.find_animation(name))
            })
    }

    pub fn set_animation(&mut self, animation: &Animation) {
        self.animation_name = Some(animation.name().to_string());
        self.animation = None;
    }

    pub fn additive(&self) -> bool {
        self.additive
    }

    pub fn set_additive(&mut self, v: bool) {
        self.additive = v;
    }

    pub fn looped(&self) -> bool {
        self.looped
    }

    pub fn set_looped(&mut self, v: bool) {
        self.looped = v;
    }

    pub fn bone_index(&self) -> Option<usize> {
        self.bone
    }

    pub fn bone<'a>(&self, skeleton_data: &'a SkeletonData) -> Option<&'a BoneData> {
        self.bone.and_then(|index| skeleton_data.bones.get(index))
    }

    pub fn set_bone(&mut self, bone: Option<&BoneData>) {
        self.bone = bone.map(BoneData::index);
    }

    pub fn property(&self) -> Option<TransformProperty> {
        self.property
    }

    pub fn set_property(&mut self, v: Option<TransformProperty>) {
        self.property = v;
    }

    pub fn offset(&self) -> f32 {
        self.offset
    }

    pub fn set_offset(&mut self, v: f32) {
        self.offset = v;
    }

    pub fn property_offset(&self) -> f32 {
        self.property_offset
    }

    pub fn set_property_offset(&mut self, v: f32) {
        self.property_offset = v;
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn set_scale(&mut self, v: f32) {
        self.scale = v;
    }

    pub fn max(&self) -> f32 {
        self.max
    }

    pub fn set_max(&mut self, v: f32) {
        self.max = v;
    }

    pub fn local(&self) -> bool {
        self.local
    }

    pub fn set_local(&mut self, v: bool) {
        self.local = v;
    }

    pub fn setup_time(&self) -> f32 {
        self.setup_time
    }

    pub fn set_setup_time(&mut self, v: f32) {
        self.setup_time = v;
    }

    pub fn setup_mix(&self) -> f32 {
        self.setup_mix
    }

    pub fn set_setup_mix(&mut self, v: f32) {
        self.setup_mix = v;
    }
}

#[derive(Copy, Clone, Debug)]
pub enum ConstraintDataRef<'a> {
    Ik(usize, &'a IkConstraintData),
    Transform(usize, &'a TransformConstraintData),
    Path(usize, &'a PathConstraintData),
    Physics(usize, &'a PhysicsConstraintData),
    Slider(usize, &'a SliderConstraintData),
}

impl ConstraintDataRef<'_> {
    pub fn name(&self) -> &str {
        match self {
            Self::Ik(_, d) => d.name.as_str(),
            Self::Transform(_, d) => d.name.as_str(),
            Self::Path(_, d) => d.name.as_str(),
            Self::Physics(_, d) => d.name.as_str(),
            Self::Slider(_, d) => d.name.as_str(),
        }
    }

    pub fn skin_required(&self) -> bool {
        match self {
            Self::Ik(_, d) => d.skin_required,
            Self::Transform(_, d) => d.skin_required,
            Self::Path(_, d) => d.skin_required,
            Self::Physics(_, d) => d.skin_required,
            Self::Slider(_, d) => d.skin_required,
        }
    }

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

#[doc(hidden)]
pub trait SkeletonDataConstraintLookup: Sized {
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

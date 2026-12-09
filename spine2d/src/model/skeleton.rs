use std::collections::HashMap;
use std::sync::Arc;

use super::{
    Animation, ConstraintDataRef, EventData, IkConstraintData, PathConstraintData,
    PhysicsConstraintData, SkeletonDataConstraintLookup, SkeletonDataId, SkinData,
    SliderConstraintData, TransformConstraintData,
};

/// Controls which parts of the parent bone's transform affect a child bone.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum Inherit {
    /// Inherits the full parent transform.
    #[default]
    Normal,
    /// Inherits the parent's movement without applying its basis to the child's local axes.
    OnlyTranslation,
    /// Ignores the parent's rotation and reflection when constructing the child's world axes.
    NoRotationOrReflection,
    /// Inherits rotation and reflection without the parent's scale.
    NoScale,
    /// Inherits rotation without the parent's scale or reflection.
    NoScaleOrReflection,
}

/// Bone hierarchy and local transform in the skeleton's setup pose.
#[derive(Clone, Debug)]
pub struct BoneData {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) parent: Option<usize>,
    pub(crate) length: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) rotation: f32,
    pub(crate) scale_x: f32,
    pub(crate) scale_y: f32,
    pub(crate) shear_x: f32,
    pub(crate) shear_y: f32,
    pub(crate) inherit: Inherit,
    pub(crate) skin_required: bool,
    pub(crate) color: [f32; 4],
    pub(crate) icon: String,
    pub(crate) icon_size: f32,
    pub(crate) icon_rotation: f32,
    pub(crate) visible: bool,
}

impl BoneData {
    /// Returns the bone's index in [`SkeletonData::bones`].
    pub fn index(&self) -> usize {
        self.index
    }

    /// Returns the exported bone name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the parent index, or `None` for a root bone.
    pub fn parent_index(&self) -> Option<usize> {
        self.parent
    }

    /// Resolves the parent in the supplied skeleton data, if present.
    pub fn parent<'a>(&self, skeleton_data: &'a SkeletonData) -> Option<&'a BoneData> {
        self.parent.and_then(|index| skeleton_data.bones.get(index))
    }

    /// Returns the setup bone length in skeleton units.
    pub fn length(&self) -> f32 {
        self.length
    }

    /// Sets the setup bone length in skeleton units.
    pub fn set_length(&mut self, length: f32) {
        self.length = length;
    }

    /// Returns the setup X translation in parent-local skeleton units.
    pub fn x(&self) -> f32 {
        self.x
    }

    /// Returns the setup Y translation in parent-local skeleton units.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// Returns the setup rotation in degrees relative to the parent.
    pub fn rotation(&self) -> f32 {
        self.rotation
    }

    /// Returns the setup multiplier along the local X axis.
    pub fn scale_x(&self) -> f32 {
        self.scale_x
    }

    /// Returns the setup multiplier along the local Y axis.
    pub fn scale_y(&self) -> f32 {
        self.scale_y
    }

    /// Returns the setup X-axis shear angle in degrees.
    pub fn shear_x(&self) -> f32 {
        self.shear_x
    }

    /// Returns the setup Y-axis shear angle in degrees.
    pub fn shear_y(&self) -> f32 {
        self.shear_y
    }

    /// Returns the setup transform inheritance mode.
    pub fn inherit(&self) -> Inherit {
        self.inherit
    }

    /// Returns whether the bone needs activation by a skin.
    pub fn skin_required(&self) -> bool {
        self.skin_required
    }

    /// Sets whether membership in a skin is required for activation.
    pub fn set_skin_required(&mut self, skin_required: bool) {
        self.skin_required = skin_required;
    }

    /// Returns the exported RGBA display color of the bone.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the exported RGBA display color mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    /// Returns the exported editor icon name, or an empty string when absent.
    pub fn icon(&self) -> &str {
        self.icon.as_str()
    }

    /// Sets the exported editor icon name.
    pub fn set_icon(&mut self, icon: impl Into<String>) {
        self.icon = icon.into();
    }

    /// Returns the editor icon's size multiplier.
    pub fn icon_size(&self) -> f32 {
        self.icon_size
    }

    /// Sets the editor icon's size multiplier.
    pub fn set_icon_size(&mut self, icon_size: f32) {
        self.icon_size = icon_size;
    }

    /// Returns the editor icon rotation in degrees.
    pub fn icon_rotation(&self) -> f32 {
        self.icon_rotation
    }

    /// Sets the editor icon rotation in degrees.
    pub fn set_icon_rotation(&mut self, icon_rotation: f32) {
        self.icon_rotation = icon_rotation;
    }

    /// Returns the bone's exported editor visibility flag.
    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Sets the bone's editor visibility flag.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
}

impl Default for BoneData {
    fn default() -> Self {
        Self {
            index: 0,
            name: String::new(),
            parent: None,
            length: 0.0,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            shear_x: 0.0,
            shear_y: 0.0,
            inherit: Inherit::Normal,
            skin_required: false,
            color: [0.61, 0.61, 0.61, 1.0],
            icon: String::new(),
            icon_size: 1.0,
            icon_rotation: 0.0,
            visible: true,
        }
    }
}

/// Compositing mode for a slot's draw batches.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum BlendMode {
    /// Alpha-composites the source over the destination.
    #[default]
    Normal,
    /// Adds the source contribution to the destination.
    Additive,
    /// Multiplies the destination color by the source contribution.
    Multiply,
    /// Lightens by multiplying the inverse source and destination colors.
    Screen,
}

#[derive(Clone, Debug)]
pub(crate) struct SlotSetupPose {
    pub(crate) color: [f32; 4],
    pub(crate) has_dark: bool,
    pub(crate) dark_color: [f32; 3],
    pub(crate) sequence_index: i32,
}

impl Default for SlotSetupPose {
    fn default() -> Self {
        Self {
            color: [1.0, 1.0, 1.0, 1.0],
            has_dark: false,
            dark_color: [0.0, 0.0, 0.0],
            sequence_index: 0,
        }
    }
}

/// Slot definition and setup appearance for attachments on one bone.
#[derive(Clone, Debug)]
pub struct SlotData {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) bone: usize,
    pub(crate) attachment: Option<Arc<str>>,
    pub(crate) setup_pose: SlotSetupPose,
    pub(crate) blend: BlendMode,
    pub(crate) visible: bool,
}

impl SlotData {
    /// Returns the slot's index in [`SkeletonData::slots`].
    pub fn index(&self) -> usize {
        self.index
    }

    /// Returns the exported slot name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the index of the bone that drives this slot.
    pub fn bone_index(&self) -> usize {
        self.bone
    }

    /// Borrows the driving bone from the supplied skeleton data.
    ///
    /// # Panics
    ///
    /// Panics if the slot's bone index is out of range for `skeleton_data`.
    pub fn bone<'a>(&self, skeleton_data: &'a SkeletonData) -> &'a BoneData {
        &skeleton_data.bones[self.bone]
    }

    /// Returns the skin placeholder selected in the setup pose, if any.
    pub fn attachment_name(&self) -> Option<&str> {
        self.attachment.as_deref()
    }

    pub(crate) fn attachment_name_arc(&self) -> Option<&Arc<str>> {
        self.attachment.as_ref()
    }

    /// Sets the setup attachment placeholder. `None` and the empty string clear it.
    pub fn set_attachment_name(&mut self, attachment_name: Option<&str>) {
        self.attachment = attachment_name
            .filter(|s| !s.is_empty())
            .map(Arc::<str>::from);
    }

    /// Returns the setup pose's light RGBA tint.
    pub fn color(&self) -> [f32; 4] {
        self.setup_pose.color
    }

    /// Returns whether the setup pose uses a second tint color.
    pub fn has_dark_color(&self) -> bool {
        self.setup_pose.has_dark
    }

    /// Returns the setup pose's dark RGB tint for two-color rendering.
    pub fn dark_color(&self) -> [f32; 3] {
        self.setup_pose.dark_color
    }

    /// Returns the slot's compositing mode.
    pub fn blend_mode(&self) -> BlendMode {
        self.blend
    }

    /// Sets the slot's compositing mode for draw list generation.
    pub fn set_blend_mode(&mut self, blend: BlendMode) {
        self.blend = blend;
    }

    /// Returns the slot's exported editor visibility flag.
    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Sets the slot's editor visibility flag.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
}

impl Default for SlotData {
    fn default() -> Self {
        Self {
            index: 0,
            name: String::new(),
            bone: 0,
            attachment: None,
            setup_pose: SlotSetupPose::default(),
            blend: BlendMode::Normal,
            visible: true,
        }
    }
}

/// Spine skeleton setup data, typically shared across runtime instances in an `Arc`.
///
/// Preserves exact file declaration order in every table while providing O(1) first-match-wins
/// name lookups and a unique [`SkeletonDataId`] to guard against cross-skeleton misuse.
#[derive(Clone, Debug)]
pub struct SkeletonData {
    pub(crate) id: SkeletonDataId,
    pub(crate) name: String,
    pub(crate) spine_version: Option<String>,
    pub(crate) hash: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) reference_scale: f32,
    pub(crate) fps: f32,
    pub(crate) images_path: String,
    pub(crate) audio_path: String,
    pub(crate) bones: Vec<BoneData>,
    pub(crate) slots: Vec<SlotData>,
    pub(crate) skins: Vec<SkinData>,
    pub(crate) default_skin: Option<usize>,
    pub(crate) events: Vec<Arc<EventData>>,
    pub(crate) animations: Vec<Arc<Animation>>,
    pub(crate) ik_constraints: Vec<IkConstraintData>,
    pub(crate) transform_constraints: Vec<TransformConstraintData>,
    pub(crate) path_constraints: Vec<PathConstraintData>,
    pub(crate) physics_constraints: Vec<PhysicsConstraintData>,
    pub(crate) slider_constraints: Vec<SliderConstraintData>,
    // First-match-wins lookup indices (never replace ordered tables).
    bone_index: HashMap<String, usize>,
    slot_index: HashMap<String, usize>,
    skin_index: HashMap<String, usize>,
    event_index: HashMap<String, usize>,
    animation_index: HashMap<String, usize>,
}

impl SkeletonData {
    /// Name used by Spine exports for the default skin.
    pub const DEFAULT_SKIN_NAME: &'static str = "default";
    /// Unscaled reference size used by physics when the export omits it.
    pub const DEFAULT_REFERENCE_SCALE: f32 = 100.0;
    /// Export metadata fallback for the editor frame rate, in frames per second.
    pub const DEFAULT_FPS: f32 = 30.0;

    #[cfg(any(test, feature = "json", feature = "binary"))]
    pub(crate) fn new_with_id(id: SkeletonDataId) -> Self {
        Self {
            id,
            name: String::new(),
            spine_version: None,
            hash: String::new(),
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            reference_scale: Self::DEFAULT_REFERENCE_SCALE,
            fps: Self::DEFAULT_FPS,
            images_path: String::new(),
            audio_path: String::new(),
            bones: Vec::new(),
            slots: Vec::new(),
            skins: Vec::new(),
            default_skin: None,
            events: Vec::new(),
            animations: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            slider_constraints: Vec::new(),
            bone_index: HashMap::new(),
            slot_index: HashMap::new(),
            skin_index: HashMap::new(),
            event_index: HashMap::new(),
            animation_index: HashMap::new(),
        }
    }

    #[cfg(any(test, feature = "json", feature = "binary"))]
    pub(crate) fn rebuild_indices(&mut self) {
        self.bone_index.clear();
        self.bone_index.reserve(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            self.bone_index.entry(b.name.clone()).or_insert(i);
        }

        self.slot_index.clear();
        self.slot_index.reserve(self.slots.len());
        for (i, s) in self.slots.iter().enumerate() {
            self.slot_index.entry(s.name.clone()).or_insert(i);
        }

        self.skin_index.clear();
        self.skin_index.reserve(self.skins.len());
        for (i, s) in self.skins.iter().enumerate() {
            self.skin_index.entry(s.name().to_string()).or_insert(i);
        }

        self.event_index.clear();
        self.event_index.reserve(self.events.len());
        for (i, e) in self.events.iter().enumerate() {
            self.event_index.entry(e.name().to_string()).or_insert(i);
        }

        self.animation_index.clear();
        self.animation_index.reserve(self.animations.len());
        for (i, a) in self.animations.iter().enumerate() {
            self.animation_index.entry(a.name.clone()).or_insert(i);
        }
    }

    /// Returns the identity shared by instances of this asset.
    pub fn id(&self) -> SkeletonDataId {
        self.id
    }

    /// Returns the skeleton's name metadata.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Sets the skeleton's name metadata.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    /// Returns the Spine export version string, when present.
    pub fn version(&self) -> Option<&str> {
        self.spine_version.as_deref()
    }

    /// Sets the stored Spine version string without reloading the asset.
    pub fn set_version(&mut self, version: impl Into<String>) {
        self.spine_version = Some(version.into());
    }

    /// Returns the exported content hash, or an empty string when absent.
    pub fn hash(&self) -> &str {
        self.hash.as_str()
    }

    /// Sets the stored hash metadata.
    pub fn set_hash(&mut self, hash: impl Into<String>) {
        self.hash = hash.into();
    }

    /// Returns the X origin of the bounds in export units, before loader scaling.
    pub fn x(&self) -> f32 {
        self.x
    }

    /// Sets the X origin of the bounds metadata in export units.
    pub fn set_x(&mut self, x: f32) {
        self.x = x;
    }

    /// Returns the Y origin of the bounds in export units, before loader scaling.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// Sets the Y origin of the bounds metadata in export units.
    pub fn set_y(&mut self, y: f32) {
        self.y = y;
    }

    /// Returns the width of the bounds in export units, before loader scaling.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Sets the width of the bounds metadata in export units.
    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    /// Returns the height of the bounds in export units, before loader scaling.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Sets the height of the bounds metadata in export units.
    pub fn set_height(&mut self, height: f32) {
        self.height = height;
    }

    /// Returns the reference size used to scale physics forces, in skeleton units.
    pub fn reference_scale(&self) -> f32 {
        self.reference_scale
    }

    /// Sets the reference size used by physics, in skeleton units.
    pub fn set_reference_scale(&mut self, reference_scale: f32) {
        self.reference_scale = reference_scale;
    }

    /// Returns the exported editor frame rate in frames per second.
    pub fn fps(&self) -> f32 {
        self.fps
    }

    /// Sets the editor frame rate metadata, in frames per second. Runtime timing uses seconds.
    pub fn set_fps(&mut self, fps: f32) {
        self.fps = fps;
    }

    /// Returns the image directory path recorded in the export.
    pub fn images_path(&self) -> &str {
        self.images_path.as_str()
    }

    /// Sets the image directory metadata used by asset tooling.
    pub fn set_images_path(&mut self, images_path: impl Into<String>) {
        self.images_path = images_path.into();
    }

    /// Returns the audio directory path recorded in the export.
    pub fn audio_path(&self) -> &str {
        self.audio_path.as_str()
    }

    /// Sets the audio directory metadata used by asset tooling.
    pub fn set_audio_path(&mut self, audio_path: impl Into<String>) {
        self.audio_path = audio_path.into();
    }

    /// Borrows the bone table in file order, with parents before their children.
    pub fn bones(&self) -> &[BoneData] {
        &self.bones
    }

    /// Borrows the slot table in setup draw order.
    pub fn slots(&self) -> &[SlotData] {
        &self.slots
    }

    /// Borrows the skins in file order.
    pub fn skins(&self) -> &[SkinData] {
        &self.skins
    }

    /// Returns the fallback skin used when the active skin has no matching attachment, if defined.
    pub fn default_skin(&self) -> Option<&SkinData> {
        self.default_skin.and_then(|index| self.skins.get(index))
    }

    /// Sets the default skin to a skin belonging to this [`SkeletonData`].
    ///
    /// Ignores skins bound to a different [`SkeletonData`]; use [`Self::try_set_default_skin`] for
    /// explicit error reporting.
    pub fn set_default_skin(&mut self, default_skin: Option<&SkinData>) {
        let _ = self.try_set_default_skin(default_skin);
    }

    /// Sets the default skin to a skin belonging to this [`SkeletonData`], returning
    /// [`crate::Error::SkeletonDataMismatch`] if `default_skin` belongs to a different skeleton.
    pub fn try_set_default_skin(
        &mut self,
        default_skin: Option<&SkinData>,
    ) -> Result<(), crate::Error> {
        let Some(skin) = default_skin else {
            self.default_skin = None;
            return Ok(());
        };
        if let Some(skin_owner) = skin.skeleton_data_id()
            && skin_owner != self.id
        {
            return Err(crate::Error::SkeletonDataMismatch {
                context: "SkeletonData::try_set_default_skin",
            });
        }
        self.default_skin = self.find_skin_index(skin.name());
        Ok(())
    }

    /// Borrows the shared event definitions in file order.
    pub fn events(&self) -> &[Arc<EventData>] {
        &self.events
    }

    /// Borrows the shared animations in file order.
    pub fn animations(&self) -> &[Arc<Animation>] {
        &self.animations
    }

    /// Returns IK constraint setup data in constraint-table order.
    pub fn ik_constraints(&self) -> &[IkConstraintData] {
        &self.ik_constraints
    }

    /// Returns transform constraint setup data in constraint-table order.
    pub fn transform_constraints(&self) -> &[TransformConstraintData] {
        &self.transform_constraints
    }

    /// Returns path constraint setup data in constraint-table order.
    pub fn path_constraints(&self) -> &[PathConstraintData] {
        &self.path_constraints
    }

    /// Returns physics constraint setup data in constraint-table order.
    pub fn physics_constraints(&self) -> &[PhysicsConstraintData] {
        &self.physics_constraints
    }

    /// Returns slider constraint setup data in constraint-table order.
    pub fn slider_constraints(&self) -> &[SliderConstraintData] {
        &self.slider_constraints
    }

    /// Looks up the index of the first bone matching the name.
    pub fn find_bone_index(&self, name: &str) -> Option<usize> {
        self.bone_index
            .get(name)
            .copied()
            .or_else(|| self.bones.iter().position(|b| b.name == name))
    }

    /// Borrows the first bone definition matching the name.
    pub fn find_bone(&self, name: &str) -> Option<&BoneData> {
        self.find_bone_index(name).and_then(|i| self.bones.get(i))
    }

    /// Looks up the index of the first slot matching the name.
    pub fn find_slot_index(&self, name: &str) -> Option<usize> {
        self.slot_index
            .get(name)
            .copied()
            .or_else(|| self.slots.iter().position(|s| s.name == name))
    }

    /// Borrows the first slot definition matching the name.
    pub fn find_slot(&self, name: &str) -> Option<&SlotData> {
        self.find_slot_index(name).and_then(|i| self.slots.get(i))
    }

    /// Looks up the index of the first skin matching the name.
    pub fn find_skin_index(&self, name: &str) -> Option<usize> {
        self.skin_index
            .get(name)
            .copied()
            .or_else(|| self.skins.iter().position(|s| s.name() == name))
    }

    /// Borrows the first skin matching the name.
    pub fn find_skin(&self, name: &str) -> Option<&SkinData> {
        self.find_skin_index(name).and_then(|i| self.skins.get(i))
    }

    /// Looks up the index of the first event definition matching the name.
    pub fn find_event_index(&self, name: &str) -> Option<usize> {
        self.event_index
            .get(name)
            .copied()
            .or_else(|| self.events.iter().position(|e| e.name() == name))
    }

    /// Borrows the shared event definition matching the name.
    pub fn find_event(&self, name: &str) -> Option<&Arc<EventData>> {
        self.find_event_index(name).and_then(|i| self.events.get(i))
    }

    /// Looks up the index of the first animation matching the name.
    pub fn find_animation_index(&self, name: &str) -> Option<usize> {
        self.animation_index
            .get(name)
            .copied()
            .or_else(|| self.animations.iter().position(|a| a.name == name))
    }

    /// Borrows the shared animation matching the name.
    pub fn find_animation(&self, name: &str) -> Option<&Arc<Animation>> {
        self.find_animation_index(name)
            .and_then(|i| self.animations.get(i))
    }

    /// Looks up a constraint by name in the table for type `T`.
    pub fn find_constraint<T: SkeletonDataConstraintLookup>(&self, name: &str) -> Option<&T> {
        T::find_in(self, name)
    }

    /// Returns all constraints sorted by `order` (matching upstream `SkeletonData::getConstraints`).
    pub fn constraints(&self) -> Vec<ConstraintDataRef<'_>> {
        let mut constraints = Vec::with_capacity(
            self.ik_constraints.len()
                + self.transform_constraints.len()
                + self.path_constraints.len()
                + self.physics_constraints.len()
                + self.slider_constraints.len(),
        );
        constraints.extend(
            self.ik_constraints
                .iter()
                .enumerate()
                .map(|(i, d)| ConstraintDataRef::Ik(i, d)),
        );
        constraints.extend(
            self.transform_constraints
                .iter()
                .enumerate()
                .map(|(i, d)| ConstraintDataRef::Transform(i, d)),
        );
        constraints.extend(
            self.path_constraints
                .iter()
                .enumerate()
                .map(|(i, d)| ConstraintDataRef::Path(i, d)),
        );
        constraints.extend(
            self.physics_constraints
                .iter()
                .enumerate()
                .map(|(i, d)| ConstraintDataRef::Physics(i, d)),
        );
        constraints.extend(
            self.slider_constraints
                .iter()
                .enumerate()
                .map(|(i, d)| ConstraintDataRef::Slider(i, d)),
        );
        constraints.sort_by_key(ConstraintDataRef::order);
        constraints
    }

    /// Appends references to animations driven by slider constraints in constraint-table order.
    pub fn find_slider_animations<'data, 'out>(
        &'data self,
        animations: &'out mut Vec<&'data Arc<Animation>>,
    ) -> &'out mut Vec<&'data Arc<Animation>> {
        animations.extend(
            self.slider_constraints
                .iter()
                .filter_map(|constraint| constraint.animation(self)),
        );
        animations
    }
}

impl Default for SkeletonData {
    fn default() -> Self {
        Self {
            id: SkeletonDataId::next(),
            name: String::new(),
            spine_version: None,
            hash: String::new(),
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            reference_scale: Self::DEFAULT_REFERENCE_SCALE,
            fps: Self::DEFAULT_FPS,
            images_path: String::new(),
            audio_path: String::new(),
            bones: Vec::new(),
            slots: Vec::new(),
            skins: Vec::new(),
            default_skin: None,
            events: Vec::new(),
            animations: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            slider_constraints: Vec::new(),
            bone_index: HashMap::new(),
            slot_index: HashMap::new(),
            skin_index: HashMap::new(),
            event_index: HashMap::new(),
            animation_index: HashMap::new(),
        }
    }
}

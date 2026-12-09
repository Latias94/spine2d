mod bone;
mod cache;
mod ik;
mod path;
mod physics;
mod posed;
mod slider;
mod slot;
mod transform;
pub(crate) mod vertices;

pub use bone::{Bone, BoneLocalPose};
pub use cache::UpdateCacheItem;
pub use ik::{IkConstraint, IkConstraintPose};
pub use path::{PathConstraint, PathConstraintPose};
pub use physics::{Physics, PhysicsConstraint, PhysicsConstraintPose};
pub use slider::{SliderConstraint, SliderConstraintPose};
pub use slot::{Slot, SlotPose};
pub use transform::{TransformConstraint, TransformConstraintPose};

use std::sync::Arc;

use crate::geometry::SkeletonClipper;
use crate::{
    Atlas, AttachmentData, ConstraintDataRef, Error, SkeletonData, SkinConstraintEntry,
    SkinConstraintKind, SkinData,
};
use path::{PathConstraintScratch, estimate_path_attachment_scratch_capacities};
use posed::Posed;

/// Active skin attached to a [`Skeleton`], supporting both named skins from [`SkeletonData`]
/// and runtime mix-and-match custom skins via [`Arc<SkinData>`].
#[derive(Clone, Debug, Default)]
pub enum ActiveSkin {
    /// No explicitly selected skin. Attachment lookup can still use the default skin.
    #[default]
    None,
    /// Skin selected by its index in [`SkeletonData::skins`].
    Named(usize),
    /// Shared runtime skin, such as one assembled from multiple asset skins.
    Custom(Arc<SkinData>),
}

/// Borrowed runtime constraint of any supported kind.
#[derive(Copy, Clone, Debug)]
pub enum ConstraintRef<'a> {
    /// Inverse kinematics solver.
    Ik(&'a IkConstraint),
    /// Transform mapping solver.
    Transform(&'a TransformConstraint),
    /// Path following solver.
    Path(&'a PathConstraint),
    /// Bone physics simulation.
    Physics(&'a PhysicsConstraint),
    /// Animation sampling slider.
    Slider(&'a SliderConstraint),
}

impl ConstraintRef<'_> {
    /// Resolves the constraint's setup data from the supplied skeleton.
    ///
    /// # Panics
    ///
    /// Panics if the constraint's data index is out of range for its table in `skeleton`.
    pub fn data<'a>(&self, skeleton: &'a Skeleton) -> ConstraintDataRef<'a> {
        match self {
            Self::Ik(c) => ConstraintDataRef::Ik(c.data_index, c.data(skeleton)),
            Self::Transform(c) => ConstraintDataRef::Transform(c.data_index, c.data(skeleton)),
            Self::Path(c) => ConstraintDataRef::Path(c.data_index, c.data(skeleton)),
            Self::Physics(c) => ConstraintDataRef::Physics(c.data_index, c.data(skeleton)),
            Self::Slider(c) => ConstraintDataRef::Slider(c.data_index, c.data(skeleton)),
        }
    }

    fn order(&self, data: &SkeletonData) -> i32 {
        match self {
            Self::Ik(c) => data.ik_constraints.get(c.data_index).map_or(0, |d| d.order),
            Self::Transform(c) => data
                .transform_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order),
            Self::Path(c) => data
                .path_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order),
            Self::Physics(c) => data
                .physics_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order),
            Self::Slider(c) => data
                .slider_constraints
                .get(c.data_index)
                .map_or(0, |d| d.order),
        }
    }

    /// Returns whether the referenced constraint is active.
    pub fn is_active(&self) -> bool {
        match self {
            Self::Ik(c) => c.is_active(),
            Self::Transform(c) => c.is_active(),
            Self::Path(c) => c.is_active(),
            Self::Physics(c) => c.is_active(),
            Self::Slider(c) => c.is_active(),
        }
    }
}

/// Mutable runtime constraint borrow paired with its immutable setup data.
#[derive(Debug)]
pub enum ConstraintRefMut<'a> {
    /// Inverse kinematics solver and setup.
    Ik(&'a mut IkConstraint, &'a crate::IkConstraintData),
    /// Transform mapping solver and setup.
    Transform(
        &'a mut TransformConstraint,
        &'a crate::TransformConstraintData,
    ),
    /// Path following solver and setup.
    Path(&'a mut PathConstraint, &'a crate::PathConstraintData),
    /// Bone physics simulation and setup.
    Physics(&'a mut PhysicsConstraint, &'a crate::PhysicsConstraintData),
    /// Animation sampling slider and setup.
    Slider(&'a mut SliderConstraint, &'a crate::SliderConstraintData),
}

impl ConstraintRefMut<'_> {
    /// Borrows the associated setup data and its index in the constraint table.
    pub fn data(&self) -> ConstraintDataRef<'_> {
        match self {
            Self::Ik(c, d) => ConstraintDataRef::Ik(c.data_index, d),
            Self::Transform(c, d) => ConstraintDataRef::Transform(c.data_index, d),
            Self::Path(c, d) => ConstraintDataRef::Path(c.data_index, d),
            Self::Physics(c, d) => ConstraintDataRef::Physics(c.data_index, d),
            Self::Slider(c, d) => ConstraintDataRef::Slider(c.data_index, d),
        }
    }

    /// Returns whether the referenced constraint is active.
    pub fn is_active(&self) -> bool {
        match self {
            Self::Ik(c, _) => c.is_active(),
            Self::Transform(c, _) => c.is_active(),
            Self::Path(c, _) => c.is_active(),
            Self::Physics(c, _) => c.is_active(),
            Self::Slider(c, _) => c.is_active(),
        }
    }
}

struct OrderedConstraintRefMut<'a> {
    order: i32,
    constraint: ConstraintRefMut<'a>,
}

/// Type-specific name lookup for live constraints on [`Skeleton`].
#[doc(hidden)]
pub trait SkeletonConstraintLookup: Sized {
    /// Finds a live constraint in this type's table by its setup name.
    fn find_in<'a>(skeleton: &'a Skeleton, name: &str) -> Option<&'a Self>;
    /// Finds a live constraint by setup name and borrows it mutably.
    fn find_in_mut<'a>(skeleton: &'a mut Skeleton, name: &str) -> Option<&'a mut Self>;
}

macro_rules! impl_skeleton_constraint_lookup {
    ($ty:ty, $field:ident) => {
        impl SkeletonConstraintLookup for $ty {
            fn find_in<'a>(skeleton: &'a Skeleton, name: &str) -> Option<&'a Self> {
                if name.is_empty() {
                    return None;
                }
                skeleton
                    .data
                    .$field
                    .iter()
                    .position(|c| c.name == name)
                    .and_then(|idx| skeleton.$field.get(idx))
            }

            fn find_in_mut<'a>(skeleton: &'a mut Skeleton, name: &str) -> Option<&'a mut Self> {
                if name.is_empty() {
                    return None;
                }
                let idx = skeleton.data.$field.iter().position(|c| c.name == name)?;
                skeleton.$field.get_mut(idx)
            }
        }
    };
}

impl_skeleton_constraint_lookup!(IkConstraint, ik_constraints);
impl_skeleton_constraint_lookup!(TransformConstraint, transform_constraints);
impl_skeleton_constraint_lookup!(PathConstraint, path_constraints);
impl_skeleton_constraint_lookup!(PhysicsConstraint, physics_constraints);
impl_skeleton_constraint_lookup!(SliderConstraint, slider_constraints);

pub(super) fn atan2_degrees(y: f32, x: f32) -> f32 {
    atan2_radians(y, x) * (180.0f32 / std::f32::consts::PI)
}

pub(super) fn degrees_to_radians(degrees: f32) -> f32 {
    degrees * (std::f32::consts::PI / 180.0f32)
}

pub(super) fn atan2_radians(y: f32, x: f32) -> f32 {
    (y as f64).atan2(x as f64) as f32
}

pub(super) fn sqrt_f32(v: f32) -> f32 {
    (v as f64).sqrt() as f32
}

pub(super) fn acos_f32(v: f32) -> f32 {
    (v as f64).acos() as f32
}

pub(super) fn sin_f32(v: f32) -> f32 {
    (v as f64).sin() as f32
}

pub(super) fn cos_f32(v: f32) -> f32 {
    (v as f64).cos() as f32
}

impl crate::PointAttachmentData {
    /// Transforms this point into world coordinates using the supplied slot bone's current
    /// transform.
    pub fn compute_world_position(&self, bone: &Bone) -> [f32; 2] {
        [
            bone.a * self.x + bone.b * self.y + bone.world_x,
            bone.c * self.x + bone.d * self.y + bone.world_y,
        ]
    }

    /// Transforms this point's orientation into a world angle in degrees.
    pub fn compute_world_rotation(&self, bone: &Bone) -> f32 {
        let r = self.rotation.to_radians();
        let cos = cos_f32(r);
        let sin = sin_f32(r);
        let x = cos * bone.a + sin * bone.b;
        let y = cos * bone.c + sin * bone.d;
        atan2_degrees(y, x)
    }
}

impl AttachmentData {
    /// Computes world vertices for vertex-bearing attachments using the current skeleton pose.
    pub fn compute_world_vertices(
        &self,
        skeleton: &Skeleton,
        slot_index: usize,
    ) -> Option<Vec<f32>> {
        let vertices = match self {
            Self::Mesh(a) => &a.geometry.vertices,
            Self::Path(a) => &a.vertices,
            Self::BoundingBox(a) => &a.vertices,
            Self::Clipping(a) => &a.vertices,
            Self::Region(_) | Self::Point(_) => return None,
        };
        let len = vertices.world_vertices_len();
        if len == 0 {
            return Some(Vec::new());
        }
        let mut out = vec![0.0f32; len];
        vertices::compute_attachment_world_vertices(
            skeleton, slot_index, vertices, 0, len, &mut out, 0, 2,
        );
        Some(out)
    }
}

fn include_flat_vertices_in_bounds(
    vertices: &[f32],
    min_x: &mut f32,
    min_y: &mut f32,
    max_x: &mut f32,
    max_y: &mut f32,
    has_vertices: &mut bool,
) {
    let (pts, _) = vertices.as_chunks::<2>();
    for &[x, y] in pts {
        *has_vertices = true;
        *min_x = (*min_x).min(x);
        *min_y = (*min_y).min(y);
        *max_x = (*max_x).max(x);
        *max_y = (*max_y).max(y);
    }
}

/// Mutable pose and constraint state for one instance of shared [`SkeletonData`].
///
/// Each frame, apply the animation pose, call [`Self::update`] to advance physics time, then call
/// [`Self::update_world_transform`] with [`Physics::Update`]. See the crate's
/// [animation example](crate#play-an-animation) for the complete order.
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub(crate) data: Arc<SkeletonData>,
    pub(crate) bones: Vec<Bone>,
    bone_children: Vec<Vec<usize>>,
    pub(crate) slots: Vec<Slot>,
    pub(crate) draw_order: Posed<Vec<usize>>,
    active_skin: ActiveSkin,
    pub(crate) color: [f32; 4],
    wind_x: f32,
    wind_y: f32,
    gravity_x: f32,
    gravity_y: f32,
    pub(crate) ik_constraints: Vec<IkConstraint>,
    pub(crate) transform_constraints: Vec<TransformConstraint>,
    pub(crate) path_constraints: Vec<PathConstraint>,
    pub(crate) physics_constraints: Vec<PhysicsConstraint>,
    pub(crate) slider_constraints: Vec<SliderConstraint>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) scale_x: f32,
    pub(crate) scale_y: f32,
    /// Per-instance Y-down coordinate flag (replaces the process-global `static Y_DOWN`).
    y_down: bool,
    pub(crate) time: f32,
    update_epoch: u32,
    update_cache: Vec<UpdateCacheItem>,
    path_constraint_scratch: Vec<PathConstraintScratch>,
    /// Reusable scratch mask for `DrawOrderFolderTimeline` (zero per-frame heap allocation).
    pub(crate) draw_order_folder_mask: Vec<bool>,
    /// Reusable iterative stack for U1 `reset_world_children_if_updated` (zero alloc & stack-safe).
    pub(crate) world_reset_stack: Vec<usize>,
}

impl Skeleton {
    /// Creates an independent instance in the setup pose from shared skeleton data.
    /// Call [`Self::update_world_transform`] to compute its first world pose.
    pub fn new(data: Arc<SkeletonData>) -> Self {
        let bones = data
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| Bone::from_data(i, b))
            .collect::<Vec<_>>();
        let bone_children = build_bone_children_indices(&bones);
        let slots = data
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| Slot::from_data(i, s))
            .collect::<Vec<_>>();
        let slot_count = slots.len();
        let draw_order = Posed::new((0..slot_count).collect::<Vec<_>>());

        let ik_constraints = data
            .ik_constraints
            .iter()
            .enumerate()
            .map(|(i, c)| IkConstraint::from_data(i, c))
            .collect::<Vec<_>>();
        let transform_constraints = data
            .transform_constraints
            .iter()
            .enumerate()
            .map(|(i, c)| TransformConstraint::from_data(i, c))
            .collect::<Vec<_>>();
        let path_constraints = data
            .path_constraints
            .iter()
            .enumerate()
            .map(|(i, c)| PathConstraint::from_data(i, c))
            .collect::<Vec<_>>();
        let physics_constraints = data
            .physics_constraints
            .iter()
            .enumerate()
            .map(|(i, c)| PhysicsConstraint::from_data(i, c))
            .collect::<Vec<_>>();
        let slider_constraints = data
            .slider_constraints
            .iter()
            .enumerate()
            .map(|(i, c)| SliderConstraint::from_data(i, c, data.as_ref()))
            .collect::<Vec<_>>();

        let path_constraint_scratch = data
            .path_constraints
            .iter()
            .map(|c| {
                let bone_count = c.bones.len();
                let spaces_count = bone_count + 1;
                let (max_world_floats, max_curves) =
                    estimate_path_attachment_scratch_capacities(&data, c.target);
                let mut scratch = PathConstraintScratch::default();
                scratch.spaces.reserve(spaces_count);
                scratch.lengths.reserve(bone_count);
                scratch.positions.reserve(spaces_count * 3 + 2);
                scratch.world.reserve(max_world_floats);
                scratch.curves.reserve(max_curves);
                scratch
            })
            .collect::<Vec<_>>();

        let mut out = Self {
            data,
            bones,
            bone_children,
            slots,
            draw_order,
            active_skin: ActiveSkin::None,
            color: [1.0, 1.0, 1.0, 1.0],
            wind_x: 1.0,
            wind_y: 0.0,
            gravity_x: 0.0,
            gravity_y: 1.0,
            ik_constraints,
            transform_constraints,
            path_constraints,
            physics_constraints,
            slider_constraints,
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            y_down: false,
            time: 0.0,
            update_epoch: 0,
            update_cache: Vec::new(),
            path_constraint_scratch,
            draw_order_folder_mask: vec![false; slot_count],
            world_reset_stack: Vec::new(),
        };
        out.setup_pose();
        out.update_cache();
        out
    }

    /// Borrows the shared setup data used by this skeleton.
    pub fn data(&self) -> &SkeletonData {
        self.data.as_ref()
    }

    /// Borrows the asset pointer for sharing the same setup data with another instance.
    pub fn data_arc(&self) -> &Arc<SkeletonData> {
        &self.data
    }

    /// Returns the runtime bones in skeleton data order.
    pub fn bones(&self) -> &[Bone] {
        &self.bones
    }

    /// Borrows the runtime bones mutably in skeleton data order.
    pub fn bones_mut(&mut self) -> &mut [Bone] {
        &mut self.bones
    }

    /// Returns the first bone, if the skeleton has any bones.
    pub fn root_bone(&self) -> Option<&Bone> {
        self.bones.first()
    }

    /// Finds the runtime instance of the named bone.
    pub fn find_bone(&self, name: &str) -> Option<&Bone> {
        let idx = self.data.find_bone_index(name)?;
        self.bones.get(idx)
    }

    /// Finds the named bone for local pose edits.
    pub fn find_bone_mut(&mut self, name: &str) -> Option<&mut Bone> {
        let idx = self.data.find_bone_index(name)?;
        self.bones.get_mut(idx)
    }

    /// Returns the runtime slots in skeleton data order. See [`Self::draw_order`] for render order.
    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// Borrows the runtime slots mutably in skeleton data order.
    pub fn slots_mut(&mut self) -> &mut [Slot] {
        &mut self.slots
    }

    /// Finds the runtime instance of the named slot.
    pub fn find_slot(&self, name: &str) -> Option<&Slot> {
        let idx = self.data.find_slot_index(name)?;
        self.slots.get(idx)
    }

    /// Finds the named slot for pose edits.
    pub fn find_slot_mut(&mut self, name: &str) -> Option<&mut Slot> {
        let idx = self.data.find_slot_index(name)?;
        self.slots.get_mut(idx)
    }

    /// Applied draw order used for rendering (matches C++ `DrawOrder::getAppliedPose()`).
    pub fn draw_order(&self) -> &[usize] {
        self.draw_order.applied()
    }

    /// Unconstrained raw draw order set by animations or application code.
    pub fn draw_order_pose(&self) -> &[usize] {
        self.draw_order.raw()
    }

    /// Borrows the unconstrained order mutably. Supply a permutation of setup slot indices.
    pub fn draw_order_pose_mut(&mut self) -> &mut [usize] {
        self.draw_order.raw_mut()
    }

    pub(crate) fn draw_order_target_mut(&mut self, applied_pose: bool) -> &mut Vec<usize> {
        self.draw_order.get_mut(applied_pose)
    }

    pub(crate) fn active_skin_ref(&self) -> Option<&SkinData> {
        match &self.active_skin {
            ActiveSkin::None => None,
            ActiveSkin::Named(idx) => self.data.skins.get(*idx),
            ActiveSkin::Custom(skin) => Some(skin.as_ref()),
        }
    }

    pub(crate) fn fallback_default_skin_ref(&self) -> Option<&SkinData> {
        match &self.active_skin {
            ActiveSkin::Named(idx) if Some(*idx) == self.data.default_skin => None,
            _ => self.data.default_skin(),
        }
    }

    /// Borrows the explicitly selected skin, if any.
    pub fn skin(&self) -> Option<&SkinData> {
        self.active_skin_ref()
    }

    /// Returns the skin selection as an asset index, custom skin, or empty selection.
    pub fn active_skin(&self) -> &ActiveSkin {
        &self.active_skin
    }

    /// Returns the RGBA tint multiplier applied across the skeleton's draw batches.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the skeleton-wide RGBA tint mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    /// Sets the skeleton-wide RGBA tint multiplier.
    pub fn set_color(&mut self, color: [f32; 4]) {
        self.color = color;
    }

    /// Returns whether the skeleton uses a downward-positive Y axis.
    pub fn is_y_down(&self) -> bool {
        self.y_down
    }

    /// Selects the Y-axis convention used by subsequent world transform updates.
    pub fn set_y_down(&mut self, y_down: bool) {
        self.y_down = y_down;
    }

    /// Returns the skeleton's X translation in world units.
    pub fn x(&self) -> f32 {
        self.x
    }

    /// Sets the skeleton's X translation for subsequent world transform updates.
    pub fn set_x(&mut self, x: f32) {
        self.x = x;
    }

    /// Returns the skeleton's Y translation in world units.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// Sets the skeleton's Y translation for subsequent world transform updates.
    pub fn set_y(&mut self, y: f32) {
        self.y = y;
    }

    /// Returns the skeleton's `(x, y)` translation in world units.
    pub fn position(&self) -> (f32, f32) {
        (self.x, self.y)
    }

    /// Sets both components of the skeleton's world translation.
    pub fn set_position(&mut self, x: f32, y: f32) {
        self.x = x;
        self.y = y;
    }

    /// Returns the skeleton-wide X scale multiplier.
    pub fn scale_x(&self) -> f32 {
        self.scale_x
    }

    /// Sets the skeleton-wide X scale multiplier.
    pub fn set_scale_x(&mut self, scale_x: f32) {
        self.scale_x = scale_x;
    }

    /// Effective Y scale (`-scale_y` when [`Self::is_y_down`] is `true`), matching upstream
    /// `Skeleton::getScaleY()`.
    pub fn scale_y(&self) -> f32 {
        self.effective_scale_y()
    }

    /// Raw stored `scale_y` prior to Y-down negation.
    pub fn raw_scale_y(&self) -> f32 {
        self.scale_y
    }

    /// Sets the stored Y scale multiplier before any Y-down sign change.
    pub fn set_scale_y(&mut self, scale_y: f32) {
        self.scale_y = scale_y;
    }

    /// Sets both scale multipliers before applying the Y-axis convention.
    pub fn set_scale(&mut self, scale_x: f32, scale_y: f32) {
        self.scale_x = scale_x;
        self.scale_y = scale_y;
    }

    #[inline]
    pub(crate) fn effective_scale_y(&self) -> f32 {
        self.scale_y * if self.y_down { -1.0 } else { 1.0 }
    }

    /// Returns the skeleton's physics clock in seconds.
    pub fn time(&self) -> f32 {
        self.time
    }

    /// Sets the physics clock in seconds. Use [`Physics::Reset`] to also reset simulation state.
    pub fn set_time(&mut self, time: f32) {
        self.time = time;
    }

    /// Advances the physics clock by `delta` seconds for the next world transform update.
    pub fn update(&mut self, delta: f32) {
        self.time += delta;
    }

    /// Returns the X component of the shared wind vector.
    pub fn wind_x(&self) -> f32 {
        self.wind_x
    }

    /// Sets the X component of the shared wind vector.
    pub fn set_wind_x(&mut self, v: f32) {
        self.wind_x = v;
    }

    /// Returns the Y component of the shared wind vector.
    pub fn wind_y(&self) -> f32 {
        self.wind_y
    }

    /// Sets the Y component of the shared wind vector.
    pub fn set_wind_y(&mut self, v: f32) {
        self.wind_y = v;
    }

    /// Returns the X component of the shared gravity vector.
    pub fn gravity_x(&self) -> f32 {
        self.gravity_x
    }

    /// Sets the X component of the shared gravity vector.
    pub fn set_gravity_x(&mut self, v: f32) {
        self.gravity_x = v;
    }

    /// Returns the Y component of the shared gravity vector.
    pub fn gravity_y(&self) -> f32 {
        self.gravity_y
    }

    /// Sets the Y component of the shared gravity vector.
    pub fn set_gravity_y(&mut self, v: f32) {
        self.gravity_y = v;
    }

    /// Passes an external translation delta in skeleton units to all physics constraints.
    pub fn physics_translate(&mut self, x: f32, y: f32) {
        for c in &mut self.physics_constraints {
            c.translate(x, y);
        }
    }

    /// Passes a rotation in degrees about world point `(x, y)` to all physics constraints.
    pub fn physics_rotate(&mut self, x: f32, y: f32, degrees: f32) {
        for c in &mut self.physics_constraints {
            c.rotate(x, y, degrees);
        }
    }

    /// Returns live IK constraints in their setup table order.
    pub fn ik_constraints(&self) -> &[IkConstraint] {
        &self.ik_constraints
    }

    /// Borrows live IK constraints mutably in their setup table order.
    pub fn ik_constraints_mut(&mut self) -> &mut [IkConstraint] {
        &mut self.ik_constraints
    }

    /// Returns live transform constraints in their setup table order.
    pub fn transform_constraints(&self) -> &[TransformConstraint] {
        &self.transform_constraints
    }

    /// Borrows live transform constraints mutably in their setup table order.
    pub fn transform_constraints_mut(&mut self) -> &mut [TransformConstraint] {
        &mut self.transform_constraints
    }

    /// Returns live path constraints in their setup table order.
    pub fn path_constraints(&self) -> &[PathConstraint] {
        &self.path_constraints
    }

    /// Borrows live path constraints mutably in their setup table order.
    pub fn path_constraints_mut(&mut self) -> &mut [PathConstraint] {
        &mut self.path_constraints
    }

    /// Returns live physics constraints in their setup table order.
    pub fn physics_constraints(&self) -> &[PhysicsConstraint] {
        &self.physics_constraints
    }

    /// Borrows live physics constraints mutably in their setup table order.
    pub fn physics_constraints_mut(&mut self) -> &mut [PhysicsConstraint] {
        &mut self.physics_constraints
    }

    /// Returns live slider constraints in their setup table order.
    pub fn slider_constraints(&self) -> &[SliderConstraint] {
        &self.slider_constraints
    }

    /// Borrows live slider constraints mutably in their setup table order.
    pub fn slider_constraints_mut(&mut self) -> &mut [SliderConstraint] {
        &mut self.slider_constraints
    }

    /// Looks up a runtime constraint by name in the table for `T`.
    pub fn find_constraint<T: SkeletonConstraintLookup>(&self, name: &str) -> Option<&T> {
        T::find_in(self, name)
    }

    /// Looks up a runtime constraint by name for mutation in the table for `T`.
    pub fn find_constraint_mut<T: SkeletonConstraintLookup>(
        &mut self,
        name: &str,
    ) -> Option<&mut T> {
        T::find_in_mut(self, name)
    }

    /// Collects borrowed constraints of all kinds, sorted by evaluation order.
    pub fn constraints(&self) -> Vec<ConstraintRef<'_>> {
        let mut constraints = Vec::with_capacity(
            self.ik_constraints.len()
                + self.transform_constraints.len()
                + self.path_constraints.len()
                + self.physics_constraints.len()
                + self.slider_constraints.len(),
        );
        constraints.extend(self.ik_constraints.iter().map(ConstraintRef::Ik));
        constraints.extend(
            self.transform_constraints
                .iter()
                .map(ConstraintRef::Transform),
        );
        constraints.extend(self.path_constraints.iter().map(ConstraintRef::Path));
        constraints.extend(self.physics_constraints.iter().map(ConstraintRef::Physics));
        constraints.extend(self.slider_constraints.iter().map(ConstraintRef::Slider));
        constraints.sort_by_key(|c| c.order(self.data.as_ref()));
        constraints
    }

    /// Collects mutable constraint borrows paired with their setup data, sorted by evaluation
    /// order.
    pub fn constraints_mut(&mut self) -> Vec<ConstraintRefMut<'_>> {
        let data = self.data.as_ref();
        let mut constraints = Vec::with_capacity(
            self.ik_constraints.len()
                + self.transform_constraints.len()
                + self.path_constraints.len()
                + self.physics_constraints.len()
                + self.slider_constraints.len(),
        );
        constraints.extend(self.ik_constraints.iter_mut().map(|c| {
            let d = &data.ik_constraints[c.data_index];
            OrderedConstraintRefMut {
                order: d.order,
                constraint: ConstraintRefMut::Ik(c, d),
            }
        }));
        constraints.extend(self.transform_constraints.iter_mut().map(|c| {
            let d = &data.transform_constraints[c.data_index];
            OrderedConstraintRefMut {
                order: d.order,
                constraint: ConstraintRefMut::Transform(c, d),
            }
        }));
        constraints.extend(self.path_constraints.iter_mut().map(|c| {
            let d = &data.path_constraints[c.data_index];
            OrderedConstraintRefMut {
                order: d.order,
                constraint: ConstraintRefMut::Path(c, d),
            }
        }));
        constraints.extend(self.physics_constraints.iter_mut().map(|c| {
            let d = &data.physics_constraints[c.data_index];
            OrderedConstraintRefMut {
                order: d.order,
                constraint: ConstraintRefMut::Physics(c, d),
            }
        }));
        constraints.extend(self.slider_constraints.iter_mut().map(|c| {
            let d = &data.slider_constraints[c.data_index];
            OrderedConstraintRefMut {
                order: d.order,
                constraint: ConstraintRefMut::Slider(c, d),
            }
        }));
        constraints.sort_by_key(|entry| entry.order);
        constraints.into_iter().map(|e| e.constraint).collect()
    }

    /// Rebuilds the world update order and recomputes active items from the current skin and
    /// targets.
    /// Call after editing runtime constraint dependencies. Skin changes rebuild it automatically.
    pub fn update_cache(&mut self) {
        for (i, bone) in self.bones.iter_mut().enumerate() {
            let required = self.data.bones.get(i).is_some_and(|b| b.skin_required);
            bone.active = !required;
        }

        let active_skin_clone = self.active_skin.clone();
        let skin = match &active_skin_clone {
            ActiveSkin::None => None,
            ActiveSkin::Named(idx) => self.data.skins.get(*idx),
            ActiveSkin::Custom(s) => Some(s.as_ref()),
        };

        if let Some(skin) = skin {
            for &bone_index in &skin.bones {
                let mut cur = Some(bone_index);
                while let Some(i) = cur {
                    if i >= self.bones.len() {
                        break;
                    }
                    self.bones[i].active = true;
                    cur = self.bones[i].parent;
                }
            }
        }

        let skin_has = |kind: SkinConstraintKind, idx: usize| -> bool {
            skin.is_some_and(|s| s.constraints.contains(&SkinConstraintEntry::new(kind, idx)))
        };

        for c in &mut self.ik_constraints {
            let skin_req = self
                .data
                .ik_constraints
                .get(c.data_index)
                .is_some_and(|d| d.skin_required);
            let target_active = self.bones.get(c.target).is_some_and(|b| b.active);
            c.active =
                target_active && (!skin_req || skin_has(SkinConstraintKind::Ik, c.data_index));
        }
        for c in &mut self.transform_constraints {
            let skin_req = self
                .data
                .transform_constraints
                .get(c.data_index)
                .is_some_and(|d| d.skin_required);
            let source_active = self.bones.get(c.source).is_some_and(|b| b.active);
            c.active = source_active
                && (!skin_req || skin_has(SkinConstraintKind::Transform, c.data_index));
        }
        for c in &mut self.path_constraints {
            let skin_req = self
                .data
                .path_constraints
                .get(c.data_index)
                .is_some_and(|d| d.skin_required);
            let target_active = self
                .slots
                .get(c.target)
                .and_then(|s| self.bones.get(s.bone))
                .is_some_and(|b| b.active);
            c.active =
                target_active && (!skin_req || skin_has(SkinConstraintKind::Path, c.data_index));
        }
        for c in &mut self.physics_constraints {
            let skin_req = self
                .data
                .physics_constraints
                .get(c.data_index)
                .is_some_and(|d| d.skin_required);
            let bone_active = self.bones.get(c.bone).is_some_and(|b| b.active);
            c.active =
                bone_active && (!skin_req || skin_has(SkinConstraintKind::Physics, c.data_index));
        }
        for c in &mut self.slider_constraints {
            let skin_req = self
                .data
                .slider_constraints
                .get(c.data_index)
                .is_some_and(|d| d.skin_required);
            let source_active = match c.bone {
                None => true,
                Some(i) => self.bones.get(i).is_some_and(|b| b.active),
            };
            c.active =
                source_active && (!skin_req || skin_has(SkinConstraintKind::Slider, c.data_index));
        }

        let built = cache::rebuild_update_cache(self);
        self.update_cache = built.update_cache;

        for (bone, constrained) in self.bones.iter_mut().zip(built.constrained_bones) {
            bone.set_pose_constrained(constrained);
        }
        for (slot, constrained) in self.slots.iter_mut().zip(built.constrained_slots) {
            slot.set_pose_constrained(constrained);
        }
        self.draw_order
            .set_constrained(built.constrained_draw_order);
        for (c, constrained) in self.ik_constraints.iter_mut().zip(built.constrained_ik) {
            c.set_pose_constrained(constrained);
        }
        for (c, constrained) in self
            .transform_constraints
            .iter_mut()
            .zip(built.constrained_transform)
        {
            c.set_pose_constrained(constrained);
        }
        for (c, constrained) in self.path_constraints.iter_mut().zip(built.constrained_path) {
            c.set_pose_constrained(constrained);
        }
        for (c, constrained) in self
            .physics_constraints
            .iter_mut()
            .zip(built.constrained_physics)
        {
            c.set_pose_constrained(constrained);
        }
        for (c, constrained) in self
            .slider_constraints
            .iter_mut()
            .zip(built.constrained_slider)
        {
            c.set_pose_constrained(constrained);
        }
    }

    /// Returns the ordered bone and constraint operations used by [`Self::update_world_transform`].
    pub fn update_cache_items(&self) -> &[UpdateCacheItem] {
        &self.update_cache
    }

    /// Sets the active skin by name from [`SkeletonData::skins`] and refreshes the update order.
    /// Returns [`Error::UnknownSkin`] if the name is absent.
    pub fn set_skin(&mut self, skin_name: &str) -> Result<(), Error> {
        let Some(new_idx) = self.data.find_skin_index(skin_name) else {
            return Err(Error::UnknownSkin {
                name: skin_name.to_string(),
            });
        };
        if matches!(self.active_skin, ActiveSkin::Named(idx) if idx == new_idx) {
            return Ok(());
        }
        self.apply_skin_transition(ActiveSkin::Named(new_idx));
        Ok(())
    }

    /// Clears the active skin (falling back to the default skin for attachment lookups).
    pub fn clear_skin(&mut self) {
        if matches!(self.active_skin, ActiveSkin::None) {
            return;
        }
        self.apply_skin_transition(ActiveSkin::None);
    }

    /// Activates a shared runtime skin assembled with methods such as [`SkinData::add_skin`].
    ///
    /// Rejects skins bound to a different [`crate::SkeletonDataId`].
    pub fn set_custom_skin(&mut self, skin: Arc<SkinData>) -> Result<(), Error> {
        if let Some(id) = skin.skeleton_data_id()
            && id != self.data.id()
        {
            return Err(Error::SkeletonDataMismatch {
                context: "Skeleton::set_custom_skin",
            });
        }
        if matches!(&self.active_skin, ActiveSkin::Custom(cur) if Arc::ptr_eq(cur, &skin)) {
            return Ok(());
        }
        self.apply_skin_transition(ActiveSkin::Custom(skin));
        Ok(())
    }

    fn apply_skin_transition(&mut self, new_active: ActiveSkin) {
        let old_active = std::mem::replace(&mut self.active_skin, new_active);

        let new_skin_opt: Option<(Arc<str>, &SkinData)> = match &self.active_skin {
            ActiveSkin::None => None,
            ActiveSkin::Named(idx) => self
                .data
                .skins
                .get(*idx)
                .map(|s| (Arc::clone(s.name_arc()), s)),
            ActiveSkin::Custom(s) => Some((Arc::clone(s.name_arc()), s.as_ref())),
        };

        match old_active {
            ActiveSkin::None => {
                // Switching from no skin to a skin: apply setup attachment names from the new skin.
                if let Some((new_skin_name, new_skin)) = new_skin_opt {
                    let data = Arc::clone(&self.data);
                    for slot_index in 0..self.slots.len() {
                        let Some(setup_name) = data
                            .slots
                            .get(slot_index)
                            .and_then(|s| s.attachment_name_arc())
                        else {
                            continue;
                        };
                        if let Some(att) = new_skin.attachment_arc(slot_index, setup_name) {
                            let att = Arc::clone(att);
                            self.slots[slot_index].pose_mut().set_attachment_resolved(
                                Some(att),
                                Some(Arc::clone(setup_name)),
                                Some(Arc::clone(&new_skin_name)),
                            );
                        }
                    }
                }
            }
            old_skin_state => {
                // Switching skin -> skin: upstream `Skin::attachAll` replaces attachments that
                // came from the old skin with same-placeholder attachments from the new skin.
                let old_skin_ref: Option<&SkinData> = match &old_skin_state {
                    ActiveSkin::None => None,
                    ActiveSkin::Named(idx) => self.data.skins.get(*idx),
                    ActiveSkin::Custom(s) => Some(s.as_ref()),
                };
                if let (Some(old_skin), Some((new_skin_name, new_skin))) =
                    (old_skin_ref, new_skin_opt)
                {
                    for entry in old_skin.attachments() {
                        let slot_index = entry.slot_index();
                        if slot_index >= self.slots.len() {
                            continue;
                        }
                        let matches_old =
                            self.slots[slot_index].pose().attachment().is_some_and(|a| {
                                a.attachment_id() == entry.attachment().attachment_id()
                            });
                        if !matches_old {
                            continue;
                        }
                        if let Some(new_att) =
                            new_skin.attachment_arc(slot_index, entry.placeholder())
                        {
                            let new_att = Arc::clone(new_att);
                            let key = Arc::<str>::from(entry.placeholder());
                            self.slots[slot_index].pose_mut().set_attachment_resolved(
                                Some(new_att),
                                Some(key),
                                Some(Arc::clone(&new_skin_name)),
                            );
                        }
                    }
                }
            }
        }

        self.update_cache();
    }

    /// Restores bone, constraint, and slot pose values and draw order to the setup pose.
    pub fn setup_pose(&mut self) {
        self.setup_pose_bones();
        self.setup_pose_slots();
    }

    /// Restores local bone transforms and constraint pose parameters to their setup values.
    pub fn setup_pose_bones(&mut self) {
        for (i, bone) in self.bones.iter_mut().enumerate() {
            let Some(data) = self.data.bones.get(i) else {
                continue;
            };
            *bone.pose_mut() = BoneLocalPose::from_data(data);
            bone.reset_constrained_pose();
        }
        for c in &mut self.ik_constraints {
            if let Some(d) = self.data.ik_constraints.get(c.data_index) {
                *c.pose_mut() = IkConstraintPose::from_data(d);
                c.reset_constrained_pose();
            }
        }
        for c in &mut self.transform_constraints {
            if let Some(d) = self.data.transform_constraints.get(c.data_index) {
                *c.pose_mut() = TransformConstraintPose::from_data(d);
                c.reset_constrained_pose();
            }
        }
        for c in &mut self.path_constraints {
            if let Some(d) = self.data.path_constraints.get(c.data_index) {
                *c.pose_mut() = PathConstraintPose::from_data(d);
                c.reset_constrained_pose();
            }
        }
        for c in &mut self.physics_constraints {
            if let Some(d) = self.data.physics_constraints.get(c.data_index) {
                *c.pose_mut() = PhysicsConstraintPose::from_data(d);
                c.reset_constrained_pose();
            }
        }
        let data = Arc::clone(&self.data);
        for c in &mut self.slider_constraints {
            c.setup_pose(data.as_ref());
        }
    }

    /// Restores slot tints, setup attachments, and draw order using the current skin and default
    /// fallback.
    pub fn setup_pose_slots(&mut self) {
        let active_skin_clone = self.active_skin.clone();
        let data = Arc::clone(&self.data);

        let resolve_for_setup =
            |slot_index: usize, key: &str| -> Option<(Arc<AttachmentData>, Arc<str>)> {
                match &active_skin_clone {
                    ActiveSkin::Named(idx) => {
                        if let Some(s) = data.skins.get(*idx)
                            && let Some(a) = s.attachment_arc(slot_index, key)
                        {
                            return Some((Arc::clone(a), Arc::clone(s.name_arc())));
                        }
                        if Some(*idx) != data.default_skin
                            && let Some(def) = data.default_skin()
                            && let Some(a) = def.attachment_arc(slot_index, key)
                        {
                            return Some((Arc::clone(a), Arc::clone(def.name_arc())));
                        }
                        None
                    }
                    ActiveSkin::Custom(s) => {
                        if let Some(a) = s.attachment_arc(slot_index, key) {
                            return Some((Arc::clone(a), Arc::clone(s.name_arc())));
                        }
                        if let Some(def) = data.default_skin()
                            && let Some(a) = def.attachment_arc(slot_index, key)
                        {
                            return Some((Arc::clone(a), Arc::clone(def.name_arc())));
                        }
                        None
                    }
                    ActiveSkin::None => data.default_skin().and_then(|def| {
                        def.attachment_arc(slot_index, key)
                            .map(|a| (Arc::clone(a), Arc::clone(def.name_arc())))
                    }),
                }
            };

        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(slot_data) = data.slots.get(i) else {
                continue;
            };
            let pose = slot.pose_mut();
            pose.color = slot_data.setup_pose.color;
            pose.has_dark = slot_data.setup_pose.has_dark;
            pose.dark_color = slot_data.setup_pose.dark_color;
            pose.sequence_index = slot_data.setup_pose.sequence_index;
            pose.deform.clear();

            match slot_data.attachment_name_arc() {
                None => {
                    let had_attachment =
                        pose.attachment.is_some() || pose.attachment_name.is_some();
                    pose.attachment = None;
                    pose.attachment_name = None;
                    pose.attachment_skin = None;
                    if had_attachment {
                        pose.sequence_index = -1;
                    }
                }
                Some(name) => {
                    if let Some((att, skin_name)) = resolve_for_setup(i, name) {
                        // Upstream `Slot::setToSetupPose` forces `_attachment = NULL` first so
                        // `sequence_index` resets to `-1` even if the same attachment was set.
                        pose.attachment = Some(att);
                        pose.attachment_name = Some(Arc::clone(name));
                        pose.attachment_skin = Some(skin_name);
                        pose.sequence_index = -1;
                    } else {
                        pose.attachment = None;
                        pose.attachment_name = None;
                        pose.attachment_skin = None;
                        pose.sequence_index = 0;
                    }
                }
            }
            slot.reset_constrained_pose();
        }

        let draw = self.draw_order.raw_mut();
        draw.clear();
        draw.extend(0..self.slots.len());
        self.draw_order.reset_constrained();
    }

    /// Resolves an attachment for `slot_index` and `attachment_name` from the active skin
    /// (falling back to the default skin).
    pub fn attachment(&self, slot_index: usize, attachment_name: &str) -> Option<&AttachmentData> {
        if attachment_name.is_empty() {
            return None;
        }
        if let Some(skin) = self.active_skin_ref()
            && let Some(att) = skin.attachment(slot_index, attachment_name)
        {
            return Some(att);
        }
        if let Some(def) = self.fallback_default_skin_ref()
            && let Some(att) = def.attachment(slot_index, attachment_name)
        {
            return Some(att);
        }
        None
    }

    pub(crate) fn resolve_attachment_arc(
        &self,
        slot_index: usize,
        attachment_name: &str,
    ) -> Option<(Arc<AttachmentData>, Arc<str>)> {
        if attachment_name.is_empty() {
            return None;
        }
        if let Some(skin) = self.active_skin_ref()
            && let Some(att) = skin.attachment_arc(slot_index, attachment_name)
        {
            return Some((Arc::clone(att), Arc::clone(skin.name_arc())));
        }
        if let Some(def) = self.fallback_default_skin_ref()
            && let Some(att) = def.attachment_arc(slot_index, attachment_name)
        {
            return Some((Arc::clone(att), Arc::clone(def.name_arc())));
        }
        None
    }

    /// Resolves an attachment by slot name and placeholder, checking the active skin then the
    /// default.
    pub fn attachment_by_slot_name(
        &self,
        slot_name: &str,
        attachment_name: &str,
    ) -> Option<&AttachmentData> {
        let slot_index = self.data.find_slot_index(slot_name)?;
        self.attachment(slot_index, attachment_name)
    }

    /// Resolves a placeholder against the active and default skins and sets it on the named slot.
    ///
    /// `None`, an empty name, or an unresolved placeholder clears the slot. Returns
    /// [`Error::UnknownSlot`] if `slot_name` does not exist.
    pub fn set_attachment(
        &mut self,
        slot_name: &str,
        attachment_name: Option<&str>,
    ) -> Result<(), Error> {
        let Some(slot_index) = self.data.find_slot_index(slot_name) else {
            return Err(Error::UnknownSlot {
                name: slot_name.to_string(),
            });
        };
        let key = attachment_name.filter(|s| !s.is_empty());
        self.set_slot_attachment_by_index(slot_index, key.map(Arc::<str>::from), false);
        Ok(())
    }

    /// Zero-allocation internal attachment setter used by `AttachmentTimeline` & `AnimationState`.
    pub(crate) fn set_slot_attachment_by_index(
        &mut self,
        slot_index: usize,
        attachment_name: Option<Arc<str>>,
        applied_pose: bool,
    ) {
        if slot_index >= self.slots.len() {
            return;
        }
        let Some(name) = attachment_name else {
            self.slots[slot_index]
                .pose_mut_for(applied_pose)
                .set_attachment_resolved(None, None, None);
            return;
        };
        if let Some((att, skin_name)) = self.resolve_attachment_arc(slot_index, &name) {
            self.slots[slot_index]
                .pose_mut_for(applied_pose)
                .set_attachment_resolved(Some(att), Some(name), Some(skin_name));
        } else {
            // Matching spine-cpp: resolving a missing attachment name yields NULL.
            self.slots[slot_index]
                .pose_mut_for(applied_pose)
                .set_attachment_resolved(None, None, None);
        }
    }

    /// Fast unclipped, no-atlas AABB estimate over active region and mesh attachments.
    pub fn estimate_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut has_vertices = false;
        let mut scratch = Vec::new();

        for &slot_index in self.draw_order() {
            let Some(slot) = self.slots.get(slot_index) else {
                continue;
            };
            let Some(bone) = self.bones.get(slot.bone) else {
                continue;
            };
            if !bone.active {
                continue;
            }
            match slot.applied_attachment() {
                Some(AttachmentData::Region(region)) => {
                    let verts = vertices::region_world_vertices(region, bone, None);
                    include_flat_vertices_in_bounds(
                        &verts,
                        &mut min_x,
                        &mut min_y,
                        &mut max_x,
                        &mut max_y,
                        &mut has_vertices,
                    );
                }
                Some(AttachmentData::Mesh(mesh)) => {
                    let len = mesh.geometry.vertices.world_vertices_len();
                    scratch.resize(len, 0.0);
                    vertices::compute_attachment_world_vertices(
                        self,
                        slot_index,
                        &mesh.geometry.vertices,
                        0,
                        len,
                        &mut scratch,
                        0,
                        2,
                    );
                    include_flat_vertices_in_bounds(
                        &scratch[..len],
                        &mut min_x,
                        &mut min_y,
                        &mut max_x,
                        &mut max_y,
                        &mut has_vertices,
                    );
                }
                _ => {}
            }
        }

        has_vertices.then_some((min_x, min_y, max_x - min_x, max_y - min_y))
    }

    /// Returns the renderable geometry's `(min_x, min_y, width, height)` in world units,
    /// accounting for atlas trim and clipping. Call after computing world transforms.
    /// Returns `None` when no vertices contribute to the bounds.
    pub fn render_bounds(
        &self,
        atlas: Option<&Atlas>,
        clipper: &mut SkeletonClipper,
    ) -> Option<(f32, f32, f32, f32)> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut has_vertices = false;
        let mut clip_end_slot: Option<usize> = None;
        let mut scratch = Vec::new();
        let mut path_buf = String::new();
        clipper.clip_end();

        for &slot_index in self.draw_order() {
            let mut call_clip_end = true;

            'slot_body: {
                let Some(slot) = self.slots.get(slot_index) else {
                    break 'slot_body;
                };
                let Some(bone) = self.bones.get(slot.bone) else {
                    break 'slot_body;
                };
                if !bone.active {
                    break 'slot_body;
                }
                let Some(attachment) = slot.applied_attachment() else {
                    break 'slot_body;
                };

                match attachment {
                    AttachmentData::Region(region) => {
                        let slot_color = slot.applied_color();
                        if slot_color[3] <= 0.0 || region.color[3] <= 0.0 {
                            break 'slot_body;
                        }
                        let path = region.sequence.resolve_path(
                            region.path.as_str(),
                            slot.applied_sequence_index(),
                            &mut path_buf,
                        );
                        let atlas_region = atlas.and_then(|a| a.find_region(path));
                        let verts = vertices::region_world_vertices(region, bone, atlas_region);
                        if clipper.is_clipping() {
                            clipper.clip_triangles_positions(&verts, &[0, 1, 2, 2, 3, 0]);
                            include_flat_vertices_in_bounds(
                                clipper.clipped_vertices(),
                                &mut min_x,
                                &mut min_y,
                                &mut max_x,
                                &mut max_y,
                                &mut has_vertices,
                            );
                        } else {
                            include_flat_vertices_in_bounds(
                                &verts,
                                &mut min_x,
                                &mut min_y,
                                &mut max_x,
                                &mut max_y,
                                &mut has_vertices,
                            );
                        }
                    }
                    AttachmentData::Mesh(mesh) => {
                        let slot_color = slot.applied_color();
                        if slot_color[3] <= 0.0 || mesh.color[3] <= 0.0 {
                            break 'slot_body;
                        }
                        let len = mesh.geometry.vertices.world_vertices_len();
                        if len == 0 {
                            break 'slot_body;
                        }
                        scratch.resize(len, 0.0);
                        vertices::compute_attachment_world_vertices(
                            self,
                            slot_index,
                            &mesh.geometry.vertices,
                            0,
                            len,
                            &mut scratch,
                            0,
                            2,
                        );
                        if clipper.is_clipping() {
                            clipper.clip_triangles_positions(
                                &scratch[..len],
                                &mesh.geometry.triangles,
                            );
                            include_flat_vertices_in_bounds(
                                clipper.clipped_vertices(),
                                &mut min_x,
                                &mut min_y,
                                &mut max_x,
                                &mut max_y,
                                &mut has_vertices,
                            );
                        } else {
                            for &tri_idx in &mesh.geometry.triangles {
                                let off = (tri_idx as usize) * 2;
                                if let (Some(&x), Some(&y)) =
                                    (scratch.get(off), scratch.get(off + 1))
                                {
                                    has_vertices = true;
                                    min_x = min_x.min(x);
                                    min_y = min_y.min(y);
                                    max_x = max_x.max(x);
                                    max_y = max_y.max(y);
                                }
                            }
                        }
                    }
                    AttachmentData::Clipping(clip) => {
                        if clipper.is_clipping() {
                            if clip_end_slot == Some(slot_index) {
                                clipper.clip_end();
                                clip_end_slot = None;
                            } else {
                                call_clip_end = false;
                                break 'slot_body;
                            }
                        }
                        call_clip_end = false;
                        let len = clip.vertices.world_vertices_len();
                        if len < 6 {
                            break 'slot_body;
                        }
                        scratch.resize(len, 0.0);
                        vertices::compute_attachment_world_vertices(
                            self,
                            slot_index,
                            &clip.vertices,
                            0,
                            len,
                            &mut scratch,
                            0,
                            2,
                        );
                        if clipper.clip_start(&scratch[..len], clip.convex, clip.inverse) {
                            clip_end_slot = clip.end_slot;
                        }
                    }
                    _ => {}
                }
            }

            if call_clip_end && clipper.is_clipping() && clip_end_slot == Some(slot_index) {
                clipper.clip_end();
                clip_end_slot = None;
            }
        }

        clipper.clip_end();
        has_vertices.then_some((min_x, min_y, max_x - min_x, max_y - min_y))
    }

    /// Refreshes applied poses from their raw values and updates world transforms in cache order.
    /// The [`Physics`] mode controls how stateful simulations are applied.
    pub fn update_world_transform(&mut self, physics: Physics) {
        self.update_epoch = self.update_epoch.wrapping_add(1);
        if self.update_epoch == 0 {
            self.update_epoch = 1;
            for b in &mut self.bones {
                b.world_epoch = 0;
                b.local_epoch = 0;
            }
        }

        // Reset constrained applied poses in-place (zero allocations).
        self.draw_order.reset_constrained();
        for slot in &mut self.slots {
            slot.reset_constrained_pose();
        }
        for bone in &mut self.bones {
            bone.reset_constrained_pose();
        }
        for c in &mut self.ik_constraints {
            c.reset_constrained_pose();
        }
        for c in &mut self.transform_constraints {
            c.reset_constrained_pose();
        }
        for c in &mut self.path_constraints {
            c.reset_constrained_pose();
        }
        for c in &mut self.physics_constraints {
            c.reset_constrained_pose();
        }
        for c in &mut self.slider_constraints {
            c.reset_constrained_pose();
        }

        let cache = std::mem::take(&mut self.update_cache);
        for item in cache.iter().copied() {
            match item {
                UpdateCacheItem::Bone(idx) => bone::update_world_transform(self, idx),
                UpdateCacheItem::Ik(idx) => {
                    ik::apply(self, idx);
                }
                UpdateCacheItem::Transform(idx) => {
                    transform::apply(self, idx);
                }
                UpdateCacheItem::Path(idx) => {
                    path::apply(self, idx);
                }
                UpdateCacheItem::Physics(idx) => {
                    physics::apply(self, idx, physics);
                }
                UpdateCacheItem::Slider(idx) => {
                    slider::apply(self, idx);
                }
            }
        }
        self.update_cache = cache;
    }

    pub(super) fn bone_modify_world(&mut self, bone_index: usize) {
        bone::modify_world(self, bone_index);
    }

    pub(super) fn bone_modify_local(&mut self, bone_index: usize) {
        bone::modify_local(self, bone_index);
    }

    pub(super) fn update_applied_transform(&mut self, bone_index: usize) {
        bone::update_applied_transform(self, bone_index);
    }

    #[cfg(test)]
    pub(crate) fn update_bone_world_transform(&mut self, bone_index: usize) {
        bone::update_world_transform(self, bone_index);
    }

    #[cfg(test)]
    pub(crate) fn update_bone_local_transform(&mut self, bone_index: usize) {
        bone::update_applied_transform(self, bone_index);
    }

    #[cfg(test)]
    pub(crate) fn validate_bone_local_transform(&mut self, bone_index: usize) {
        if self
            .bones
            .get(bone_index)
            .is_some_and(|b| b.local_epoch == self.update_epoch)
        {
            bone::update_applied_transform(self, bone_index);
        }
    }

    #[cfg(test)]
    pub(crate) fn modify_bone_local(&mut self, bone_index: usize) {
        self.bone_modify_local(bone_index);
    }

    #[cfg(test)]
    pub(crate) fn modify_bone_world(&mut self, bone_index: usize) {
        self.bone_modify_world(bone_index);
    }
}

pub(super) fn wrap_pi(mut radians: f32) -> f32 {
    const PI: f32 = std::f32::consts::PI;
    const PI2: f32 = 2.0 * std::f32::consts::PI;
    if radians > PI {
        radians -= PI2;
    } else if radians < -PI {
        radians += PI2;
    }
    radians
}

fn build_bone_children_indices(bones: &[Bone]) -> Vec<Vec<usize>> {
    let mut children = vec![Vec::<usize>::new(); bones.len()];
    for (index, bone) in bones.iter().enumerate() {
        if let Some(parent) = bone.parent
            && parent < children.len()
        {
            children[parent].push(index);
        }
    }
    children
}

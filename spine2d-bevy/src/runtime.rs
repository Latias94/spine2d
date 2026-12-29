//! Entity-owned Spine runtime state and frame execution.

use std::sync::Arc;

use bevy::prelude::*;
use spine2d::{
    AnimationEventRecord, AnimationState, AnimationStateData, Atlas, DrawList, Physics,
    PhysicsMovementAdapter, PhysicsMovementTransform, Skeleton, SkeletonPhysicsMovement,
    SkeletonRenderer,
};

use crate::{
    Spine, SpineAnimation, SpineAnimationCommandKind, SpineAnimationStateConfig,
    SpineAssetGeneration, SpineBounds, SpineFlipY, SpinePendingCommands, SpinePhysicsMovement,
    SpineSkeletonCommandKind, SpineSkeletonControl, SpineSkin, components::validate_finite,
};

/// The live Spine instance, created when its skeleton and atlas dependencies are available.
///
/// Configuration and command messages are applied before each simulation step. The skeleton,
/// mixer, renderer and event storage belong to this entity and can be updated concurrently with
/// other entities. A change to an asset identity or generation creates a fresh runtime.
#[derive(Component)]
pub struct SpineRuntime {
    pub(crate) generation: SpineAssetGeneration,
    pub(crate) atlas: Arc<Atlas>,
    pub(crate) atlas_revision: u64,
    skeleton: Skeleton,
    state: AnimationState,
    renderer: SkeletonRenderer,
    pub(crate) draw_list: DrawList,
    pub(crate) event_scratch: Vec<AnimationEventRecord>,
    movement: Option<SkeletonPhysicsMovement>,
    requested_movement: Option<SpinePhysicsMovement>,
    requested_animation: Option<(Option<String>, bool)>,
    requested_skin: Option<String>,
    requested_mixes: Option<SpineAnimationStateConfig>,
    requested_control: Option<SpineSkeletonControl>,
    invalid_control: bool,
    invalid_time_scale: bool,
    control: SpineSkeletonControl,
    pub(crate) flip_y: bool,
}

/// Configuration borrowed from the owning entity for one simulation step.
#[derive(Clone, Copy)]
pub(crate) struct RuntimeConfig<'a> {
    pub spine: &'a Spine,
    pub animation: Option<&'a SpineAnimation>,
    pub skin: Option<&'a SpineSkin>,
    pub mixes: Option<&'a SpineAnimationStateConfig>,
    pub control: Option<&'a SpineSkeletonControl>,
    pub flip_y: Option<&'a SpineFlipY>,
    pub movement: Option<&'a SpinePhysicsMovement>,
}

impl SpineRuntime {
    pub(crate) fn new(
        generation: SpineAssetGeneration,
        data: Arc<spine2d::SkeletonData>,
        atlas: Arc<Atlas>,
        atlas_revision: u64,
    ) -> Self {
        Self {
            generation,
            atlas,
            atlas_revision,
            skeleton: Skeleton::new(Arc::clone(&data)),
            state: AnimationState::new(AnimationStateData::new(data)),
            renderer: SkeletonRenderer::new(),
            draw_list: DrawList::new(),
            event_scratch: Vec::new(),
            movement: None,
            requested_movement: None,
            requested_animation: None,
            requested_skin: None,
            requested_mixes: None,
            requested_control: None,
            invalid_control: false,
            invalid_time_scale: false,
            control: SpineSkeletonControl::default(),
            flip_y: false,
        }
    }

    /// Returns the asset identities and revisions used by this runtime.
    pub fn generation(&self) -> SpineAssetGeneration {
        self.generation
    }

    /// Returns the live skeleton, with its current pose and physics state.
    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    /// Returns the mixer and its current and queued animation tracks.
    pub fn animation_state(&self) -> &AnimationState {
        &self.state
    }

    /// Returns the atlas with all page dimensions resolved.
    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }

    /// Returns the latest Spine draw list in skeleton coordinates.
    pub fn draw_list(&self) -> &DrawList {
        &self.draw_list
    }

    /// Returns the effective solver controls, including command overrides.
    pub fn control(&self) -> &SpineSkeletonControl {
        &self.control
    }

    /// Returns the host movement tracker when [`SpinePhysicsMovement`] is configured.
    pub fn physics_movement(&self) -> Option<&SkeletonPhysicsMovement> {
        self.movement.as_ref()
    }

    pub(crate) fn step_frame(
        &mut self,
        entity: Entity,
        config: RuntimeConfig<'_>,
        pending: &mut SpinePendingCommands,
        delta: f32,
        host: Option<GlobalTransform>,
    ) {
        self.apply_skeleton_config(entity, config);
        self.apply_skeleton_commands(pending);

        // Defer command-phase Start/Interrupt/Dispose events via a panic-safe RAII guard so
        // update_with_events and apply_with_events capture them alongside playback events.
        {
            let mut state = self.state.defer_events();
            Self::apply_animation_config(
                &mut state,
                entity,
                config,
                &mut self.requested_mixes,
                &mut self.requested_animation,
                &mut self.invalid_time_scale,
            );
            Self::apply_animation_commands(&mut state, entity, pending);
        }

        self.state
            .update_with_events(delta, &mut self.event_scratch);
        self.state
            .apply_with_events(&mut self.skeleton, &mut self.event_scratch);
        self.skeleton.update(delta * self.state.time_scale());

        self.sync_host_movement(host);
        self.skeleton.update_world_transform(self.control.physics());
        self.renderer
            .render(&self.skeleton, Some(&self.atlas), &mut self.draw_list);
    }

    fn apply_skeleton_config(&mut self, entity: Entity, config: RuntimeConfig<'_>) {
        // Commands may override configuration. Compare against the last requested values so
        // unchanged components do not overwrite an imperative command on the next frame.
        let skin = config
            .skin
            .map_or(config.spine.skin_name(), SpineSkin::name);
        if self.requested_skin.as_deref() != skin {
            match skin {
                Some(name) => {
                    warn_on_error(entity, self.skeleton.set_skin(name));
                }
                None => {
                    self.skeleton.clear_skin();
                    self.skeleton.setup_pose_slots();
                }
            }
            self.requested_skin = skin.map(str::to_owned);
        }

        let control = config.control.copied().unwrap_or_default();
        if control.is_finite() {
            self.invalid_control = false;
            if self.requested_control != Some(control) {
                self.apply_control(control);
                self.requested_control = Some(control);
            }
        } else if !self.invalid_control {
            bevy::log::warn!(
                "Spine entity {entity:?}: ignoring non-finite skeleton control {control:?}"
            );
            self.invalid_control = true;
        }

        let flip_y = config.flip_y.is_some_and(SpineFlipY::flip_y);
        if self.flip_y != flip_y
            && let Some(movement) = &mut self.movement
        {
            movement.invalidate_baseline();
        }
        self.flip_y = flip_y;
        self.requested_movement = config.movement.copied();
    }

    fn apply_animation_config(
        state: &mut AnimationState,
        entity: Entity,
        config: RuntimeConfig<'_>,
        requested_mixes: &mut Option<SpineAnimationStateConfig>,
        requested_animation: &mut Option<(Option<String>, bool)>,
        invalid_time_scale: &mut bool,
    ) {
        if !same_mix_config(requested_mixes.as_ref(), config.mixes) {
            let mut data = state.data_mut();
            data.clear();
            if let Some(mixes) = config.mixes {
                warn_on_error(entity, data.set_default_mix(mixes.default_mix()));
                for mix in mixes.mixes() {
                    warn_on_error(entity, data.set_mix(mix.from(), mix.to(), mix.duration()));
                }
            }
            *requested_mixes = config.mixes.cloned();
        }

        let (name, looped, time_scale) = config.animation.map_or_else(
            || {
                (
                    config.spine.animation_name(),
                    config.spine.looped(),
                    config.spine.time_scale(),
                )
            },
            |animation| (animation.name(), animation.looped(), animation.time_scale()),
        );
        if time_scale.is_finite() {
            state.set_time_scale(time_scale);
            *invalid_time_scale = false;
        } else if !*invalid_time_scale {
            bevy::log::warn!(
                "Spine entity {entity:?}: ignoring non-finite time scale {time_scale}"
            );
            *invalid_time_scale = true;
        }
        let previous = requested_animation.as_ref();
        let name_changed = previous.is_none_or(|(old_name, _)| old_name.as_deref() != name);
        let loop_changed = previous.is_none_or(|(_, old_loop)| *old_loop != looped);
        if name_changed {
            match name {
                Some(name) => {
                    let current = state.track(0);
                    if let Some(entry) = current
                        && entry
                            .entry(state)
                            .is_some_and(|entry| entry.animation().name() == name)
                    {
                        entry.set_loop(state, looped);
                    } else {
                        warn_on_error(entity, state.set_animation(0, name, looped));
                    }
                }
                None => state.clear_track(0),
            }
        } else if loop_changed && let Some(entry) = state.track(0) {
            entry.set_loop(state, looped);
        }
        if name_changed || loop_changed {
            *requested_animation = Some((name.map(str::to_owned), looped));
        }
    }

    fn apply_control(&mut self, control: SpineSkeletonControl) {
        if (self.control.scale() != control.scale() || self.control.y_down() != control.y_down())
            && let Some(movement) = &mut self.movement
        {
            movement.invalidate_baseline();
        }
        self.control = control;
        self.skeleton
            .set_scale(control.scale().x, control.scale().y);
        self.skeleton.set_y_down(control.y_down());
        self.skeleton.set_wind_x(control.wind().x);
        self.skeleton.set_wind_y(control.wind().y);
        self.skeleton.set_gravity_x(control.gravity().x);
        self.skeleton.set_gravity_y(control.gravity().y);
        if let Some(time) = control.time_override() {
            self.skeleton.set_time(time);
        }
    }

    fn apply_skeleton_commands(&mut self, pending: &mut SpinePendingCommands) {
        pending.overflowed = false;
        for command in pending.skeleton.drain(..) {
            match command {
                SpineSkeletonCommandKind::SetControl(control) => self.apply_control(control),
                SpineSkeletonCommandKind::SetPhysics(physics) => self.control.set_physics(physics),
                SpineSkeletonCommandKind::SetWind(wind) => {
                    self.control.set_wind(wind);
                    self.skeleton.set_wind_x(wind.x);
                    self.skeleton.set_wind_y(wind.y);
                }
                SpineSkeletonCommandKind::SetGravity(gravity) => {
                    self.control.set_gravity(gravity);
                    self.skeleton.set_gravity_x(gravity.x);
                    self.skeleton.set_gravity_y(gravity.y);
                }
                SpineSkeletonCommandKind::SetTime(time) => {
                    self.control.set_time_override(time);
                    self.skeleton.set_time(time);
                }
                SpineSkeletonCommandKind::SetupPose => self.skeleton.setup_pose(),
            }
        }
    }

    fn apply_animation_commands(
        state: &mut AnimationState,
        entity: Entity,
        pending: &mut SpinePendingCommands,
    ) {
        for command in pending.animation.drain(..) {
            warn_on_error(entity, Self::apply_animation_command(state, command));
        }
    }

    fn apply_animation_command(
        state: &mut AnimationState,
        command: SpineAnimationCommandKind,
    ) -> Result<(), spine2d::Error> {
        match command {
            SpineAnimationCommandKind::SetAnimation {
                track_index,
                animation,
                looped,
                settings,
            } => {
                settings.validate()?;
                let entry = state.set_animation(track_index, animation, looped)?;
                settings.apply(state, entry, None, false)?;
            }
            SpineAnimationCommandKind::AddAnimation {
                track_index,
                animation,
                looped,
                delay,
                settings,
            } => {
                settings.validate()?;
                validate_finite("queue delay", Some(delay))?;
                let entry = state.add_animation(track_index, animation, looped, delay)?;
                settings.apply(state, entry, Some(delay), false)?;
            }
            SpineAnimationCommandKind::SetEmptyAnimation {
                track_index,
                mix_duration,
                settings,
            } => {
                settings.validate()?;
                let entry = state.set_empty_animation(track_index, mix_duration)?;
                settings.apply(state, entry, None, true)?;
            }
            SpineAnimationCommandKind::AddEmptyAnimation {
                track_index,
                mix_duration,
                delay,
                settings,
            } => {
                settings.validate()?;
                validate_finite("queue delay", Some(delay))?;
                let entry = state.add_empty_animation(track_index, mix_duration, delay)?;
                settings.apply(state, entry, Some(delay), true)?;
            }
            SpineAnimationCommandKind::SetEmptyAnimations { mix_duration } => {
                state.set_empty_animations(mix_duration)?
            }
            SpineAnimationCommandKind::ClearTrack { track_index } => state.clear_track(track_index),
            SpineAnimationCommandKind::ClearTracks => state.clear_tracks(),
            SpineAnimationCommandKind::SetDefaultMix { default_mix } => {
                state.data_mut().set_default_mix(default_mix)?
            }
            SpineAnimationCommandKind::SetMix { from, to, duration } => {
                state.data_mut().set_mix(&from, &to, duration)?
            }
            SpineAnimationCommandKind::ClearMixData => state.data_mut().clear(),
        }
        Ok(())
    }

    fn sync_host_movement(&mut self, host: Option<GlobalTransform>) {
        let Some(config) = self.requested_movement else {
            self.movement = None;
            return;
        };
        let Vec2 { x, y } = config.position_inheritance;
        let rotation = config.rotation_inheritance;
        let Some(host) = host
            .filter(|_| self.control.physics() == Physics::Update)
            .and_then(|host| HostTransform::new(host, self.flip_y))
        else {
            self.movement = Some(SkeletonPhysicsMovement::with_inheritance(x, y, rotation));
            return;
        };
        let movement = self
            .movement
            .get_or_insert_with(SkeletonPhysicsMovement::new);
        movement.set_position_inheritance(x, y, &host);
        movement.set_rotation_inheritance(rotation, &host);
        movement.apply_transform_movement(&mut self.skeleton, &host);
    }

    pub(crate) fn bounds(&self) -> SpineBounds {
        let mut positions = self.draw_list.vertices.iter().map(|vertex| {
            let [x, y] = vertex.position;
            Vec2::new(x, if self.flip_y { -y } else { y })
        });
        let first = positions.next().unwrap_or(Vec2::ZERO);
        let (min, max) = positions.fold((first, first), |(min, max), point| {
            (min.min(point), max.max(point))
        });
        SpineBounds::new(min, max)
    }
}

fn same_mix_config(
    a: Option<&SpineAnimationStateConfig>,
    b: Option<&SpineAnimationStateConfig>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.default_mix().to_bits() == b.default_mix().to_bits()
                && a.mixes().len() == b.mixes().len()
                && a.mixes().iter().zip(b.mixes()).all(|(x, y)| {
                    x.from() == y.from()
                        && x.to() == y.to()
                        && x.duration().to_bits() == y.duration().to_bits()
                })
        }
        _ => false,
    }
}

fn warn_on_error<T>(entity: Entity, result: Result<T, spine2d::Error>) {
    if let Err(error) = result {
        bevy::log::warn!("Spine entity {entity:?}: {error}");
    }
}

struct HostTransform {
    world: bevy::math::Affine3A,
    inverse: bevy::math::Affine3A,
    flip_y: bool,
}

impl HostTransform {
    fn new(world: GlobalTransform, flip_y: bool) -> Option<Self> {
        let world = world.affine();
        let determinant = world.matrix3.determinant();
        if !world.is_finite() || !determinant.is_finite() || determinant == 0.0 {
            return None;
        }
        let inverse = world.inverse();
        inverse.is_finite().then_some(Self {
            world,
            inverse,
            flip_y,
        })
    }
}

impl PhysicsMovementAdapter for HostTransform {
    fn read_transform(&self, read_rotation: bool) -> PhysicsMovementTransform {
        let position = self.world.translation;
        let axis = self.world.matrix3.x_axis;
        let rotation = if read_rotation {
            axis.y.atan2(axis.x).to_degrees() * if self.flip_y { -1.0 } else { 1.0 }
        } else {
            0.0
        };
        PhysicsMovementTransform {
            x: position.x,
            y: position.y,
            z: position.z,
            rotation,
        }
    }

    fn world_to_skeleton(&self, x: f32, y: f32, z: f32) -> [f32; 2] {
        let point = self.inverse.transform_point3(Vec3::new(x, y, z));
        [point.x, if self.flip_y { -point.y } else { point.y }]
    }
}

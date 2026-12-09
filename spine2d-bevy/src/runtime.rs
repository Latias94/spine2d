//! Entity-owned Spine runtime state and frame execution.

use std::sync::Arc;

use bevy::prelude::*;
use spine2d::{
    AnimationEventRecord, AnimationState, AnimationStateData, Atlas, DrawList, Physics, Skeleton,
    SkeletonPhysicsMovement, SkeletonRenderer,
};

use crate::{
    Spine, SpineAnimation, SpineAnimationCommandKind, SpineAnimationStateConfig,
    SpineAssetGeneration, SpineBounds, SpineFlipY, SpinePendingCommands, SpinePhysicsMovement,
    SpineSkeletonCommandKind, SpineSkeletonControl, SpineSkin,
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
    skeleton: Skeleton,
    state: AnimationState,
    renderer: SkeletonRenderer,
    pub(crate) draw_list: DrawList,
    pub(crate) event_scratch: Vec<AnimationEventRecord>,
    movement: Option<SkeletonPhysicsMovement>,
    movement_baseline: Option<(Vec3, f32)>,
    requested_movement: Option<SpinePhysicsMovement>,
    requested_animation: Option<(Option<String>, bool)>,
    requested_skin: Option<String>,
    requested_mixes: Option<SpineAnimationStateConfig>,
    requested_control: Option<SpineSkeletonControl>,
    control: SpineSkeletonControl,
    pub(crate) flip_y: bool,
}

/// Configuration borrowed from the owning entity for one simulation step.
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
    ) -> Self {
        Self {
            generation,
            atlas,
            skeleton: Skeleton::new(Arc::clone(&data)),
            state: AnimationState::new(AnimationStateData::new(data)),
            renderer: SkeletonRenderer::new(),
            draw_list: DrawList::new(),
            event_scratch: Vec::new(),
            movement: None,
            movement_baseline: None,
            requested_movement: None,
            requested_animation: None,
            requested_skin: None,
            requested_mixes: None,
            requested_control: None,
            control: SpineSkeletonControl::default(),
            flip_y: false,
        }
    }

    pub fn generation(&self) -> SpineAssetGeneration {
        self.generation
    }

    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    pub fn animation_state(&self) -> &AnimationState {
        &self.state
    }

    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }

    pub fn draw_list(&self) -> &DrawList {
        &self.draw_list
    }

    pub fn control(&self) -> &SpineSkeletonControl {
        &self.control
    }

    pub fn physics_movement(&self) -> Option<&SkeletonPhysicsMovement> {
        self.movement.as_ref()
    }

    pub(crate) fn apply_config(&mut self, entity: Entity, config: RuntimeConfig<'_>) {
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

        if self.requested_mixes.as_ref() != config.mixes {
            let data = self.state.data_mut();
            data.clear();
            if let Some(mixes) = config.mixes {
                warn_on_error(entity, data.set_default_mix(mixes.default_mix()));
                for mix in mixes.mixes() {
                    warn_on_error(entity, data.set_mix(mix.from(), mix.to(), mix.duration()));
                }
            }
            self.requested_mixes = config.mixes.cloned();
        }

        let control = config.control.copied().unwrap_or_default();
        if self.requested_control != Some(control) {
            self.apply_control(control);
            self.requested_control = Some(control);
        }

        let flip_y = config.flip_y.is_some_and(SpineFlipY::flip_y);
        let movement = config.movement.copied();
        if self.requested_movement != movement || self.flip_y != flip_y {
            self.movement = movement.map(|config| {
                SkeletonPhysicsMovement::with_inheritance(
                    config.position_inheritance.x,
                    config.position_inheritance.y,
                    config.rotation_inheritance,
                )
            });
            self.requested_movement = movement;
            self.movement_baseline = None;
        }
        self.flip_y = flip_y;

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
        self.state.set_time_scale(time_scale);
        let previous = self.requested_animation.as_ref();
        let name_changed = previous.is_none_or(|(old_name, _)| old_name.as_deref() != name);
        let loop_changed = previous.is_none_or(|(_, old_loop)| *old_loop != looped);
        if name_changed {
            match name {
                Some(name) => {
                    let current = self.state.track(0);
                    if let Some(entry) = current
                        && entry
                            .entry(&self.state)
                            .is_some_and(|entry| entry.animation().name() == name)
                    {
                        entry.set_loop(&mut self.state, looped);
                    } else {
                        warn_on_error(entity, self.state.set_animation(0, name, looped));
                    }
                }
                None => self.state.clear_track(0),
            }
        } else if loop_changed && let Some(entry) = self.state.track(0) {
            entry.set_loop(&mut self.state, looped);
        }
        if name_changed || loop_changed {
            self.requested_animation = Some((name.map(str::to_owned), looped));
        }
    }

    fn apply_control(&mut self, control: SpineSkeletonControl) {
        if self.control.scale() != control.scale() || self.control.y_down() != control.y_down() {
            self.movement_baseline = None;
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

    pub(crate) fn apply_commands(&mut self, entity: Entity, pending: &mut SpinePendingCommands) {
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
        for command in pending.animation.drain(..) {
            warn_on_error(entity, self.apply_animation_command(command));
        }
    }

    fn apply_animation_command(
        &mut self,
        command: SpineAnimationCommandKind,
    ) -> Result<(), spine2d::Error> {
        let state = &mut self.state;
        match command {
            SpineAnimationCommandKind::SetAnimation {
                track_index,
                animation,
                looped,
                settings,
            } => {
                let entry = state.set_animation(track_index, animation, looped)?;
                settings.apply(state, entry)?;
            }
            SpineAnimationCommandKind::AddAnimation {
                track_index,
                animation,
                looped,
                delay,
                settings,
            } => {
                let entry = state.add_animation(track_index, animation, looped, delay)?;
                settings.apply(state, entry)?;
            }
            SpineAnimationCommandKind::SetEmptyAnimation {
                track_index,
                mix_duration,
                settings,
            } => {
                let entry = state.set_empty_animation(track_index, mix_duration)?;
                settings.apply(state, entry)?;
            }
            SpineAnimationCommandKind::AddEmptyAnimation {
                track_index,
                mix_duration,
                delay,
                settings,
            } => {
                let entry = state.add_empty_animation(track_index, mix_duration, delay)?;
                settings.apply(state, entry)?;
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

    pub(crate) fn step(&mut self, delta: f32, host: Option<GlobalTransform>) {
        // Commands enqueue Start/Interrupt/Dispose while the queue is disabled. Capturing both
        // update and apply events preserves those events and transitions from queued animations.
        self.state.enable_queue();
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

    fn sync_host_movement(&mut self, host: Option<GlobalTransform>) {
        // The v0.6 core exports SkeletonPhysicsMovement and its inheritance settings, but
        // PhysicsMovementAdapter's return type is private to the core crate. Keep the host
        // baseline here and forward translation/rotation through the public Skeleton API.
        let Some(movement) = self
            .movement
            .as_ref()
            .filter(|_| self.control.physics() == Physics::Update)
        else {
            self.movement_baseline = None;
            return;
        };
        let Some(host) = host.and_then(|host| HostTransform::new(host, self.flip_y)) else {
            self.movement_baseline = None;
            return;
        };
        let position = host.world.translation();
        let rotation = host.rotation();
        if let Some((last_position, last_rotation)) =
            self.movement_baseline.replace((position, rotation))
        {
            let inheritance = Vec2::new(
                movement.position_inheritance_x(),
                movement.position_inheritance_y(),
            );
            if inheritance != Vec2::ZERO && position != last_position {
                let delta = (host.world_to_skeleton(position)
                    - host.world_to_skeleton(last_position))
                    * inheritance;
                self.skeleton.physics_translate(delta.x, delta.y);
            }
            if movement.rotation_inheritance() != 0.0 && rotation != last_rotation {
                let delta = (rotation - last_rotation + 180.0).rem_euclid(360.0) - 180.0;
                self.skeleton
                    .physics_rotate(0.0, 0.0, delta * movement.rotation_inheritance());
            }
        }
    }

    pub(crate) fn begin_frame(&mut self) {
        self.state.disable_queue();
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

fn warn_on_error<T>(entity: Entity, result: Result<T, spine2d::Error>) {
    if let Err(error) = result {
        bevy::log::warn!("Spine entity {entity:?}: {error}");
    }
}

struct HostTransform {
    world: GlobalTransform,
    inverse: bevy::math::Affine3A,
    flip_y: bool,
}

impl HostTransform {
    fn new(world: GlobalTransform, flip_y: bool) -> Option<Self> {
        let determinant = world.affine().matrix3.determinant();
        if !determinant.is_finite() || determinant == 0.0 {
            return None;
        }
        Some(Self {
            world,
            inverse: world.affine().inverse(),
            flip_y,
        })
    }
}

impl HostTransform {
    fn rotation(&self) -> f32 {
        let axis = self.world.affine().matrix3.x_axis;
        axis.y.atan2(axis.x).to_degrees() * if self.flip_y { -1.0 } else { 1.0 }
    }

    fn world_to_skeleton(&self, position: Vec3) -> Vec2 {
        let point = self.inverse.transform_point3(position);
        Vec2::new(point.x, if self.flip_y { -point.y } else { point.y })
    }
}

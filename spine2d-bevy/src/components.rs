use bevy::{asset::UntypedAssetId, prelude::*};

use crate::{SpineAtlasAsset, SpineSkeletonAsset, systems::render::SpineMeshPool};

/// A Spine instance described by its assets and initial animation configuration.
///
/// [`SpineAnimation`] and [`SpineSkin`] override the corresponding settings on this component.
///
/// Mesh draws occupy a bounded world-Z range above their owner's transform. Instances
/// with the same Z are ordered by entity ID, and nearby instances share the available
/// depth range so their draws stay together.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility, SpinePendingCommands, SpineMeshPool)]
pub struct Spine {
    skeleton: Handle<SpineSkeletonAsset>,
    atlas: Handle<SpineAtlasAsset>,
    animation: Option<String>,
    looped: bool,
    time_scale: f32,
    skin: Option<String>,
    pending_command_limit: usize,
}

impl Spine {
    /// Creates an instance with the given assets, the default skin, and no active animation.
    pub fn new(skeleton: Handle<SpineSkeletonAsset>, atlas: Handle<SpineAtlasAsset>) -> Self {
        Self {
            skeleton,
            atlas,
            animation: None,
            looped: true,
            time_scale: 1.0,
            skin: None,
            pending_command_limit: 256,
        }
    }

    /// Combined skeleton and animation command budget while waiting for assets (default 256).
    pub fn pending_command_limit(&self) -> usize {
        self.pending_command_limit
    }

    /// Sets the loading backlog limit. Excess new commands are dropped after coalescing
    /// repeated solver controls. Zero disables buffering while assets are unavailable.
    pub fn with_pending_command_limit(mut self, limit: usize) -> Self {
        self.pending_command_limit = limit;
        self
    }

    /// Returns the skeleton asset handle.
    pub fn skeleton_handle(&self) -> &Handle<SpineSkeletonAsset> {
        &self.skeleton
    }

    /// Selects a skeleton asset, replacing the runtime when the handle changes.
    pub fn set_skeleton_handle(&mut self, skeleton: Handle<SpineSkeletonAsset>) {
        self.skeleton = skeleton;
    }

    /// Returns the atlas asset handle.
    pub fn atlas_handle(&self) -> &Handle<SpineAtlasAsset> {
        &self.atlas
    }

    /// Selects an atlas asset, replacing the runtime when the handle changes.
    pub fn set_atlas_handle(&mut self, atlas: Handle<SpineAtlasAsset>) {
        self.atlas = atlas;
    }

    /// Returns the configured base animation on track zero, if any.
    pub fn animation_name(&self) -> Option<&str> {
        self.animation.as_deref()
    }

    /// Selects the base animation, or clears the selection with `None`.
    pub fn set_animation_name(&mut self, animation: Option<impl Into<String>>) {
        self.animation = animation.map(Into::into);
    }

    /// Returns whether the base animation is configured to loop.
    pub fn looped(&self) -> bool {
        self.looped
    }

    /// Sets whether the base animation loops.
    pub fn set_loop(&mut self, looped: bool) {
        self.looped = looped;
    }

    /// Returns the configured playback rate multiplier for the instance.
    pub fn time_scale(&self) -> f32 {
        self.time_scale
    }

    /// Sets the multiplier for animation and skeleton time, with zero to pause advancement.
    pub fn set_time_scale(&mut self, time_scale: f32) {
        self.time_scale = time_scale;
    }

    /// Returns the configured skin override, if any.
    pub fn skin_name(&self) -> Option<&str> {
        self.skin.as_deref()
    }

    /// Selects a skin, or returns to the default skin with `None`.
    pub fn set_skin_name(&mut self, skin: Option<impl Into<String>>) {
        self.skin = skin.map(Into::into);
    }

    /// Selects the base animation and its loop mode.
    pub fn with_animation_name(mut self, animation_name: impl Into<String>, looped: bool) -> Self {
        self.set_animation_name(Some(animation_name));
        self.set_loop(looped);
        self
    }

    /// Selects a skin by name.
    pub fn with_skin_name(mut self, skin_name: impl Into<String>) -> Self {
        self.set_skin_name(Some(skin_name));
        self
    }
}

impl Default for Spine {
    fn default() -> Self {
        Self::new(Default::default(), Default::default())
    }
}

/// Negates rendered Y coordinates and reflects local [`SpineBounds`] accordingly.
///
/// Use [`SpineSkeletonControl::set_y_down`] to change the skeleton solver's axis convention.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpineFlipY(bool);

impl SpineFlipY {
    /// Creates the component with the specified reflection state.
    pub fn new(flip_y: bool) -> Self {
        Self(flip_y)
    }

    /// Creates an enabled Y reflection.
    pub fn flipped() -> Self {
        Self(true)
    }

    /// Returns whether the rendered Y coordinates are reflected.
    pub fn flip_y(&self) -> bool {
        self.0
    }
}

/// Overrides the base animation, loop mode, and playback rate on [`Spine`].
///
/// Changes to the animation name or loop mode affect track zero. Playback rate applies to the
/// whole instance. Use [`SpineAnimationCommand`] to restart or queue entries on specific tracks.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SpineAnimation {
    name: Option<String>,
    looped: bool,
    time_scale: f32,
}

impl SpineAnimation {
    /// Selects a looping animation at normal speed.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            looped: true,
            time_scale: 1.0,
        }
    }

    /// Returns the requested animation on track zero, if any.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Selects the base animation, or clears track zero when the selection changes to `None`.
    pub fn set_name(&mut self, name: Option<impl Into<String>>) {
        self.name = name.map(Into::into);
    }

    /// Selects the base animation by name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Returns whether the base animation is configured to loop.
    pub fn looped(&self) -> bool {
        self.looped
    }

    /// Sets whether the base animation loops.
    pub fn set_loop(&mut self, looped: bool) {
        self.looped = looped;
    }

    /// Configures whether the base animation loops.
    pub fn with_loop(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }

    /// Returns the instance-wide playback rate multiplier.
    pub fn time_scale(&self) -> f32 {
        self.time_scale
    }

    /// Sets the multiplier for animation and skeleton time, with zero to pause advancement.
    pub fn set_time_scale(&mut self, time_scale: f32) {
        self.time_scale = time_scale;
    }

    /// Configures the instance-wide playback rate multiplier.
    pub fn with_time_scale(mut self, time_scale: f32) -> Self {
        self.time_scale = time_scale;
        self
    }
}

impl Default for SpineAnimation {
    fn default() -> Self {
        Self {
            name: None,
            looped: true,
            time_scale: 1.0,
        }
    }
}

/// Overrides the skin selection on [`Spine`]. An empty selection uses the default skin.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SpineSkin {
    name: Option<String>,
}

impl SpineSkin {
    /// Selects a skin by name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
        }
    }

    /// Returns the skin override, if any.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Selects a skin, or returns to the default skin with `None`.
    pub fn set_name(&mut self, name: Option<impl Into<String>>) {
        self.name = name.map(Into::into);
    }

    /// Selects a skin by name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

/// A mix duration for one ordered pair of animations.
#[derive(Clone, Debug, PartialEq)]
pub struct SpineAnimationStateMix {
    from: String,
    to: String,
    duration: f32,
}

impl SpineAnimationStateMix {
    /// Sets the crossfade duration in seconds from `from` to `to`.
    pub fn new(from: impl Into<String>, to: impl Into<String>, duration: f32) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            duration,
        }
    }

    /// Returns the outgoing animation name.
    pub fn from(&self) -> &str {
        &self.from
    }

    /// Returns the incoming animation name.
    pub fn to(&self) -> &str {
        &self.to
    }

    /// Returns the crossfade duration in seconds.
    pub fn duration(&self) -> f32 {
        self.duration
    }
}

/// Default and per-pair crossfade durations for an instance's animation mixer.
///
/// A change to this component replaces the runtime's mix table before queued commands run.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct SpineAnimationStateConfig {
    default_mix: f32,
    mixes: Vec<SpineAnimationStateMix>,
}

impl SpineAnimationStateConfig {
    /// Creates a mix configuration with a zero-second default and no pair overrides.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the mix duration in seconds used when a pair has no override.
    pub fn default_mix(&self) -> f32 {
        self.default_mix
    }

    /// Configures the fallback mix duration in seconds.
    pub fn with_default_mix(mut self, default_mix: f32) -> Self {
        self.set_default_mix(default_mix);
        self
    }

    /// Sets the fallback mix duration in seconds.
    pub fn set_default_mix(&mut self, default_mix: f32) {
        self.default_mix = default_mix;
    }

    /// Removes all animation pair overrides.
    pub fn clear_mixes(&mut self) {
        self.mixes.clear();
    }

    /// Removes every override for the specified ordered animation pair.
    pub fn remove_mix(&mut self, from: &str, to: &str) {
        self.mixes.retain(|mix| mix.from != from || mix.to != to);
    }

    /// Returns pair overrides in the order they will be applied.
    pub fn mixes(&self) -> &[SpineAnimationStateMix] {
        &self.mixes
    }

    /// Appends a mix duration in seconds for the specified ordered animation pair.
    pub fn with_mix(
        mut self,
        from: impl Into<String>,
        to: impl Into<String>,
        duration: f32,
    ) -> Self {
        self.mixes
            .push(SpineAnimationStateMix::new(from, to, duration));
        self
    }
}

/// Configures the skeleton solver for one entity.
///
/// The runtime applies these settings when the requested values change. It then applies any
/// queued [`SpineSkeletonCommand`] messages, which can override the effective settings.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SpineSkeletonControl {
    physics: spine2d::Physics,
    wind: Vec2,
    gravity: Vec2,
    time_override: Option<f32>,
    scale: Vec2,
    y_down: bool,
}

impl SpineSkeletonControl {
    pub(crate) fn is_finite(&self) -> bool {
        self.wind.is_finite()
            && self.gravity.is_finite()
            && self.scale.is_finite()
            && self.time_override.is_none_or(f32::is_finite)
    }

    /// Creates a Y-up, unit-scale configuration with physics disabled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the solver mode used for physics constraints.
    pub fn physics(&self) -> spine2d::Physics {
        self.physics
    }

    /// Configures the solver mode for physics constraints.
    pub fn with_physics(mut self, physics: spine2d::Physics) -> Self {
        self.set_physics(physics);
        self
    }

    /// Sets the solver mode for physics constraints.
    pub fn set_physics(&mut self, physics: spine2d::Physics) {
        self.physics = physics;
    }

    /// Returns the skeleton's wind vector for physics constraints.
    pub fn wind(&self) -> Vec2 {
        self.wind
    }

    /// Configures the skeleton's wind vector.
    pub fn with_wind(mut self, wind: Vec2) -> Self {
        self.set_wind(wind);
        self
    }

    /// Sets the skeleton's wind vector.
    pub fn set_wind(&mut self, wind: Vec2) {
        self.wind = wind;
    }

    /// Returns the skeleton's gravity vector for physics constraints.
    pub fn gravity(&self) -> Vec2 {
        self.gravity
    }

    /// Configures the skeleton's gravity vector.
    pub fn with_gravity(mut self, gravity: Vec2) -> Self {
        self.set_gravity(gravity);
        self
    }

    /// Sets the skeleton's gravity vector.
    pub fn set_gravity(&mut self, gravity: Vec2) {
        self.gravity = gravity;
    }

    /// Returns the optional skeleton time to apply when these controls change.
    pub fn time_override(&self) -> Option<f32> {
        self.time_override
    }

    /// Configures a skeleton time in seconds to apply when these controls change.
    pub fn with_time_override(mut self, time: f32) -> Self {
        self.set_time_override(time);
        self
    }

    /// Sets a skeleton time in seconds to apply when these controls change.
    pub fn set_time_override(&mut self, time: f32) {
        self.time_override = Some(time);
    }

    /// Removes the time override so subsequent control changes leave the clock alone.
    pub fn clear_time_override(&mut self) {
        self.time_override = None;
    }

    /// Returns the scale applied inside the solver, before Bevy's entity transform.
    pub fn scale(&self) -> Vec2 {
        self.scale
    }

    /// Sets the skeleton solver's X and Y scale.
    pub fn set_scale(&mut self, scale: Vec2) {
        self.scale = scale;
    }

    /// Configures the skeleton solver's X and Y scale.
    pub fn with_scale(mut self, scale: Vec2) -> Self {
        self.set_scale(scale);
        self
    }

    /// Returns whether the solver treats positive Y as down.
    pub fn y_down(&self) -> bool {
        self.y_down
    }

    /// Sets the solver's Y-axis convention for the skeleton and its constraints.
    pub fn set_y_down(&mut self, y_down: bool) {
        self.y_down = y_down;
    }

    /// Configures the solver's Y-axis convention for the skeleton and its constraints.
    pub fn with_y_down(mut self, y_down: bool) -> Self {
        self.set_y_down(y_down);
        self
    }
}

impl Default for SpineSkeletonControl {
    fn default() -> Self {
        Self {
            physics: spine2d::Physics::None,
            wind: Vec2::new(1.0, 0.0),
            gravity: Vec2::new(0.0, 1.0),
            time_override: None,
            scale: Vec2::ONE,
            y_down: false,
        }
    }
}

/// Axis-aligned bounds of the current draw vertices in entity-local coordinates.
///
/// The bounds include [`SpineFlipY`] when enabled. Transform their corners through the entity's
/// global transform to obtain a world-space AABB. An empty draw list has zero-sized bounds.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SpineBounds {
    min: Vec2,
    max: Vec2,
}

impl SpineBounds {
    /// Creates bounds from the component-wise minimum and maximum coordinates.
    pub fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    /// Returns the minimum X and Y coordinates.
    pub fn min(&self) -> Vec2 {
        self.min
    }

    /// Returns the maximum X and Y coordinates.
    pub fn max(&self) -> Vec2 {
        self.max
    }

    /// Returns the midpoint of the bounds.
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Returns the width and height of the bounds.
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }
}

/// Marks an entity whose assets are resolved and whose [`crate::SpineRuntime`] is live.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpineReady;

/// Snapshot of the current animation tracks, solver settings, and draw bounds.
///
/// The plugin refreshes this component after stepping the runtime in [`SpineSystemSet::Update`].
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SpineRuntimeState {
    ready: bool,
    tracks: Vec<SpineTrackState>,
    skeleton_time: f32,
    physics: spine2d::Physics,
    wind: Vec2,
    gravity: Vec2,
    bounds: SpineBounds,
}

impl SpineRuntimeState {
    /// Creates a snapshot from the supplied runtime values.
    pub fn new(
        ready: bool,
        tracks: Vec<SpineTrackState>,
        skeleton_time: f32,
        physics: spine2d::Physics,
        wind: Vec2,
        gravity: Vec2,
        bounds: SpineBounds,
    ) -> Self {
        Self {
            ready,
            tracks,
            skeleton_time,
            physics,
            wind,
            gravity,
            bounds,
        }
    }

    pub(crate) fn sync(&mut self, runtime: &crate::SpineRuntime, bounds: SpineBounds) {
        let state = runtime.animation_state();
        let mut count = 0;
        for entry in state
            .tracks()
            .flatten()
            .filter_map(|handle| handle.entry(state))
        {
            if count == self.tracks.len() {
                self.tracks.push(SpineTrackState::default());
            }
            self.tracks[count].sync(entry);
            count += 1;
        }
        self.tracks.truncate(count);
        self.ready = true;
        self.skeleton_time = runtime.skeleton().time();
        self.physics = runtime.control().physics();
        self.wind = Vec2::new(runtime.skeleton().wind_x(), runtime.skeleton().wind_y());
        self.gravity = Vec2::new(
            runtime.skeleton().gravity_x(),
            runtime.skeleton().gravity_y(),
        );
        self.bounds = bounds;
    }

    /// Returns the readiness flag recorded by this snapshot.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// Returns the current entries in track order, omitting unoccupied tracks.
    pub fn tracks(&self) -> &[SpineTrackState] {
        &self.tracks
    }

    /// Returns the skeleton clock in seconds.
    pub fn skeleton_time(&self) -> f32 {
        self.skeleton_time
    }

    /// Returns the effective physics mode for the last step.
    pub fn physics(&self) -> spine2d::Physics {
        self.physics
    }

    /// Returns the effective skeleton wind vector.
    pub fn wind(&self) -> Vec2 {
        self.wind
    }

    /// Returns the effective skeleton gravity vector.
    pub fn gravity(&self) -> Vec2 {
        self.gravity
    }

    /// Returns the latest entity-local draw bounds.
    pub fn bounds(&self) -> &SpineBounds {
        &self.bounds
    }
}

/// Playback and mixing snapshot of one current animation track entry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpineTrackState {
    track_index: usize,
    animation_name: String,
    track_time: f32,
    animation_time: f32,
    looped: bool,
    delay: f32,
    mix_duration: f32,
    mix_time: f32,
    alpha: f32,
    additive: bool,
    mix_interpolation: spine2d::MixInterpolation,
    reverse: bool,
}

/// Values used to construct a [`SpineTrackState`] snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct SpineTrackStateParts {
    /// Zero-based track index in the mixer.
    pub track_index: usize,
    /// Name of the animation on this entry.
    pub animation_name: String,
    /// Elapsed track time in seconds, which can span multiple loops.
    pub track_time: f32,
    /// Forward playback cursor in seconds within the animation's playback range.
    pub animation_time: f32,
    /// Whether the entry loops.
    pub looped: bool,
    /// The entry's start delay in seconds.
    pub delay: f32,
    /// Mix duration from the previous entry in seconds.
    pub mix_duration: f32,
    /// Elapsed mix time in seconds.
    pub mix_time: f32,
    /// Blend weight of the entry.
    pub alpha: f32,
    /// Whether the entry blends additively.
    pub additive: bool,
    /// Curve used to interpolate the mix weight.
    pub mix_interpolation: spine2d::MixInterpolation,
    /// Whether the entry samples animation in reverse.
    pub reverse: bool,
}

impl SpineTrackState {
    /// Creates an entry snapshot from its playback and mix values.
    pub fn new(parts: SpineTrackStateParts) -> Self {
        Self {
            track_index: parts.track_index,
            animation_name: parts.animation_name,
            track_time: parts.track_time,
            animation_time: parts.animation_time,
            looped: parts.looped,
            delay: parts.delay,
            mix_duration: parts.mix_duration,
            mix_time: parts.mix_time,
            alpha: parts.alpha,
            additive: parts.additive,
            mix_interpolation: parts.mix_interpolation,
            reverse: parts.reverse,
        }
    }

    fn sync(&mut self, entry: &spine2d::TrackEntry) {
        self.track_index = entry.track_index();
        if self.animation_name != entry.animation().name() {
            self.animation_name.clear();
            self.animation_name.push_str(entry.animation().name());
        }
        self.track_time = entry.track_time();
        self.animation_time = entry.animation_time();
        self.looped = entry.looped();
        self.delay = entry.delay();
        self.mix_duration = entry.mix_duration();
        self.mix_time = entry.mix_time();
        self.alpha = entry.alpha();
        self.additive = entry.additive();
        self.mix_interpolation = entry.mix_interpolation();
        self.reverse = entry.reverse();
    }

    /// Returns the zero-based track index in the mixer.
    pub fn track_index(&self) -> usize {
        self.track_index
    }

    /// Returns the animation name on this entry.
    pub fn animation_name(&self) -> &str {
        &self.animation_name
    }

    /// Returns the elapsed track time in seconds, which can span multiple loops.
    pub fn track_time(&self) -> f32 {
        self.track_time
    }

    /// Returns the time in seconds within the animation's playback range.
    pub fn animation_time(&self) -> f32 {
        self.animation_time
    }

    /// Returns whether the entry loops.
    pub fn looped(&self) -> bool {
        self.looped
    }

    /// Returns the entry's start delay in seconds.
    pub fn delay(&self) -> f32 {
        self.delay
    }

    /// Returns the mix duration from the previous entry in seconds.
    pub fn mix_duration(&self) -> f32 {
        self.mix_duration
    }

    /// Returns the elapsed mix time in seconds.
    pub fn mix_time(&self) -> f32 {
        self.mix_time
    }

    /// Returns the entry's blend weight.
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Returns whether the entry blends additively.
    pub fn additive(&self) -> bool {
        self.additive
    }

    /// Returns the curve used to interpolate the mix weight.
    pub fn mix_interpolation(&self) -> spine2d::MixInterpolation {
        self.mix_interpolation
    }

    /// Returns whether the entry samples animation in reverse.
    pub fn reverse(&self) -> bool {
        self.reverse
    }
}

/// Bevy message reporting creation or release of a Spine runtime.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpineLifecycleEvent {
    /// Entity that owns or previously owned the runtime.
    pub entity: Entity,
    /// Lifecycle transition that occurred.
    pub kind: SpineLifecycleEventKind,
}

/// Lifecycle transitions for an entity's Spine runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpineLifecycleEventKind {
    /// The runtime was created and its asset dependencies are available.
    Ready,
    /// The existing runtime was released for the given reason.
    Released(SpineReleaseReason),
}

/// Reason an existing Spine runtime was released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpineReleaseReason {
    /// The [`Spine`] component was removed.
    ComponentRemoved,
    /// The owning entity was despawned.
    EntityDespawned,
    /// A skeleton or atlas handle changed on [`Spine`].
    ComponentChanged,
    /// A dependency changed or became unavailable under the same asset handles.
    AssetReload,
}

/// Bevy message carrying a track notification or authored Spine event.
///
/// Messages are published in [`SpineSystemSet::Render`], after runtimes step in parallel.
#[derive(Message, Clone, Debug)]
pub struct SpineAnimationEvent {
    /// Entity whose mixer emitted the event.
    pub entity: Entity,
    /// Zero-based index of the emitting track.
    pub track_index: usize,
    /// Shared animation data captured at the time of emission.
    pub animation: std::sync::Arc<spine2d::Animation>,
    /// Handle identifying the entry that emitted the event, even after disposal.
    pub entry: spine2d::TrackEntryHandle,
    /// Kind of track notification or authored event.
    pub kind: SpineAnimationEventKind,
}

impl SpineAnimationEvent {
    /// Returns the captured animation's name.
    pub fn animation_name(&self) -> &str {
        self.animation.name()
    }
}

/// Notification emitted by the Spine mixer.
///
/// `Start` marks entry activation, `Interrupt` replacement, `End` the end of application,
/// and `Dispose` release of the entry. `Complete` marks a completed playback cycle and
/// `Event` carries an authored timeline event.
pub use spine2d::AnimationStateEvent as SpineAnimationEventKind;

/// Queued message targeting one entity's animation mixer.
///
/// Send the message before [`SpineSystemSet::Commands`] to apply it in the current update.
/// Commands wait on the entity while assets load and are discarded if a dependency fails.
#[derive(Message, Clone, Debug)]
pub struct SpineAnimationCommand {
    /// Entity with the target [`Spine`] component.
    pub entity: Entity,
    /// Mixer operation to execute.
    pub command: SpineAnimationCommandKind,
}

/// Queued message targeting one entity's skeleton or solver controls.
///
/// These commands run after component configuration and before animation commands.
#[derive(Message, Clone, Debug)]
pub struct SpineSkeletonCommand {
    /// Entity with the target [`Spine`] component.
    pub entity: Entity,
    /// Skeleton operation to execute.
    pub command: SpineSkeletonCommandKind,
}

impl SpineSkeletonCommand {
    /// Queues replacement of the effective solver controls.
    pub fn set_control(entity: Entity, control: SpineSkeletonControl) -> Self {
        Self {
            entity,
            command: SpineSkeletonCommandKind::SetControl(control),
        }
    }

    /// Queues a change to the effective physics mode.
    pub fn set_physics(entity: Entity, physics: spine2d::Physics) -> Self {
        Self {
            entity,
            command: SpineSkeletonCommandKind::SetPhysics(physics),
        }
    }

    /// Queues a change to the skeleton's wind vector.
    pub fn set_wind(entity: Entity, wind: Vec2) -> Self {
        Self {
            entity,
            command: SpineSkeletonCommandKind::SetWind(wind),
        }
    }

    /// Queues a change to the skeleton's gravity vector.
    pub fn set_gravity(entity: Entity, gravity: Vec2) -> Self {
        Self {
            entity,
            command: SpineSkeletonCommandKind::SetGravity(gravity),
        }
    }

    /// Queues setting the skeleton clock to the given time in seconds.
    pub fn set_time(entity: Entity, time: f32) -> Self {
        Self {
            entity,
            command: SpineSkeletonCommandKind::SetTime(time),
        }
    }

    /// Queues restoration of the setup pose before animation is applied.
    pub fn setup_pose(entity: Entity) -> Self {
        Self {
            entity,
            command: SpineSkeletonCommandKind::SetupPose,
        }
    }
}

/// Operations accepted by [`SpineSkeletonCommand`].
#[derive(Clone, Debug)]
pub enum SpineSkeletonCommandKind {
    /// Replaces the effective solver controls and applies their values to the skeleton.
    SetControl(SpineSkeletonControl),
    /// Changes the effective physics mode.
    SetPhysics(spine2d::Physics),
    /// Sets the skeleton's wind vector.
    SetWind(Vec2),
    /// Sets the skeleton's gravity vector.
    SetGravity(Vec2),
    /// Sets the skeleton clock and effective time override in seconds.
    SetTime(f32),
    /// Restores the setup pose before the active tracks are applied.
    SetupPose,
}

impl SpineAnimationCommand {
    /// Overrides settings on commands that create an animation entry.
    pub fn with_entry_settings(mut self, settings: SpineTrackEntrySettings) -> Self {
        match &mut self.command {
            SpineAnimationCommandKind::SetAnimation { settings: slot, .. }
            | SpineAnimationCommandKind::AddAnimation { settings: slot, .. }
            | SpineAnimationCommandKind::SetEmptyAnimation { settings: slot, .. }
            | SpineAnimationCommandKind::AddEmptyAnimation { settings: slot, .. } => {
                *slot = settings;
            }
            SpineAnimationCommandKind::ClearTrack { .. }
            | SpineAnimationCommandKind::ClearTracks
            | SpineAnimationCommandKind::SetEmptyAnimations { .. }
            | SpineAnimationCommandKind::SetDefaultMix { .. }
            | SpineAnimationCommandKind::SetMix { .. }
            | SpineAnimationCommandKind::ClearMixData => {}
        }
        self
    }

    /// Replaces the current and queued entries on a track with the named animation.
    pub fn set_animation(
        entity: Entity,
        track_index: usize,
        animation: impl Into<String>,
        looped: bool,
    ) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::SetAnimation {
                track_index,
                animation: animation.into(),
                looped,
                settings: SpineTrackEntrySettings::default(),
            },
        }
    }

    /// Queues an animation after the last entry, or starts it on an empty track.
    ///
    /// A non-positive `delay` is relative to the previous entry's completion less the mix time.
    pub fn add_animation(
        entity: Entity,
        track_index: usize,
        animation: impl Into<String>,
        looped: bool,
        delay: f32,
    ) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::AddAnimation {
                track_index,
                animation: animation.into(),
                looped,
                delay,
                settings: SpineTrackEntrySettings::default(),
            },
        }
    }

    /// Mixes one track out to an empty animation over the given number of seconds.
    pub fn set_empty_animation(entity: Entity, track_index: usize, mix_duration: f32) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::SetEmptyAnimation {
                track_index,
                mix_duration,
                settings: SpineTrackEntrySettings::default(),
            },
        }
    }

    /// Queues an empty animation to mix out the track after its last entry.
    pub fn add_empty_animation(
        entity: Entity,
        track_index: usize,
        mix_duration: f32,
        delay: f32,
    ) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::AddEmptyAnimation {
                track_index,
                mix_duration,
                delay,
                settings: SpineTrackEntrySettings::default(),
            },
        }
    }

    /// Mixes all active tracks out to empty animations over the given number of seconds.
    pub fn set_empty_animations(entity: Entity, mix_duration: f32) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::SetEmptyAnimations { mix_duration },
        }
    }

    /// Immediately clears the active and queued entries on one track.
    pub fn clear_track(entity: Entity, track_index: usize) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::ClearTrack { track_index },
        }
    }

    /// Immediately clears active and queued entries on all tracks.
    pub fn clear_tracks(entity: Entity) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::ClearTracks,
        }
    }

    /// Sets the mixer's fallback mix duration in seconds.
    pub fn set_default_mix(entity: Entity, default_mix: f32) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::SetDefaultMix { default_mix },
        }
    }

    /// Sets the mix duration in seconds from the named outgoing animation to the incoming one.
    pub fn set_mix(
        entity: Entity,
        from: impl Into<String>,
        to: impl Into<String>,
        duration: f32,
    ) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::SetMix {
                from: from.into(),
                to: to.into(),
                duration,
            },
        }
    }

    /// Removes all pair overrides and resets the fallback mix duration to zero.
    pub fn clear_mix_data(entity: Entity) -> Self {
        Self {
            entity,
            command: SpineAnimationCommandKind::ClearMixData,
        }
    }
}

/// Operations accepted by [`SpineAnimationCommand`].
#[derive(Clone, Debug)]
pub enum SpineAnimationCommandKind {
    /// Replaces the active entry and queue on a track.
    SetAnimation {
        /// Zero-based target track.
        track_index: usize,
        /// Name of the animation to play.
        animation: String,
        /// Whether the new entry loops.
        looped: bool,
        /// Overrides for the newly created entry.
        settings: SpineTrackEntrySettings,
    },
    /// Appends an animation to a track's queue.
    AddAnimation {
        /// Zero-based target track.
        track_index: usize,
        /// Name of the animation to play.
        animation: String,
        /// Whether the new entry loops.
        looped: bool,
        /// Start delay in seconds. Non-positive values adjust the automatic queue delay.
        delay: f32,
        /// Overrides for the newly created entry.
        settings: SpineTrackEntrySettings,
    },
    /// Replaces the current entry with an empty animation to fade out its influence.
    SetEmptyAnimation {
        /// Zero-based target track.
        track_index: usize,
        /// Fade duration in seconds.
        mix_duration: f32,
        /// Overrides for the empty entry.
        settings: SpineTrackEntrySettings,
    },
    /// Queues an empty animation to fade out the track after its last entry.
    AddEmptyAnimation {
        /// Zero-based target track.
        track_index: usize,
        /// Fade duration in seconds.
        mix_duration: f32,
        /// Start delay in seconds. Non-positive values adjust the automatic queue delay.
        delay: f32,
        /// Overrides for the queued empty entry.
        settings: SpineTrackEntrySettings,
    },
    /// Fades all active tracks out at once.
    SetEmptyAnimations {
        /// Fade duration in seconds for each track.
        mix_duration: f32,
    },
    /// Clears active and queued entries from one track immediately.
    ClearTrack {
        /// Zero-based target track.
        track_index: usize,
    },
    /// Clears active and queued entries from all tracks immediately.
    ClearTracks,
    /// Changes the mix duration used when a pair has no override.
    SetDefaultMix {
        /// Fallback mix duration in seconds.
        default_mix: f32,
    },
    /// Sets an override for one ordered animation pair.
    SetMix {
        /// Outgoing animation name.
        from: String,
        /// Incoming animation name.
        to: String,
        /// Crossfade duration in seconds.
        duration: f32,
    },
    /// Resets the fallback mix duration to zero and removes all pair overrides.
    ClearMixData,
}

/// Optional playback and mixing overrides for a newly created track entry.
///
/// Unspecified settings keep the values chosen by the mixer and the entry's command.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpineTrackEntrySettings {
    track_end: Option<f32>,
    delay: Option<f32>,
    time_scale: Option<f32>,
    looped: Option<bool>,
    mix_duration: Option<f32>,
    mix_interpolation: Option<spine2d::MixInterpolation>,
    additive: Option<bool>,
    alpha: Option<f32>,
    reverse: Option<bool>,
    shortest_rotation: Option<bool>,
    reset_rotation_directions: bool,
    alpha_attachment_threshold: Option<f32>,
    mix_attachment_threshold: Option<f32>,
    mix_draw_order_threshold: Option<f32>,
    event_threshold: Option<f32>,
    animation_start: Option<f32>,
    animation_end: Option<f32>,
    animation_last: Option<f32>,
}

impl SpineTrackEntrySettings {
    /// Creates an entry configuration with every override unset.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the track time in seconds at which the entry may be removed.
    pub fn with_track_end(mut self, track_end: f32) -> Self {
        self.track_end = Some(track_end);
        self
    }

    /// Sets the start delay in seconds. With a mix duration, non-positive values adjust the
    /// automatic delay calculated from the previous entry's completion.
    pub fn with_delay(mut self, delay: f32) -> Self {
        self.delay = Some(delay);
        self
    }

    /// Sets the playback rate multiplier for this entry.
    pub fn with_time_scale(mut self, time_scale: f32) -> Self {
        self.time_scale = Some(time_scale);
        self
    }

    /// Overrides whether this entry loops.
    pub fn with_loop(mut self, looped: bool) -> Self {
        self.looped = Some(looped);
        self
    }

    /// Overrides the duration in seconds of the mix from the previous entry.
    pub fn with_mix_duration(mut self, mix_duration: f32) -> Self {
        self.mix_duration = Some(mix_duration);
        self
    }

    /// Sets the curve used to interpolate the mix weight.
    pub fn with_mix_interpolation(mut self, mix_interpolation: spine2d::MixInterpolation) -> Self {
        self.mix_interpolation = Some(mix_interpolation);
        self
    }

    /// Sets whether to add the entry's timeline values to the underlying pose.
    pub fn with_additive(mut self, additive: bool) -> Self {
        self.additive = Some(additive);
        self
    }

    /// Sets the entry's blend weight.
    pub fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = Some(alpha);
        self
    }

    /// Sets whether the entry samples animation in reverse.
    pub fn with_reverse(mut self, reverse: bool) -> Self {
        self.reverse = Some(reverse);
        self
    }

    /// Sets whether rotation mixing always uses the shortest arc.
    pub fn with_shortest_rotation(mut self, shortest_rotation: bool) -> Self {
        self.shortest_rotation = Some(shortest_rotation);
        self
    }

    /// Clears the entry's cached rotation directions when applying these settings.
    pub fn with_reset_rotation_directions(mut self) -> Self {
        self.reset_rotation_directions = true;
        self
    }

    /// Sets the minimum entry alpha required to retain keyed attachments.
    pub fn with_alpha_attachment_threshold(mut self, threshold: f32) -> Self {
        self.alpha_attachment_threshold = Some(threshold);
        self
    }

    /// Sets the mix progress at which the outgoing entry stops retaining keyed attachments.
    pub fn with_mix_attachment_threshold(mut self, threshold: f32) -> Self {
        self.mix_attachment_threshold = Some(threshold);
        self
    }

    /// Sets the mix progress at which the outgoing entry stops applying draw order keys.
    pub fn with_mix_draw_order_threshold(mut self, threshold: f32) -> Self {
        self.mix_draw_order_threshold = Some(threshold);
        self
    }

    /// Sets the mix progress at which the outgoing entry stops emitting timeline events.
    pub fn with_event_threshold(mut self, threshold: f32) -> Self {
        self.event_threshold = Some(threshold);
        self
    }

    /// Sets the start of the animation playback range in seconds.
    pub fn with_animation_start(mut self, animation_start: f32) -> Self {
        self.animation_start = Some(animation_start);
        self
    }

    /// Sets the end of the animation playback range in seconds.
    pub fn with_animation_end(mut self, animation_end: f32) -> Self {
        self.animation_end = Some(animation_end);
        self
    }

    /// Seeds the previous sample time in seconds for timeline evaluation.
    pub fn with_animation_last(mut self, animation_last: f32) -> Self {
        self.animation_last = Some(animation_last);
        self
    }

    pub(crate) fn validate(&self) -> Result<(), spine2d::Error> {
        if let Some(value) = self.mix_duration
            && (!value.is_finite() || value < 0.0)
        {
            return Err(spine2d::Error::InvalidMixDuration { value });
        }
        for (parameter, value) in [
            ("track end", self.track_end),
            ("delay", self.delay),
            ("time scale", self.time_scale),
            ("alpha", self.alpha),
            (
                "alpha attachment threshold",
                self.alpha_attachment_threshold,
            ),
            ("mix attachment threshold", self.mix_attachment_threshold),
            ("mix draw order threshold", self.mix_draw_order_threshold),
            ("event threshold", self.event_threshold),
            ("animation start", self.animation_start),
            ("animation end", self.animation_end),
            ("animation last", self.animation_last),
        ] {
            validate_finite(parameter, value)?;
        }
        if self.mix_duration.is_none() && self.delay.is_some_and(|delay| delay < 0.0) {
            return Err(spine2d::Error::InvalidValue {
                message: "entry delay must be non-negative when set without a mix duration".into(),
            });
        }
        Ok(())
    }

    pub(crate) fn apply(
        &self,
        state: &mut spine2d::AnimationState,
        handle: spine2d::TrackEntryHandle,
        queue_delay: Option<f32>,
        empty: bool,
    ) -> Result<(), spine2d::Error> {
        if let Some(track_end) = self.track_end.or(self.mix_duration.filter(|_| empty)) {
            handle.set_track_end(state, track_end);
        }

        // Only a mix override needs to recompute the command's automatic queue delay.
        let delay = self
            .delay
            .or_else(|| queue_delay.filter(|d| self.mix_duration.is_some() && *d <= 0.0));
        match (self.mix_duration, delay) {
            (Some(mix_duration), Some(delay)) => {
                handle.set_mix_duration_with_delay(state, mix_duration, delay)
            }
            (Some(mix_duration), None) => handle.set_mix_duration(state, mix_duration),
            (None, Some(delay)) => {
                handle.set_delay(state, delay);
                Ok(())
            }
            (None, None) => Ok(()),
        }?;

        if let Some(time_scale) = self.time_scale {
            handle.set_time_scale(state, time_scale);
        }
        if let Some(looped) = self.looped {
            handle.set_loop(state, looped);
        }
        if let Some(mix_interpolation) = self.mix_interpolation {
            handle.set_mix_interpolation(state, mix_interpolation);
        }
        if let Some(additive) = self.additive {
            handle.set_additive(state, additive);
        }
        if let Some(alpha) = self.alpha {
            handle.set_alpha(state, alpha);
        }
        if let Some(reverse) = self.reverse {
            handle.set_reverse(state, reverse);
        }
        if let Some(shortest_rotation) = self.shortest_rotation {
            handle.set_shortest_rotation(state, shortest_rotation);
        }
        if self.reset_rotation_directions {
            handle.reset_rotation_directions(state);
        }
        if let Some(threshold) = self.alpha_attachment_threshold {
            handle.set_alpha_attachment_threshold(state, threshold);
        }
        if let Some(threshold) = self.mix_attachment_threshold {
            handle.set_mix_attachment_threshold(state, threshold);
        }
        if let Some(threshold) = self.mix_draw_order_threshold {
            handle.set_mix_draw_order_threshold(state, threshold);
        }
        if let Some(threshold) = self.event_threshold {
            handle.set_event_threshold(state, threshold);
        }
        if let Some(animation_start) = self.animation_start {
            handle.set_animation_start(state, animation_start);
        }
        if let Some(animation_end) = self.animation_end {
            handle.set_animation_end(state, animation_end);
        }
        if let Some(animation_last) = self.animation_last {
            handle.set_animation_last(state, animation_last);
        }
        Ok(())
    }
}

pub(crate) fn validate_finite(parameter: &str, value: Option<f32>) -> Result<(), spine2d::Error> {
    if let Some(value) = value
        && !value.is_finite()
    {
        return Err(spine2d::Error::InvalidValue {
            message: format!("{parameter} must be finite, got {value}"),
        });
    }
    Ok(())
}

/// Ordered stages of the Spine pipeline in Bevy's [`Update`] schedule.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpineSystemSet {
    /// Release removed instances and collect asset revision changes.
    Cleanup,
    /// Reconcile instances with currently available assets.
    Spawn,
    /// Schedule component configuration systems here before commands are collected.
    Config,
    /// Collect one-shot commands, including those targeting loading instances.
    Commands,
    /// Apply configuration, then commands, and advance each runtime in parallel.
    Update,
    /// Publish animation messages and synchronize draw meshes serially.
    Render,
}

/// Optional host-transform inheritance for Spine physics constraints.
///
/// In [`spine2d::Physics::Update`] mode, changes in the entity's global transform feed the
/// constraints as skeleton-local motion. The runtime establishes a baseline when tracking begins.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct SpinePhysicsMovement {
    /// Multipliers for skeleton-local X and Y motion inherited from the host's translation.
    pub position_inheritance: Vec2,
    /// Multiplier for the host's change in rotation about Z.
    pub rotation_inheritance: f32,
}

#[derive(Component, Default)]
pub(crate) struct SpinePendingCommands {
    pub(crate) skeleton: Vec<SpineSkeletonCommandKind>,
    pub(crate) animation: Vec<SpineAnimationCommandKind>,
    pub(crate) failed_dependency: Option<UntypedAssetId>,
    pub(crate) overflowed: bool,
}

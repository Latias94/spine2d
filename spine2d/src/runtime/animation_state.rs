use std::collections::{HashMap, VecDeque};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU64, Ordering},
};

use crate::{Animation, BoneTimeline, Error, Event, Skeleton, SkeletonData, Timeline};

use super::animation::{
    ANIMATION_STATE_SETUP, MixFrom, MixInterpolation, apply_attachment_state_timeline,
    apply_rotate_mixed, apply_timeline, collect_animation_events_reverse,
};

const EMPTY_ANIMATION_NAME: &str = "<empty>";
static NEXT_STATE_ID: AtomicU64 = AtomicU64::new(1);

fn empty_animation() -> Arc<Animation> {
    static EMPTY: OnceLock<Arc<Animation>> = OnceLock::new();
    Arc::clone(EMPTY.get_or_init(|| Arc::new(Animation::new(EMPTY_ANIMATION_NAME))))
}

fn validate_mix_duration(value: f32) -> Result<(), Error> {
    if !value.is_finite() || value < 0.0 {
        return Err(Error::InvalidMixDuration { value });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TimelineApplyMode {
    from: MixFrom,
    hold: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct EntryId {
    index: usize,
    generation: u32,
}

#[derive(Debug)]
struct EntrySlot {
    generation: u32,
    entry: Option<TrackEntry>,
}

/// Mix-duration configuration and shared skeleton data for an [`AnimationState`].
///
/// Lookups by animation name are O(1) with zero heap allocations.
#[derive(Clone, Debug)]
pub struct AnimationStateData {
    skeleton_data: Arc<SkeletonData>,
    default_mix: f32,
    mixes: HashMap<String, HashMap<String, f32>>,
}

impl AnimationStateData {
    /// Creates a mix table for the shared asset with an initial default mix of zero seconds.
    pub fn new(skeleton_data: Arc<SkeletonData>) -> Self {
        Self {
            skeleton_data,
            default_mix: 0.0,
            mixes: HashMap::new(),
        }
    }

    /// Borrows the shared skeleton asset used for animation lookup and identity checks.
    pub fn skeleton_data(&self) -> &Arc<SkeletonData> {
        &self.skeleton_data
    }

    /// Returns the fallback mix duration in seconds for pairs without an override.
    pub fn default_mix(&self) -> f32 {
        self.default_mix
    }

    /// Sets the fallback mix duration in seconds. Rejects negative or non-finite values.
    pub fn set_default_mix(&mut self, duration: f32) -> Result<(), Error> {
        validate_mix_duration(duration)?;
        self.default_mix = duration;
        Ok(())
    }

    /// Sets a directed mix duration in seconds from one animation to another, using names or
    /// references.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidMixDuration`] for a negative or non-finite duration,
    /// [`Error::UnknownAnimation`] for an unrecognized name, or [`Error::SkeletonDataMismatch`]
    /// for an animation belonging to a different asset.
    pub fn set_mix(
        &mut self,
        from: impl MixKeyInput,
        to: impl MixKeyInput,
        duration: f32,
    ) -> Result<(), Error> {
        validate_mix_duration(duration)?;
        let from_name = from.resolve_mix_key(self.skeleton_data.as_ref())?;
        let to_name = to.resolve_mix_key(self.skeleton_data.as_ref())?;
        self.mixes
            .entry(from_name)
            .or_default()
            .insert(to_name, duration);
        Ok(())
    }

    /// Looks up the mix duration in seconds by the two animations' names.
    pub fn mix(&self, from: &Animation, to: &Animation) -> f32 {
        self.mix_by_name(from.name(), to.name())
    }

    /// Looks up a directed mix duration by name in seconds, falling back to the default mix.
    pub fn mix_by_name(&self, from: &str, to: &str) -> f32 {
        self.mixes
            .get(from)
            .and_then(|inner| inner.get(to))
            .copied()
            .unwrap_or(self.default_mix)
    }

    /// Removes all pair-specific mixes and resets the fallback mix to zero seconds.
    pub fn clear(&mut self) {
        self.default_mix = 0.0;
        self.mixes.clear();
    }
}

/// Scoped mutable view of an [`AnimationState`]'s mix configuration.
///
/// Prevents swapping the underlying [`SkeletonData`] identity out from under active tracks while
/// keeping full ergonomic access to mix duration mutations. To switch an [`AnimationState`] to a
/// different [`SkeletonData`], use [`AnimationState::rebind_data`].
pub struct AnimationStateDataMut<'a> {
    data: &'a mut AnimationStateData,
}

impl AnimationStateDataMut<'_> {
    /// Borrows the shared skeleton asset used for animation lookup and identity checks.
    pub fn skeleton_data(&self) -> &Arc<SkeletonData> {
        self.data.skeleton_data()
    }

    /// Returns the fallback mix duration in seconds for pairs without an override.
    pub fn default_mix(&self) -> f32 {
        self.data.default_mix()
    }

    /// Sets the fallback mix duration in seconds. Rejects negative or non-finite values.
    pub fn set_default_mix(&mut self, duration: f32) -> Result<(), Error> {
        self.data.set_default_mix(duration)
    }

    /// Sets a directed mix duration in seconds. See [`AnimationStateData::set_mix`] for inputs and
    /// errors.
    pub fn set_mix(
        &mut self,
        from: impl MixKeyInput,
        to: impl MixKeyInput,
        duration: f32,
    ) -> Result<(), Error> {
        self.data.set_mix(from, to, duration)
    }

    /// Looks up the mix duration in seconds by the two animations' names.
    pub fn mix(&self, from: &Animation, to: &Animation) -> f32 {
        self.data.mix(from, to)
    }

    /// Looks up a directed mix duration by name in seconds, falling back to the default mix.
    pub fn mix_by_name(&self, from: &str, to: &str) -> f32 {
        self.data.mix_by_name(from, to)
    }

    /// Removes all pair-specific mixes and resets the fallback mix to zero seconds.
    pub fn clear(&mut self) {
        self.data.clear();
    }
}

const MAX_TRACK_INDEX: usize = 65_536;

fn validate_track_index(track_index: usize) -> Result<(), Error> {
    if track_index > MAX_TRACK_INDEX {
        return Err(Error::InvalidValue {
            message: format!(
                "track index {track_index} exceeds maximum supported track index {MAX_TRACK_INDEX}"
            ),
        });
    }
    Ok(())
}

mod sealed {
    /// Restricts animation and mix-key inputs to the types supported by this crate.
    pub trait Sealed {}
}

impl sealed::Sealed for &str {}
impl sealed::Sealed for &String {}
impl sealed::Sealed for String {}
impl sealed::Sealed for &Animation {}
impl sealed::Sealed for Animation {}
impl sealed::Sealed for &Arc<Animation> {}
impl sealed::Sealed for Arc<Animation> {}

/// Name or animation reference accepted by [`AnimationStateData::set_mix`].
#[doc(hidden)]
pub trait MixKeyInput: sealed::Sealed {
    /// Resolves the animation name after checking the supplied asset binding.
    fn resolve_mix_key(self, skeleton_data: &SkeletonData) -> Result<String, Error>;
}

impl MixKeyInput for &str {
    fn resolve_mix_key(self, skeleton_data: &SkeletonData) -> Result<String, Error> {
        if skeleton_data.find_animation(self).is_none() {
            return Err(Error::UnknownAnimation {
                name: self.to_string(),
            });
        }
        Ok(self.to_string())
    }
}

impl MixKeyInput for &String {
    fn resolve_mix_key(self, skeleton_data: &SkeletonData) -> Result<String, Error> {
        self.as_str().resolve_mix_key(skeleton_data)
    }
}

impl MixKeyInput for &Animation {
    fn resolve_mix_key(self, skeleton_data: &SkeletonData) -> Result<String, Error> {
        if let Some(id) = self.skeleton_data_id()
            && id != skeleton_data.id()
        {
            return Err(Error::SkeletonDataMismatch {
                context: "AnimationStateData::set_mix",
            });
        }
        Ok(self.name().to_string())
    }
}

impl MixKeyInput for &Arc<Animation> {
    fn resolve_mix_key(self, skeleton_data: &SkeletonData) -> Result<String, Error> {
        self.as_ref().resolve_mix_key(skeleton_data)
    }
}

/// Name or animation value accepted by [`AnimationState::set_animation`].
#[doc(hidden)]
pub trait AnimationInput: sealed::Sealed {
    /// Resolves a shared animation for the state's skeleton data.
    fn resolve_animation(self, state: &AnimationState) -> Result<Arc<Animation>, Error>;
}

impl AnimationInput for &str {
    fn resolve_animation(self, state: &AnimationState) -> Result<Arc<Animation>, Error> {
        state
            .data
            .skeleton_data
            .find_animation(self)
            .map(Arc::clone)
            .ok_or_else(|| Error::UnknownAnimation {
                name: self.to_string(),
            })
    }
}

impl AnimationInput for &String {
    fn resolve_animation(self, state: &AnimationState) -> Result<Arc<Animation>, Error> {
        self.as_str().resolve_animation(state)
    }
}

impl AnimationInput for String {
    fn resolve_animation(self, state: &AnimationState) -> Result<Arc<Animation>, Error> {
        self.as_str().resolve_animation(state)
    }
}

impl AnimationInput for &Arc<Animation> {
    fn resolve_animation(self, state: &AnimationState) -> Result<Arc<Animation>, Error> {
        validate_animation_data_id(self, &state.data.skeleton_data)?;
        Ok(Arc::clone(self))
    }
}

impl AnimationInput for Arc<Animation> {
    fn resolve_animation(self, state: &AnimationState) -> Result<Arc<Animation>, Error> {
        validate_animation_data_id(&self, &state.data.skeleton_data)?;
        Ok(self)
    }
}

impl AnimationInput for Animation {
    fn resolve_animation(self, state: &AnimationState) -> Result<Arc<Animation>, Error> {
        validate_animation_data_id(&self, &state.data.skeleton_data)?;
        Ok(Arc::new(self))
    }
}

fn validate_animation_data_id(
    animation: &Animation,
    skeleton_data: &SkeletonData,
) -> Result<(), Error> {
    if let Some(id) = animation.skeleton_data_id()
        && id != skeleton_data.id()
    {
        return Err(Error::SkeletonDataMismatch {
            context: "AnimationState animation binding",
        });
    }
    Ok(())
}

/// Playback, mixing, and queue state for one animation on a track.
/// Obtain it through [`TrackEntryHandle::entry`] and use the handle to edit its settings.
pub struct TrackEntry {
    track_index: usize,
    animation: Arc<Animation>,
    looped: bool,
    additive: bool,
    reverse: bool,
    shortest_rotation: bool,
    mixed_out: bool,

    animation_start: f32,
    animation_end: f32,
    mix_duration: f32,
    mix_time: f32,
    mix_interpolation: MixInterpolation,
    previous: Option<EntryId>,
    next: Option<EntryId>,
    mixing_from: Option<EntryId>,
    mixing_to: Option<EntryId>,
    delay: f32,
    track_time: f32,
    track_end: f32,
    time_scale: f32,

    animation_last_time: f32,
    track_last_time: f32,
    next_animation_last_time: f32,
    next_track_last_time: f32,

    alpha: f32,
    total_alpha: f32,
    alpha_attachment_threshold: f32,
    mix_attachment_threshold: f32,
    mix_draw_order_threshold: f32,
    event_threshold: f32,

    listener: Option<Box<dyn TrackEntryListener>>,
    listener_gen: u64,
    disposable: bool,

    timeline_mode: Vec<TimelineApplyMode>,
    timeline_hold_mix: Vec<Option<EntryId>>,
    rotation_state: Vec<f32>,
}

impl std::fmt::Debug for TrackEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrackEntry")
            .field("track_index", &self.track_index)
            .field("animation", &self.animation.name())
            .field("looped", &self.looped)
            .field("additive", &self.additive)
            .field("reverse", &self.reverse)
            .field("shortest_rotation", &self.shortest_rotation)
            .field("mixed_out", &self.mixed_out)
            .field("animation_start", &self.animation_start)
            .field("animation_end", &self.animation_end)
            .field("mix_duration", &self.mix_duration)
            .field("mix_time", &self.mix_time)
            .field("delay", &self.delay)
            .field("track_time", &self.track_time)
            .field("track_end", &self.track_end)
            .field("time_scale", &self.time_scale)
            .field("alpha", &self.alpha)
            .finish()
    }
}

impl TrackEntry {
    fn new(track_index: usize, animation: Arc<Animation>, looped: bool) -> Self {
        let animation_end = animation.duration();
        Self {
            track_index,
            animation,
            looped,
            additive: false,
            reverse: false,
            shortest_rotation: false,
            mixed_out: false,
            animation_start: 0.0,
            animation_end,
            mix_duration: 0.0,
            mix_time: 0.0,
            mix_interpolation: MixInterpolation::default(),
            previous: None,
            next: None,
            mixing_from: None,
            mixing_to: None,
            delay: 0.0,
            track_time: 0.0,
            track_end: f32::MAX,
            time_scale: 1.0,
            animation_last_time: -1.0,
            track_last_time: -1.0,
            next_animation_last_time: -1.0,
            next_track_last_time: -1.0,
            alpha: 1.0,
            total_alpha: 0.0,
            alpha_attachment_threshold: 0.0,
            mix_attachment_threshold: 0.0,
            mix_draw_order_threshold: 0.0,
            event_threshold: 0.0,
            listener: None,
            listener_gen: 0,
            disposable: false,
            timeline_mode: Vec::new(),
            timeline_hold_mix: Vec::new(),
            rotation_state: Vec::new(),
        }
    }

    /// Returns the zero-based track to which the entry belongs.
    pub fn track_index(&self) -> usize {
        self.track_index
    }

    /// Borrows the animation played by this entry.
    pub fn animation(&self) -> &Animation {
        self.animation.as_ref()
    }

    /// Borrows the shared animation pointer for this entry.
    pub fn animation_arc(&self) -> &Arc<Animation> {
        &self.animation
    }

    /// Returns whether playback repeats the selected animation interval.
    pub fn looped(&self) -> bool {
        self.looped
    }

    /// Returns whether the entry adds values on channels that support additive blending.
    pub fn additive(&self) -> bool {
        self.additive
    }

    /// Returns whether the entry has played for the length of its selected interval at least once.
    pub fn is_complete(&self) -> bool {
        self.track_time >= self.animation_end - self.animation_start
    }

    /// Returns whether the entry has been evaluated by an apply call.
    pub fn was_applied(&self) -> bool {
        self.next_track_last_time != -1.0
    }

    /// Returns whether the entry plays the special empty animation used for fading a track.
    pub fn is_empty_animation(&self) -> bool {
        Arc::ptr_eq(&self.animation, &empty_animation())
    }

    /// Returns whether the animation is sampled backward.
    pub fn reverse(&self) -> bool {
        self.reverse
    }

    /// Returns whether rotation mixing samples timelines directly on every frame.
    pub fn shortest_rotation(&self) -> bool {
        self.shortest_rotation
    }

    /// Returns the start of the selected playback interval in animation seconds.
    pub fn animation_start(&self) -> f32 {
        self.animation_start
    }

    /// Returns the end of the selected playback interval in animation seconds.
    pub fn animation_end(&self) -> f32 {
        self.animation_end
    }

    /// Returns the previous animation time used for event sampling, in seconds.
    pub fn animation_last(&self) -> f32 {
        self.animation_last_time
    }

    /// Returns the delay in seconds. For a queued entry it is measured on the preceding track
    /// entry's clock. For a current entry it is a countdown.
    pub fn delay(&self) -> f32 {
        self.delay
    }

    /// Returns elapsed playback time on this entry in seconds, before looping or clamping.
    pub fn track_time(&self) -> f32 {
        self.track_time
    }

    /// Returns the last applied track time recorded by the update, in seconds.
    pub fn track_last(&self) -> f32 {
        self.track_last_time
    }

    /// Returns the track time in seconds after which the entry can be removed.
    pub fn track_end(&self) -> f32 {
        self.track_end
    }

    /// Returns the time multiplier for this entry's playback clock.
    pub fn time_scale(&self) -> f32 {
        self.time_scale
    }

    /// Returns the duration of the mix from the outgoing entry in seconds.
    pub fn mix_duration(&self) -> f32 {
        self.mix_duration
    }

    /// Returns time spent mixing in seconds, measured on the animation state's clock.
    pub fn mix_time(&self) -> f32 {
        self.mix_time
    }

    /// Returns the easing curve for this entry's incoming blend.
    pub fn mix_interpolation(&self) -> MixInterpolation {
        self.mix_interpolation
    }

    /// Returns the entry's blend weight before the transition's mix factor.
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Returns the minimum effective alpha required to apply attachment keys.
    pub fn alpha_attachment_threshold(&self) -> f32 {
        self.alpha_attachment_threshold
    }

    /// Returns the mix progress at which outgoing attachment keys stop being applied.
    pub fn mix_attachment_threshold(&self) -> f32 {
        self.mix_attachment_threshold
    }

    /// Returns the mix progress at which outgoing draw order keys stop being applied.
    pub fn mix_draw_order_threshold(&self) -> f32 {
        self.mix_draw_order_threshold
    }

    /// Returns the mix progress at which the outgoing animation stops emitting keyed events.
    pub fn event_threshold(&self) -> f32 {
        self.event_threshold
    }

    /// Returns the sample time in seconds within the selected interval, before reverse playback is
    /// applied.
    pub fn animation_time(&self) -> f32 {
        if self.looped {
            let duration = self.animation_end - self.animation_start;
            if duration == 0.0 {
                return self.animation_start;
            }
            self.track_time % duration + self.animation_start
        } else {
            (self.track_time + self.animation_start).min(self.animation_end)
        }
    }

    /// Returns the track time when this entry will next complete, in seconds.
    /// Once a non-looping entry has completed, returns its elapsed track time.
    pub fn track_complete(&self) -> f32 {
        let duration = self.animation_end - self.animation_start;
        if duration != 0.0 {
            if self.looped {
                return duration * (1.0 + (self.track_time / duration).trunc());
            }
            if self.track_time < duration {
                return duration;
            }
        }
        self.track_time
    }

    pub(crate) fn mix_percent(&self) -> f32 {
        if self.mix_duration == 0.0 {
            return 1.0;
        }
        let mix = self.mix_time / self.mix_duration;
        if mix >= 1.0 {
            return 1.0;
        }
        if self.mix_interpolation == MixInterpolation::Linear {
            return mix;
        }
        self.mix_interpolation.apply(mix).clamp(0.0, 1.0)
    }
}

/// Generational handle to a track entry in a particular [`AnimationState`].
/// Entry access and playback edits go through the originating state. A handle expires when its
/// entry is reclaimed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TrackEntryHandle {
    state_id: u64,
    id: EntryId,
}

impl TrackEntryHandle {
    /// Borrows the live entry if the handle belongs to `state` and its generation is still valid.
    pub fn entry<'a>(&self, state: &'a AnimationState) -> Option<&'a TrackEntry> {
        state.entry_for_handle(*self)
    }

    /// Returns the outgoing entry being mixed into this one, if it is still live.
    pub fn mixing_from(&self, state: &AnimationState) -> Option<TrackEntryHandle> {
        state
            .entry_for_handle(*self)
            .and_then(|e| e.mixing_from)
            .filter(|&id| state.entry(id).is_some())
            .map(|id| state.handle(id))
    }

    /// Returns the incoming entry into which this one is mixing, if it is still live.
    pub fn mixing_to(&self, state: &AnimationState) -> Option<TrackEntryHandle> {
        state
            .entry_for_handle(*self)
            .and_then(|e| e.mixing_to)
            .filter(|&id| state.entry(id).is_some())
            .map(|id| state.handle(id))
    }

    /// Returns the preceding entry while this entry is queued.
    pub fn previous(&self, state: &AnimationState) -> Option<TrackEntryHandle> {
        state
            .entry_for_handle(*self)
            .and_then(|e| e.previous)
            .filter(|&id| state.entry(id).is_some())
            .map(|id| state.handle(id))
    }

    /// Returns the next queued entry, if it is still live.
    pub fn next(&self, state: &AnimationState) -> Option<TrackEntryHandle> {
        state
            .entry_for_handle(*self)
            .and_then(|e| e.next)
            .filter(|&id| state.entry(id).is_some())
            .map(|id| state.handle(id))
    }

    /// Returns whether the next queued entry's delay has elapsed at the last applied track time.
    pub fn is_next_ready(&self, state: &AnimationState) -> bool {
        let Some(entry) = state.entry_for_handle(*self) else {
            return false;
        };
        let Some(next) = self
            .next(state)
            .and_then(|handle| state.entry_for_handle(handle))
        else {
            return false;
        };
        entry.next_track_last_time - next.delay >= 0.0
    }

    fn with_entry_mut(&self, state: &mut AnimationState, f: impl FnOnce(&mut TrackEntry)) {
        if self.state_id != state.state_id {
            return;
        }
        if let Some(entry) = state.entry_mut(self.id) {
            f(entry);
        }
    }

    /// Installs a callback for this entry's events, replacing any existing entry listener.
    pub fn set_listener<L: TrackEntryListener + 'static>(
        &self,
        state: &mut AnimationState,
        listener: L,
    ) {
        self.with_entry_mut(state, |entry| {
            entry.listener = Some(Box::new(listener));
            entry.listener_gen = entry.listener_gen.wrapping_add(1);
        });
    }

    /// Removes this entry's listener if the entry is still live.
    pub fn clear_listener(&self, state: &mut AnimationState) {
        self.with_entry_mut(state, |entry| {
            entry.listener = None;
            entry.listener_gen = entry.listener_gen.wrapping_add(1);
        });
    }

    /// Sets the track time in seconds at which the entry can finish and be cleared.
    pub fn set_track_end(&self, state: &mut AnimationState, track_end: f32) {
        self.with_entry_mut(state, |entry| {
            entry.track_end = track_end;
        });
    }

    /// Replaces the animation on this entry, retaining its existing playback interval and timing.
    /// Returns [`Error::SkeletonDataMismatch`] if the animation belongs to a different asset.
    pub fn set_animation(
        &self,
        state: &mut AnimationState,
        animation: Arc<Animation>,
    ) -> Result<(), Error> {
        validate_animation_data_id(&animation, &state.data.skeleton_data)?;
        self.with_entry_mut(state, |entry| {
            entry.animation = animation;
        });
        state.animations_changed = true;
        Ok(())
    }

    /// Sets the delay in seconds. Negative values and `NaN` are ignored.
    pub fn set_delay(&self, state: &mut AnimationState, delay: f32) {
        if delay.is_nan() || delay < 0.0 {
            return;
        }
        self.with_entry_mut(state, |entry| {
            entry.delay = delay;
        });
    }

    /// Sets the playback time multiplier for this entry. Mix time uses the state's clock.
    pub fn set_time_scale(&self, state: &mut AnimationState, time_scale: f32) {
        self.with_entry_mut(state, |entry| {
            entry.time_scale = time_scale;
        });
    }

    /// Seeks the entry's playback clock to `track_time` seconds.
    pub fn set_track_time(&self, state: &mut AnimationState, track_time: f32) {
        self.with_entry_mut(state, |entry| {
            entry.track_time = track_time;
        });
    }

    /// Controls whether this entry repeats the selected interval.
    pub fn set_loop(&self, state: &mut AnimationState, looped: bool) {
        self.with_entry_mut(state, |entry| {
            entry.looped = looped;
        });
    }

    /// Enables additive application on timelines that support it.
    pub fn set_additive(&self, state: &mut AnimationState, additive: bool) {
        self.with_entry_mut(state, |entry| {
            entry.additive = additive;
        });
        state.animations_changed = true;
    }

    /// Sets the incoming mix duration in seconds. Rejects negative or non-finite values.
    pub fn set_mix_duration(
        &self,
        state: &mut AnimationState,
        mix_duration: f32,
    ) -> Result<(), Error> {
        validate_mix_duration(mix_duration)?;
        self.with_entry_mut(state, |entry| {
            entry.mix_duration = mix_duration;
        });
        Ok(())
    }

    /// Sets the incoming mix duration and delay in seconds.
    /// A nonpositive delay offsets the end of the mix from the preceding entry's completion.
    /// Rejects negative or non-finite mix durations.
    pub fn set_mix_duration_with_delay(
        &self,
        state: &mut AnimationState,
        mix_duration: f32,
        delay: f32,
    ) -> Result<(), Error> {
        validate_mix_duration(mix_duration)?;
        let previous_track_complete = state
            .entry_for_handle(*self)
            .and_then(|entry| entry.previous)
            .and_then(|prev| state.entry(prev))
            .map(TrackEntry::track_complete);
        let resolved_delay = if delay <= 0.0 {
            previous_track_complete
                .map(|track_complete| (delay + track_complete - mix_duration).max(0.0))
                .unwrap_or(0.0)
        } else {
            delay
        };
        self.with_entry_mut(state, |entry| {
            entry.mix_duration = mix_duration;
            entry.delay = resolved_delay;
        });
        Ok(())
    }

    /// Sets time elapsed in the incoming mix, in seconds.
    pub fn set_mix_time(&self, state: &mut AnimationState, mix_time: f32) {
        self.with_entry_mut(state, |entry| {
            entry.mix_time = mix_time;
        });
    }

    /// Sets the easing curve for this entry's incoming mix.
    pub fn set_mix_interpolation(
        &self,
        state: &mut AnimationState,
        mix_interpolation: MixInterpolation,
    ) {
        self.with_entry_mut(state, |entry| {
            entry.mix_interpolation = mix_interpolation;
        });
    }

    /// Sets the entry's blend weight before mix progress is taken into account.
    pub fn set_alpha(&self, state: &mut AnimationState, alpha: f32) {
        self.with_entry_mut(state, |entry| {
            entry.alpha = alpha;
        });
    }

    /// Selects backward or forward animation sampling.
    pub fn set_reverse(&self, state: &mut AnimationState, reverse: bool) {
        self.with_entry_mut(state, |entry| {
            entry.reverse = reverse;
        });
    }

    /// Selects direct rotation sampling for the mix. When disabled, the mix retains its initial
    /// rotation direction.
    pub fn set_shortest_rotation(&self, state: &mut AnimationState, shortest_rotation: bool) {
        self.with_entry_mut(state, |entry| {
            entry.shortest_rotation = shortest_rotation;
        });
    }

    /// Clears remembered rotation directions so the next mix sample can choose them anew.
    pub fn reset_rotation_directions(&self, state: &mut AnimationState) {
        self.with_entry_mut(state, |entry| {
            entry.rotation_state.clear();
        });
    }

    /// Sets the minimum effective weight for applying attachment keys.
    pub fn set_alpha_attachment_threshold(&self, state: &mut AnimationState, threshold: f32) {
        self.with_entry_mut(state, |entry| {
            entry.alpha_attachment_threshold = threshold;
        });
    }

    /// Sets the outgoing mix progress cutoff for applying attachment keys.
    pub fn set_mix_attachment_threshold(&self, state: &mut AnimationState, threshold: f32) {
        self.with_entry_mut(state, |entry| {
            entry.mix_attachment_threshold = threshold;
        });
    }

    /// Sets the outgoing mix progress cutoff for retaining draw order keys.
    pub fn set_mix_draw_order_threshold(&self, state: &mut AnimationState, threshold: f32) {
        self.with_entry_mut(state, |entry| {
            entry.mix_draw_order_threshold = threshold;
        });
    }

    /// Sets the outgoing mix progress cutoff for collecting keyed events.
    pub fn set_event_threshold(&self, state: &mut AnimationState, threshold: f32) {
        self.with_entry_mut(state, |entry| {
            entry.event_threshold = threshold;
        });
    }

    /// Sets the beginning of the playback interval in animation seconds.
    pub fn set_animation_start(&self, state: &mut AnimationState, animation_start: f32) {
        self.with_entry_mut(state, |entry| {
            entry.animation_start = animation_start;
        });
    }

    /// Sets the end of the playback interval in animation seconds.
    pub fn set_animation_end(&self, state: &mut AnimationState, animation_end: f32) {
        self.with_entry_mut(state, |entry| {
            entry.animation_end = animation_end;
        });
    }

    /// Sets the previous sample time in seconds used to determine which keys have been crossed.
    pub fn set_animation_last(&self, state: &mut AnimationState, animation_last: f32) {
        self.with_entry_mut(state, |entry| {
            entry.animation_last_time = animation_last;
            entry.next_animation_last_time = animation_last;
        });
    }
}

/// Track lifecycle notification or user-defined event emitted during animation playback.
#[derive(Clone, Debug)]
pub enum AnimationStateEvent {
    /// An entry has become current on a track.
    Start,
    /// An entry has been replaced and may continue contributing during a mix.
    Interrupt,
    /// An entry that was current has finished contributing to its track.
    End,
    /// An entry is ready to be reclaimed, including a queued entry removed before it starts.
    Dispose,
    /// Playback reached the end of its selected interval or completed a loop.
    Complete,
    /// A user-defined event key was crossed during playback.
    Event(Event),
}

/// Owned event snapshot emitted by [`AnimationState::update_with_events`] and
/// [`AnimationState::apply_with_events`].
///
/// Captures `track_index` and `Arc<Animation>` at dispatch time (before `Dispose` frees the
/// entry slot) with zero extra heap allocation for the animation name.
#[derive(Clone, Debug)]
pub struct AnimationEventRecord {
    /// Index of the track that dispatched the event.
    pub track_index: usize,
    /// Shared animation played by the entry when the event was dispatched.
    pub animation: Arc<Animation>,
    /// Entry handle captured at dispatch. It may be stale after disposal.
    pub entry: TrackEntryHandle,
    /// Lifecycle notification or keyed payload.
    pub event: AnimationStateEvent,
}

impl AnimationEventRecord {
    /// Borrows the animation name stored through the shared animation pointer.
    pub fn animation_name(&self) -> &str {
        self.animation.name()
    }
}

/// Callback for notifications from one [`TrackEntry`].
/// Compatible `FnMut` closures implement this trait.
pub trait TrackEntryListener: Send + Sync {
    /// Receives a notification with access to the state and the originating entry handle.
    fn on_event(
        &mut self,
        state: &mut AnimationState,
        entry: TrackEntryHandle,
        event: &AnimationStateEvent,
    );
}

impl<F> TrackEntryListener for F
where
    F: FnMut(&mut AnimationState, TrackEntryHandle, &AnimationStateEvent) + Send + Sync,
{
    fn on_event(
        &mut self,
        state: &mut AnimationState,
        entry: TrackEntryHandle,
        event: &AnimationStateEvent,
    ) {
        self(state, entry, event);
    }
}

/// Callback for notifications from all tracks in one [`AnimationState`].
/// Compatible `FnMut` closures implement this trait.
pub trait AnimationStateListener: Send + Sync {
    /// Receives each dispatched notification with its originating entry handle.
    fn on_event(
        &mut self,
        state: &mut AnimationState,
        entry: TrackEntryHandle,
        event: &AnimationStateEvent,
    );
}

impl<F> AnimationStateListener for F
where
    F: FnMut(&mut AnimationState, TrackEntryHandle, &AnimationStateEvent) + Send + Sync,
{
    fn on_event(
        &mut self,
        state: &mut AnimationState,
        entry: TrackEntryHandle,
        event: &AnimationStateEvent,
    ) {
        self(state, entry, event);
    }
}

#[derive(Clone, Debug)]
struct QueuedEvent {
    entry: EntryId,
    event: AnimationStateEvent,
}

#[derive(Default)]
struct Track {
    current: Option<EntryId>,
    queue: VecDeque<EntryId>,
}

/// Multi-track Spine 4.3 animation mixer (`Send + Sync`, zero steady-state allocations).
pub struct AnimationState {
    state_id: u64,
    data: AnimationStateData,
    tracks: Vec<Track>,
    entries: Vec<EntrySlot>,
    free_list: Vec<usize>,
    event_queue: VecDeque<QueuedEvent>,
    pending_events: VecDeque<QueuedEvent>,
    events_scratch: Vec<Event>,
    chain_scratch: Vec<EntryId>,
    time_scale: f32,
    listener: Option<Box<dyn AnimationStateListener>>,
    listener_gen: u64,
    pub(crate) drain_disabled: bool,
    manual_track_entry_disposal: bool,
    pending_manual_disposals: Vec<EntryId>,
    animations_changed: bool,
    property_ids: HashMap<u64, EntryId>,
    unkeyed_state: i32,
}

impl AnimationState {
    /// Creates a state with the supplied mix table, no tracks, and a time scale of `1.0`.
    pub fn new(data: AnimationStateData) -> Self {
        Self {
            state_id: NEXT_STATE_ID.fetch_add(1, Ordering::Relaxed),
            data,
            tracks: Vec::new(),
            entries: Vec::new(),
            free_list: Vec::new(),
            event_queue: VecDeque::with_capacity(8),
            pending_events: VecDeque::with_capacity(8),
            events_scratch: Vec::new(),
            chain_scratch: Vec::new(),
            time_scale: 1.0,
            listener: None,
            listener_gen: 0,
            drain_disabled: false,
            manual_track_entry_disposal: false,
            pending_manual_disposals: Vec::new(),
            animations_changed: false,
            property_ids: HashMap::new(),
            unkeyed_state: 0,
        }
    }

    /// Installs a state-wide event callback, replacing any existing listener.
    pub fn set_listener<L: AnimationStateListener + 'static>(&mut self, listener: L) {
        self.listener = Some(Box::new(listener));
        self.listener_gen = self.listener_gen.wrapping_add(1);
    }

    /// Removes the state-wide event listener.
    pub fn clear_listener(&mut self) {
        self.listener = None;
        self.listener_gen = self.listener_gen.wrapping_add(1);
    }

    /// Defers dispatch of queued events until event queue draining is re-enabled.
    pub fn disable_queue(&mut self) {
        self.drain_disabled = true;
    }

    /// Re-enables event dispatch on subsequent operations that drain the queue.
    pub fn enable_queue(&mut self) {
        self.drain_disabled = false;
    }

    /// Controls whether entries reaching disposal must be reclaimed with
    /// [`Self::dispose_track_entry`].
    pub fn set_manual_track_entry_disposal(&mut self, manual: bool) {
        self.manual_track_entry_disposal = manual;
    }

    /// Returns whether disposed entries remain allocated until explicitly reclaimed.
    pub fn manual_track_entry_disposal(&self) -> bool {
        self.manual_track_entry_disposal
    }

    /// Reclaims a track entry that has entered the `Dispose` lifecycle under manual disposal.
    ///
    /// Ignores entries that are still active or queued on a track so callers cannot corrupt track
    /// queues by prematurely disposing live handles.
    pub fn dispose_track_entry(&mut self, handle: TrackEntryHandle) {
        if handle.state_id != self.state_id {
            return;
        }
        let is_disposable = self.entry(handle.id).is_some_and(|e| e.disposable);
        if !is_disposable {
            return;
        }
        if self.drain_disabled {
            self.pending_manual_disposals.push(handle.id);
        } else {
            self.free_entry(handle.id);
        }
    }

    /// Returns the time multiplier applied to updates for all tracks.
    pub fn time_scale(&self) -> f32 {
        self.time_scale
    }

    /// Sets the state-wide multiplier for playback and mix clocks.
    pub fn set_time_scale(&mut self, time_scale: f32) {
        self.time_scale = time_scale;
    }

    /// Borrows the asset binding and mix-duration table.
    pub fn data(&self) -> &AnimationStateData {
        &self.data
    }

    /// Allows editing mix durations while retaining the current skeleton asset binding.
    pub fn data_mut(&mut self) -> AnimationStateDataMut<'_> {
        AnimationStateDataMut {
            data: &mut self.data,
        }
    }

    /// Clears all tracks and rebinds this state to a new [`AnimationStateData`] (for example on
    /// skeleton hot-reload).
    pub fn rebind_data(&mut self, data: AnimationStateData) {
        self.clear_tracks();
        self.data = data;
    }

    /// Returns the number of track slots, including gaps before the highest allocated track index.
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// Returns the live current entry on a track, if one exists.
    pub fn track(&self, track_index: usize) -> Option<TrackEntryHandle> {
        let id = self.tracks.get(track_index)?.current?;
        self.entry(id)?;
        Some(self.handle(id))
    }

    /// Iterates over current entries in track order, yielding `None` for empty track slots.
    pub fn tracks(&self) -> impl ExactSizeIterator<Item = Option<TrackEntryHandle>> + '_ {
        self.tracks.iter().map(|t| {
            t.current
                .filter(|&id| self.entry(id).is_some())
                .map(|id| self.handle(id))
        })
    }

    fn handle(&self, id: EntryId) -> TrackEntryHandle {
        TrackEntryHandle {
            state_id: self.state_id,
            id,
        }
    }

    fn entry_for_handle(&self, handle: TrackEntryHandle) -> Option<&TrackEntry> {
        if handle.state_id != self.state_id {
            return None;
        }
        self.entry(handle.id)
    }

    fn mix_duration_from_last(&self, last: Option<EntryId>, animation_name: &str) -> f32 {
        last.and_then(|last_id| {
            self.entry(last_id).map(|last_ref| {
                self.data
                    .mix_by_name(last_ref.animation.name(), animation_name)
            })
        })
        .unwrap_or(0.0)
    }

    fn compute_mix_from(&mut self, track_id: EntryId, timeline: &Timeline, ids: &[u64]) -> MixFrom {
        let mut mix_from = MixFrom::Setup;
        for (i, &id) in ids.iter().enumerate() {
            match self.property_ids.get(&id).copied() {
                None => {
                    self.property_ids.insert(id, track_id);
                }
                Some(owner) if owner == track_id => mix_from = MixFrom::First,
                Some(_) => {
                    for &rest_id in ids.iter().skip(i + 1) {
                        self.property_ids.entry(rest_id).or_insert(track_id);
                    }
                    return MixFrom::Current;
                }
            }
        }

        if matches!(timeline, Timeline::DrawOrderFolder(_)) {
            let draw_order_id = crate::draw_order_property_id();
            if let Some(owner) = self.property_ids.get(&draw_order_id).copied() {
                return if owner == track_id {
                    MixFrom::First
                } else {
                    MixFrom::Current
                };
            }
        }

        mix_from
    }

    fn animations_changed(&mut self) {
        self.animations_changed = false;

        let tracks_len = self.tracks.len();
        for track_idx in 0..tracks_len {
            let Some(track_id) = self.tracks[track_idx].current else {
                continue;
            };
            // Upstream #3184 (1ad4e94bc): skip entries with delay > 0!
            if self.entry(track_id).is_none_or(|e| e.delay > 0.0) {
                continue;
            }

            let mut entry_id = track_id;
            while let Some(from) = self.entry(entry_id).and_then(|e| e.mixing_from) {
                entry_id = from;
            }

            self.chain_scratch.clear();
            let mut cur = Some(entry_id);
            while let Some(id) = cur {
                self.chain_scratch.push(id);
                cur = self.entry(id).and_then(|e| e.mixing_to);
            }

            let chain = std::mem::take(&mut self.chain_scratch);
            for &id in &chain {
                self.compute_hold(id, track_id);
            }
            self.chain_scratch = chain;
        }

        self.property_ids.clear();
    }

    fn compute_hold(&mut self, entry_id: EntryId, track_id: EntryId) {
        let (animation, to_id, entry_additive, mut timeline_mode, mut timeline_hold_mix) =
            match self.entry_mut(entry_id) {
                Some(entry) => (
                    Arc::clone(&entry.animation),
                    entry.mixing_to,
                    entry.additive,
                    std::mem::take(&mut entry.timeline_mode),
                    std::mem::take(&mut entry.timeline_hold_mix),
                ),
                None => return,
            };

        let timelines = animation.timelines();
        let count = timelines.len();
        timeline_mode.clear();
        timeline_mode.resize(
            count,
            TimelineApplyMode {
                from: MixFrom::Setup,
                hold: false,
            },
        );
        timeline_hold_mix.clear();
        timeline_hold_mix.resize(count, None);

        for (i, timeline) in timelines.iter().enumerate() {
            let prop_ids = timeline.property_ids();
            let ids = prop_ids.as_slice();
            let mix_from = self.compute_mix_from(track_id, timeline, ids);
            timeline_mode[i].from = mix_from;

            let timeline_additive = timeline.is_additive_supported();
            if entry_additive && timeline_additive {
                continue;
            }

            // Upstream #3184 (1ad4e94bc): Hold if next entry overwrites this property, and record
            // the first subsequent entry that does not overwrite it (even if mix_duration == 0).
            if let Some(to_id) = to_id
                && !timeline.is_instant()
            {
                let to_overwrites = self.entry(to_id).is_some_and(|to| {
                    !(to.additive && timeline_additive) && to.animation.has_timeline(ids)
                });
                if to_overwrites {
                    timeline_mode[i].hold = true;
                    let mut next = self.entry(to_id).and_then(|e| e.mixing_to);
                    while let Some(next_id) = next {
                        let Some(next_entry) = self.entry(next_id) else {
                            break;
                        };
                        if (next_entry.additive && timeline_additive)
                            || !next_entry.animation.has_timeline(ids)
                        {
                            timeline_hold_mix[i] = Some(next_id);
                            break;
                        }
                        next = next_entry.mixing_to;
                    }
                }
            }
        }

        if let Some(entry) = self.entry_mut(entry_id) {
            entry.timeline_mode = timeline_mode;
            entry.timeline_hold_mix = timeline_hold_mix;
        }
    }

    /// Makes an animation current on a track, clears queued successors, and returns its handle.
    /// Pass an animation name, owned animation, or shared animation pointer. The prior entry can
    /// mix out.
    ///
    /// # Errors
    ///
    /// Returns an error if the track index is above the supported limit, the name is unknown,
    /// or the animation is bound to a different skeleton asset.
    pub fn set_animation(
        &mut self,
        track_index: usize,
        animation: impl AnimationInput,
        looped: bool,
    ) -> Result<TrackEntryHandle, Error> {
        validate_track_index(track_index)?;
        let animation = animation.resolve_animation(self)?;
        Ok(self.set_animation_internal(track_index, animation, looped))
    }

    /// Replaces the track with an empty animation, fading out its contribution over `mix_duration`
    /// seconds.
    /// Returns an error for a track index above the supported limit or a negative or non-finite
    /// duration.
    pub fn set_empty_animation(
        &mut self,
        track_index: usize,
        mix_duration: f32,
    ) -> Result<TrackEntryHandle, Error> {
        validate_track_index(track_index)?;
        validate_mix_duration(mix_duration)?;
        let handle = self.set_animation_internal(track_index, empty_animation(), false);
        if let Some(entry) = self.entry_mut(handle.id) {
            entry.mix_duration = mix_duration;
            entry.track_end = mix_duration;
        }
        Ok(handle)
    }

    /// Fades every current track to an empty animation over `mix_duration` seconds.
    /// Rejects negative or non-finite durations.
    pub fn set_empty_animations(&mut self, mix_duration: f32) -> Result<(), Error> {
        validate_mix_duration(mix_duration)?;
        let old_drain_disabled = self.drain_disabled;
        self.drain_disabled = true;
        for track_index in 0..self.tracks.len() {
            if self.tracks[track_index].current.is_some() {
                let handle = self.set_animation_internal(track_index, empty_animation(), false);
                if let Some(entry) = self.entry_mut(handle.id) {
                    entry.mix_duration = mix_duration;
                    entry.track_end = mix_duration;
                }
            }
        }
        self.drain_disabled = old_drain_disabled;
        self.drain_event_queue(None);
        Ok(())
    }

    fn set_animation_internal(
        &mut self,
        track_index: usize,
        animation: Arc<Animation>,
        looped: bool,
    ) -> TrackEntryHandle {
        self.ensure_track(track_index);

        let mut interrupt = true;
        let current = self.tracks[track_index].current;
        let mut from_for_mix = current;

        if let Some(old_id) = current {
            let same_unapplied = self.entry(old_id).is_some_and(|e| {
                e.next_track_last_time == -1.0 && Arc::ptr_eq(&e.animation, &animation)
            });
            if same_unapplied {
                // Match spine-cpp: do not mix from an unapplied entry with the same animation.
                let prev_from = self.entry(old_id).and_then(|e| e.mixing_from);
                self.tracks[track_index].current = prev_from;
                push_event(
                    &mut self.event_queue,
                    old_id,
                    AnimationStateEvent::Interrupt,
                );
                push_event(&mut self.event_queue, old_id, AnimationStateEvent::End);
                self.animations_changed = true;
                self.clear_next_for_track(track_index, old_id);
                from_for_mix = prev_from;
                interrupt = false;
            } else {
                self.clear_next_for_track(track_index, old_id);
            }
        }

        let entry_id = self.new_track_entry(track_index, animation, looped, from_for_mix);
        self.set_track(track_index, entry_id, interrupt);
        self.drain_event_queue(None);
        self.handle(entry_id)
    }

    /// Queues an animation after the last entry on the track, or makes it current on an empty
    /// track.
    ///
    /// A positive `delay` is measured in seconds on the preceding entry's track clock. For a zero
    /// or
    /// negative delay, the mix is scheduled to end at the preceding entry's completion plus that
    /// offset,
    /// subject to clamping the start time to zero. On an empty track a positive delay postpones
    /// playback.
    ///
    /// # Errors
    ///
    /// Returns an error if the track index is above the supported limit, the name is unknown,
    /// or the animation belongs to a different asset.
    pub fn add_animation(
        &mut self,
        track_index: usize,
        animation: impl AnimationInput,
        looped: bool,
        delay: f32,
    ) -> Result<TrackEntryHandle, Error> {
        validate_track_index(track_index)?;
        let animation = animation.resolve_animation(self)?;
        Ok(self.add_animation_internal(track_index, animation, looped, delay))
    }

    /// Queues a fade to an empty animation over `mix_duration` seconds.
    /// The delay follows [`Self::add_animation`] using the provided mix duration. Returns an error
    /// for a track index above the supported limit or a negative or non-finite duration.
    pub fn add_empty_animation(
        &mut self,
        track_index: usize,
        mix_duration: f32,
        delay: f32,
    ) -> Result<TrackEntryHandle, Error> {
        validate_track_index(track_index)?;
        validate_mix_duration(mix_duration)?;
        let clean_delay = if delay.is_nan() { 0.0 } else { delay };
        let handle =
            self.add_animation_internal(track_index, empty_animation(), false, clean_delay);
        if let Some(entry) = self.entry_mut(handle.id) {
            if clean_delay <= 0.0 {
                entry.delay = (entry.delay + entry.mix_duration - mix_duration).max(0.0);
            }
            entry.mix_duration = mix_duration;
            entry.track_end = mix_duration;
        }
        Ok(handle)
    }

    fn add_animation_internal(
        &mut self,
        track_index: usize,
        animation: Arc<Animation>,
        looped: bool,
        mut delay: f32,
    ) -> TrackEntryHandle {
        if delay.is_nan() {
            delay = 0.0;
        }
        self.ensure_track(track_index);
        let last = {
            let track = &self.tracks[track_index];
            track.queue.back().copied().or(track.current)
        };

        let entry_id = self.new_track_entry(track_index, animation, looped, last);

        if let Some(last_id) = last {
            if let Some(last_entry) = self.entry_mut(last_id) {
                last_entry.next = Some(entry_id);
            }
            let last_complete = self
                .entry(last_id)
                .map(TrackEntry::track_complete)
                .unwrap_or(0.0);
            let mix_duration = self.entry(entry_id).map(|e| e.mix_duration).unwrap_or(0.0);
            if delay <= 0.0 {
                delay = (delay + last_complete - mix_duration).max(0.0);
            }
            if let Some(entry) = self.entry_mut(entry_id) {
                entry.previous = Some(last_id);
                entry.delay = delay;
            }
            self.tracks[track_index].queue.push_back(entry_id);
        } else {
            self.set_track(track_index, entry_id, true);
            self.drain_event_queue(None);
            if delay < 0.0 {
                delay = 0.0;
            }
            if let Some(entry) = self.entry_mut(entry_id) {
                entry.delay = delay;
            }
        }

        self.handle(entry_id)
    }

    fn new_track_entry(
        &mut self,
        track_index: usize,
        animation: Arc<Animation>,
        looped: bool,
        last: Option<EntryId>,
    ) -> EntryId {
        let mix_duration = self.mix_duration_from_last(last, animation.name());
        let mut entry = TrackEntry::new(track_index, animation, looped);
        entry.mix_duration = mix_duration;
        self.alloc_entry(entry)
    }

    fn set_track(&mut self, index: usize, current_id: EntryId, interrupt: bool) {
        self.ensure_track(index);
        let from = self.tracks[index].current;
        self.tracks[index].current = Some(current_id);
        if let Some(current) = self.entry_mut(current_id) {
            current.previous = None;
        }

        if let Some(from_id) = from {
            if let Some(f) = self.entry_mut(from_id) {
                f.next = None;
                f.mixing_to = Some(current_id);
                f.rotation_state.clear();
                // Upstream #3184 (1ad4e94bc): reset mixed_out in case entry was applied past track_end.
                f.mixed_out = false;
            }
            if interrupt {
                push_event(
                    &mut self.event_queue,
                    from_id,
                    AnimationStateEvent::Interrupt,
                );
            }
            if let Some(current) = self.entry_mut(current_id) {
                current.mixing_from = Some(from_id);
                current.mix_time = 0.0;
            }
        }

        push_event(
            &mut self.event_queue,
            current_id,
            AnimationStateEvent::Start,
        );
        self.animations_changed = true;
    }

    fn clear_next_for_track(&mut self, track_index: usize, entry_id: EntryId) {
        if let Some(e) = self.entry_mut(entry_id) {
            e.next = None;
        }
        while let Some(queued) = self.tracks[track_index].queue.pop_front() {
            if let Some(q) = self.entry_mut(queued) {
                q.previous = None;
                q.next = None;
            }
            push_event(&mut self.event_queue, queued, AnimationStateEvent::Dispose);
        }
    }

    /// Advances track and mix clocks by `delta` seconds and processes scheduled transitions.
    pub fn update(&mut self, delta: f32) {
        self.update_inner(delta, None);
    }

    /// Advances tracks by `delta` seconds and appends [`AnimationEventRecord`] snapshots for every
    /// lifecycle event dispatched during the update.
    pub fn update_with_events(&mut self, delta: f32, out_events: &mut Vec<AnimationEventRecord>) {
        self.update_inner(delta, Some(out_events));
    }

    fn update_inner(&mut self, delta: f32, out_events: Option<&mut Vec<AnimationEventRecord>>) {
        let delta = delta * self.time_scale;
        self.pending_events.clear();

        let tracks_len = self.tracks.len();
        for track_index in 0..tracks_len {
            let Some(current_id) = self.tracks[track_index].current else {
                continue;
            };

            let (current_delta, track_last, mixing_from, track_end, mixed_out) = {
                let Some(current) = self.entry_mut(current_id) else {
                    self.tracks[track_index].current = None;
                    continue;
                };

                current.animation_last_time = current.next_animation_last_time;
                current.track_last_time = current.next_track_last_time;

                let mut current_delta = delta * current.time_scale;
                let mut delay_expired = false;
                if current.delay > 0.0 {
                    current.delay -= current_delta;
                    if current.delay > 0.0 {
                        continue;
                    }
                    current_delta = -current.delay;
                    current.delay = 0.0;
                    delay_expired = true;
                }

                let snapshot = (
                    current_delta,
                    current.track_last_time,
                    current.mixing_from,
                    current.track_end,
                    current.mixed_out,
                );
                if delay_expired {
                    // Upstream #3184 (1ad4e94bc): recompute hold once delayed track activates.
                    self.animations_changed = true;
                }
                snapshot
            };

            while let Some(front_id) = self.tracks[track_index].queue.front().copied() {
                if self.entry(front_id).is_some() {
                    break;
                }
                self.tracks[track_index].queue.pop_front();
            }

            if let Some(next_id) = self.tracks[track_index].queue.front().copied() {
                let next_delay = self.entry(next_id).map(|n| n.delay).unwrap_or(0.0);
                let next_time = track_last - next_delay;
                if next_time >= 0.0 {
                    let old_time_scale =
                        self.entry(current_id).map(|e| e.time_scale).unwrap_or(0.0);
                    if let Some(current) = self.entry_mut(current_id) {
                        current.track_time += current_delta;
                    }

                    let next_id = self.tracks[track_index]
                        .queue
                        .pop_front()
                        .expect("queue front existed");
                    if let Some(next) = self.entry_mut(next_id) {
                        next.delay = 0.0;
                        next.previous = None;
                        if old_time_scale != 0.0 {
                            next.track_time +=
                                (next_time / old_time_scale + delta) * next.time_scale;
                        }
                        next.mixing_from = Some(current_id);
                        next.mix_time = 0.0;
                    }
                    if let Some(current) = self.entry_mut(current_id) {
                        current.next = None;
                        current.mixing_to = Some(next_id);
                        current.rotation_state.clear();
                        current.mixed_out = false;
                    }

                    let mut mix_id = Some(next_id);
                    while let Some(id) = mix_id {
                        let Some(from_id) = self.entry(id).and_then(|e| e.mixing_from) else {
                            break;
                        };
                        if let Some(entry) = self.entry_mut(id) {
                            entry.mix_time += delta;
                        }
                        mix_id = Some(from_id);
                    }

                    push_event(
                        &mut self.pending_events,
                        current_id,
                        AnimationStateEvent::Interrupt,
                    );
                    push_event(
                        &mut self.pending_events,
                        next_id,
                        AnimationStateEvent::Start,
                    );
                    self.animations_changed = true;
                    self.tracks[track_index].current = Some(next_id);
                    continue;
                }
            } else if track_last >= track_end && mixed_out {
                // Upstream #3184 (1ad4e94bc): clear track only after entry was applied mixed out.
                self.tracks[track_index].current = None;
                push_event(
                    &mut self.pending_events,
                    current_id,
                    AnimationStateEvent::End,
                );
                self.animations_changed = true;
                continue;
            }

            if mixing_from.is_some() && self.update_mixing_from(current_id, delta) {
                let mut from = self.entry_mut(current_id).and_then(|e| {
                    let f = e.mixing_from;
                    e.mixing_from = None;
                    f
                });
                if let Some(from_id) = from
                    && let Some(e) = self.entry_mut(from_id)
                {
                    e.mixing_to = None;
                }
                while let Some(from_id) = from {
                    from = self.entry_mut(from_id).and_then(|e| {
                        let f = e.mixing_from;
                        e.mixing_from = None;
                        e.mixing_to = None;
                        f
                    });
                    push_event(&mut self.pending_events, from_id, AnimationStateEvent::End);
                    self.animations_changed = true;
                }
            }

            if let Some(current) = self.entry_mut(current_id) {
                current.track_time += current_delta;
            }
        }

        self.event_queue.append(&mut self.pending_events);
        self.drain_event_queue(out_events);
    }

    /// Applies current tracks to the skeleton's raw pose, returning whether any were evaluated.
    /// Returns `false` for a skeleton from a different asset. Use [`Self::try_apply`] to report
    /// that error.
    pub fn apply(&mut self, skeleton: &mut Skeleton) -> bool {
        self.try_apply_inner(skeleton, None).unwrap_or(false)
    }

    /// Applies the tracks and appends records for the events dispatched during application.
    /// Returns `false` for a skeleton from a different asset or when no tracks were evaluated.
    pub fn apply_with_events(
        &mut self,
        skeleton: &mut Skeleton,
        out_events: &mut Vec<AnimationEventRecord>,
    ) -> bool {
        self.try_apply_inner(skeleton, Some(out_events))
            .unwrap_or(false)
    }

    /// Applies the tracks to the raw pose, returning whether any undelayed tracks were evaluated.
    /// Returns [`Error::SkeletonDataMismatch`] if `skeleton` belongs to a different asset.
    pub fn try_apply(&mut self, skeleton: &mut Skeleton) -> Result<bool, Error> {
        self.try_apply_inner(skeleton, None)
    }

    /// Applies the tracks as in [`Self::try_apply`] and appends records of dispatched events.
    /// Reuse `out_events` across frames and clear it when you have processed its contents.
    pub fn try_apply_with_events(
        &mut self,
        skeleton: &mut Skeleton,
        out_events: &mut Vec<AnimationEventRecord>,
    ) -> Result<bool, Error> {
        self.try_apply_inner(skeleton, Some(out_events))
    }

    fn try_apply_inner(
        &mut self,
        skeleton: &mut Skeleton,
        out_events: Option<&mut Vec<AnimationEventRecord>>,
    ) -> Result<bool, Error> {
        if skeleton.data.id() != self.data.skeleton_data.id() {
            return Err(Error::SkeletonDataMismatch {
                context: "AnimationState::apply",
            });
        }

        if self.animations_changed {
            self.animations_changed();
        }

        let mut applied = false;
        self.pending_events.clear();

        let tracks_len = self.tracks.len();
        for track_index in 0..tracks_len {
            let Some(current_id) = self.tracks[track_index].current else {
                continue;
            };
            if self.entry(current_id).is_none_or(|e| e.delay > 0.0) {
                continue;
            }
            applied = true;

            let mut alpha = self.entry(current_id).map(|e| e.alpha).unwrap_or(1.0);
            let mut mix_out = false;
            if self.entry(current_id).and_then(|e| e.mixing_from).is_some() {
                alpha *= self.apply_mixing_from(current_id, skeleton);
            } else {
                let queued_empty = self.tracks[track_index].queue.is_empty();
                let reached_end = self
                    .entry(current_id)
                    .is_some_and(|e| e.track_time >= e.track_end);
                if queued_empty && reached_end {
                    alpha = 0.0;
                    mix_out = true;
                }
            }
            if let Some(current) = self.entry_mut(current_id) {
                current.mixed_out = mix_out;
            }

            let (animation, animation_last, animation_time, reverse) = match self.entry(current_id)
            {
                Some(e) => (
                    Arc::clone(&e.animation),
                    e.animation_last_time,
                    e.animation_time(),
                    e.reverse,
                ),
                None => continue,
            };

            let apply_time = if reverse {
                animation.duration() - animation_time
            } else {
                animation_time
            };

            self.events_scratch.clear();
            let timelines = animation.timelines();

            if track_index == 0 && alpha == 1.0 {
                let unkeyed_state = self.unkeyed_state;
                let events_out = if reverse {
                    None
                } else {
                    Some(&mut self.events_scratch)
                };
                let mut events_opt = events_out;
                for timeline in timelines {
                    if let Timeline::SlotAttachment(att) = timeline {
                        apply_attachment_state_timeline(
                            att,
                            skeleton,
                            apply_time,
                            MixFrom::Setup,
                            true,
                            unkeyed_state,
                        );
                    } else {
                        apply_timeline(
                            timeline,
                            skeleton,
                            animation_last,
                            apply_time,
                            events_opt.as_deref_mut(),
                            alpha,
                            MixFrom::Setup,
                            false,
                            false,
                            false,
                        );
                    }
                }
            } else {
                // Ensure timeline_mode matches timelines count if mutated manually.
                let needs_recompute = self
                    .entry(current_id)
                    .is_some_and(|e| e.timeline_mode.len() != timelines.len());
                if needs_recompute {
                    self.animations_changed = true;
                    self.animations_changed();
                }

                let unkeyed_state = self.unkeyed_state;
                let events_scratch = &mut self.events_scratch;
                let Some(entry) = self.entries.get_mut(current_id.index).and_then(|s| {
                    if s.generation == current_id.generation {
                        s.entry.as_mut()
                    } else {
                        None
                    }
                }) else {
                    continue;
                };

                let retain_attachments = !mix_out && alpha >= entry.alpha_attachment_threshold;
                let add = entry.additive;
                let shortest_rotation = add || entry.shortest_rotation;
                let expected_rot = timelines.len() << 1;
                let first_frame = !shortest_rotation && entry.rotation_state.len() != expected_rot;
                if first_frame {
                    entry.rotation_state.resize(expected_rot, 0.0);
                }

                let mut events_opt = if reverse { None } else { Some(events_scratch) };
                for (i, timeline) in timelines.iter().enumerate() {
                    let mix_from = entry
                        .timeline_mode
                        .get(i)
                        .map(|m| m.from)
                        .unwrap_or(MixFrom::First);

                    if !shortest_rotation
                        && let Timeline::Bone(BoneTimeline::Rotate(rot)) = timeline
                    {
                        apply_rotate_mixed(
                            rot,
                            skeleton,
                            apply_time,
                            alpha,
                            mix_from,
                            &mut entry.rotation_state,
                            i,
                            first_frame,
                        );
                    } else if let Timeline::SlotAttachment(att) = timeline {
                        apply_attachment_state_timeline(
                            att,
                            skeleton,
                            apply_time,
                            mix_from,
                            retain_attachments,
                            unkeyed_state,
                        );
                    } else {
                        apply_timeline(
                            timeline,
                            skeleton,
                            animation_last,
                            apply_time,
                            events_opt.as_deref_mut(),
                            alpha,
                            mix_from,
                            add,
                            mix_out,
                            false,
                        );
                    }
                }
            }

            if reverse {
                self.collect_reverse_events(&animation, animation_last, animation_time);
            }
            self.queue_events(current_id, animation_time);
            self.events_scratch.clear();
            if let Some(current) = self.entry_mut(current_id) {
                current.next_animation_last_time = animation_time;
                current.next_track_last_time = current.track_time;
            }
        }

        // Restore unkeyed attachment slots via `set_slot_attachment_by_index` so skin resolution,
        // `attachment_skin`, `deform` clearing, and `sequence_index` stay 100% consistent.
        let setup_state = self.unkeyed_state + ANIMATION_STATE_SETUP;
        let slot_count = skeleton.slots.len();
        for slot_index in 0..slot_count {
            if skeleton.slots[slot_index].attachment_state == setup_state {
                let setup_name = skeleton
                    .data
                    .slots
                    .get(slot_index)
                    .and_then(|s| s.attachment_name_arc().cloned());
                skeleton.set_slot_attachment_by_index(slot_index, setup_name, false);
            }
        }
        self.unkeyed_state = self.unkeyed_state.wrapping_add(2);

        self.event_queue.append(&mut self.pending_events);
        self.drain_event_queue(out_events);
        Ok(applied)
    }

    fn apply_mixing_from(&mut self, root_to_id: EntryId, skeleton: &mut Skeleton) -> f32 {
        let mut chain = std::mem::take(&mut self.chain_scratch);
        chain.clear();
        let mut cur_to = root_to_id;
        while let Some(from_id) = self.entry(cur_to).and_then(|e| e.mixing_from) {
            chain.push(cur_to);
            cur_to = from_id;
        }

        let mut from_mix = 1.0f32;
        for &to_id in chain.iter().rev() {
            let Some(from_id) = self.entry(to_id).and_then(|e| e.mixing_from) else {
                from_mix = 1.0;
                continue;
            };
            from_mix = self.apply_single_mixing_link(to_id, from_id, from_mix, skeleton);
        }
        self.chain_scratch = chain;
        from_mix
    }

    fn apply_single_mixing_link(
        &mut self,
        to_id: EntryId,
        from_id: EntryId,
        from_mix: f32,
        skeleton: &mut Skeleton,
    ) -> f32 {
        let (mix_duration, mix, to_alpha) = self
            .entry(to_id)
            .map(|e| (e.mix_duration, e.mix_percent(), e.alpha))
            .unwrap_or((0.0, 1.0, 1.0));

        let (
            from_animation,
            from_alpha,
            from_reverse,
            from_additive,
            from_shortest_rotation,
            animation_last,
            animation_time,
            alpha_attachment_threshold,
            mix_attachment_threshold,
            mix_draw_order_threshold,
            event_threshold,
            timeline_mode,
            timeline_hold_mix,
            mut rotation_state,
        ) = match self.entry_mut(from_id) {
            Some(f) => (
                Arc::clone(&f.animation),
                f.alpha,
                f.reverse,
                f.additive,
                f.additive || f.shortest_rotation,
                f.animation_last_time,
                f.animation_time(),
                f.alpha_attachment_threshold,
                f.mix_attachment_threshold,
                f.mix_draw_order_threshold,
                f.event_threshold,
                std::mem::take(&mut f.timeline_mode),
                std::mem::take(&mut f.timeline_hold_mix),
                std::mem::take(&mut f.rotation_state),
            ),
            None => return 1.0,
        };

        let a = from_alpha * from_mix;
        let keep = 1.0 - mix * to_alpha;
        let alpha_mix = a * (1.0 - mix);
        let alpha_hold = if keep > 0.0 { alpha_mix / keep } else { a };

        let retain_attachments = mix < mix_attachment_threshold;
        let draw_order = mix < mix_draw_order_threshold;

        let timelines = from_animation.timelines();
        let expected_rot = timelines.len() << 1;
        let first_frame = !from_shortest_rotation && rotation_state.len() != expected_rot;
        if first_frame {
            rotation_state.resize(expected_rot, 0.0);
        }

        let apply_time = if from_reverse {
            from_animation.duration() - animation_time
        } else {
            animation_time
        };
        let collect_forward_events = !from_reverse && mix < event_threshold;

        self.events_scratch.clear();
        let unkeyed_state = self.unkeyed_state;
        let mut total_alpha = 0.0f32;

        for (i, timeline) in timelines.iter().enumerate() {
            let mode = timeline_mode.get(i).copied().unwrap_or(TimelineApplyMode {
                from: MixFrom::First,
                hold: false,
            });
            let mix_from = mode.from;
            let alpha = if mode.hold {
                match timeline_hold_mix.get(i).copied().flatten() {
                    Some(hold_id) => {
                        let factor = self
                            .entry(hold_id)
                            .map(|e| 1.0 - e.mix_percent())
                            .unwrap_or(0.0);
                        alpha_hold * factor
                    }
                    None => alpha_hold,
                }
            } else {
                if !draw_order
                    && matches!(timeline, Timeline::DrawOrder(_))
                    && mix_from == MixFrom::Current
                {
                    continue;
                }
                alpha_mix
            };
            total_alpha += alpha;

            if !from_shortest_rotation && let Timeline::Bone(BoneTimeline::Rotate(rot)) = timeline {
                apply_rotate_mixed(
                    rot,
                    skeleton,
                    apply_time,
                    alpha,
                    mix_from,
                    &mut rotation_state,
                    i,
                    first_frame,
                );
            } else if let Timeline::SlotAttachment(att) = timeline {
                apply_attachment_state_timeline(
                    att,
                    skeleton,
                    apply_time,
                    mix_from,
                    retain_attachments && alpha >= alpha_attachment_threshold,
                    unkeyed_state,
                );
            } else {
                let out = !draw_order
                    || !matches!(timeline, Timeline::DrawOrder(_))
                    || mix_from == MixFrom::Current;
                let events_out = if collect_forward_events {
                    Some(&mut self.events_scratch)
                } else {
                    None
                };
                apply_timeline(
                    timeline,
                    skeleton,
                    animation_last,
                    apply_time,
                    events_out,
                    alpha,
                    mix_from,
                    from_additive,
                    out,
                    false,
                );
            }
        }

        if let Some(f) = self.entry_mut(from_id) {
            f.timeline_mode = timeline_mode;
            f.timeline_hold_mix = timeline_hold_mix;
            f.rotation_state = rotation_state;
            f.total_alpha = total_alpha;
        }

        if from_reverse && mix < event_threshold {
            self.collect_reverse_events(&from_animation, animation_last, animation_time);
        }
        if mix_duration > 0.0 {
            self.queue_events(from_id, animation_time);
        }
        self.events_scratch.clear();

        if let Some(f) = self.entry_mut(from_id) {
            f.next_animation_last_time = animation_time;
            f.next_track_last_time = f.track_time;
            // Upstream #3184 (1ad4e94bc): mark from entry as mixed out once mix reaches 1.
            f.mixed_out = mix == 1.0;
        }
        mix
    }

    fn collect_reverse_events(
        &mut self,
        animation: &Animation,
        animation_last: f32,
        animation_time: f32,
    ) {
        let duration = animation.duration();
        for &idx in animation.event_timeline_indices() {
            if let Some(Timeline::Event(event_tl)) = animation.timelines().get(idx) {
                collect_animation_events_reverse(
                    event_tl,
                    duration,
                    animation_last,
                    animation_time,
                    &mut self.events_scratch,
                );
            }
        }
    }

    fn queue_events(&mut self, entry_id: EntryId, animation_time: f32) {
        let Some(entry) = self.entry(entry_id) else {
            return;
        };

        let animation_start = entry.animation_start;
        let animation_end = entry.animation_end;
        let duration = animation_end - animation_start;
        let reverse = entry.reverse;
        let track_last = entry.track_last_time;
        let track_time = entry.track_time;
        let animation_last = entry.animation_last_time;
        let looped = entry.looped;

        let mut split = if duration != 0.0 {
            track_last % duration
        } else {
            0.0
        };
        if reverse {
            split = duration - split;
        }

        let n = self.events_scratch.len();
        let mut i = 0usize;
        while i < n {
            let ev = &self.events_scratch[i];
            let t = ev.time();
            if (t < split) != reverse {
                break;
            }
            if t >= animation_start && t <= animation_end {
                push_event(
                    &mut self.pending_events,
                    entry_id,
                    AnimationStateEvent::Event(ev.clone()),
                );
            }
            i += 1;
        }

        let complete = if looped {
            if duration == 0.0 {
                true
            } else {
                let cycles = (track_time / duration) as i32;
                cycles > 0 && cycles > (track_last / duration) as i32
            }
        } else {
            animation_time >= animation_end && animation_last < animation_end
        };
        if complete {
            push_event(
                &mut self.pending_events,
                entry_id,
                AnimationStateEvent::Complete,
            );
        }

        while i < n {
            let ev = &self.events_scratch[i];
            let t = ev.time();
            if t >= animation_start && t <= animation_end {
                push_event(
                    &mut self.pending_events,
                    entry_id,
                    AnimationStateEvent::Event(ev.clone()),
                );
            }
            i += 1;
        }
    }

    fn update_mixing_from(&mut self, root_to_id: EntryId, delta: f32) -> bool {
        let mut chain = std::mem::take(&mut self.chain_scratch);
        chain.clear();
        let mut cur_to = root_to_id;
        while let Some(from_id) = self.entry(cur_to).and_then(|e| e.mixing_from) {
            chain.push(cur_to);
            cur_to = from_id;
        }

        let mut finished = true;
        for &to_id in chain.iter().rev() {
            let Some(from_id) = self.entry(to_id).and_then(|e| e.mixing_from) else {
                continue;
            };

            if let Some(from) = self.entry_mut(from_id) {
                from.animation_last_time = from.next_animation_last_time;
                from.track_last_time = from.next_track_last_time;
            }

            let (to_mix_time, to_mix_duration) = self
                .entry(to_id)
                .map(|e| (e.mix_time, e.mix_duration))
                .unwrap_or((0.0, 0.0));
            let (from_mixed_out, from_total_alpha) = self
                .entry(from_id)
                .map(|e| (e.mixed_out, e.total_alpha))
                .unwrap_or((false, 0.0));

            // Upstream #3184 (1ad4e94bc): check `from.mixed_out && to.mix_time >= to.mix_duration`.
            if from_mixed_out && to_mix_time >= to_mix_duration {
                if from_total_alpha == 0.0 || to_mix_duration == 0.0 {
                    let next_from = self.entry(from_id).and_then(|e| e.mixing_from);
                    if let Some(to) = self.entry_mut(to_id) {
                        to.mixing_from = next_from;
                    }
                    if let Some(nf) = next_from
                        && let Some(e) = self.entry_mut(nf)
                    {
                        e.mixing_to = Some(to_id);
                    }
                    if let Some(from) = self.entry_mut(from_id) {
                        from.mixing_from = None;
                        from.mixing_to = None;
                    }
                    push_event(&mut self.pending_events, from_id, AnimationStateEvent::End);
                    self.animations_changed = true;
                }
                continue;
            }

            if let Some(from) = self.entry_mut(from_id) {
                from.track_time += delta * from.time_scale;
            }
            if let Some(to) = self.entry_mut(to_id) {
                to.mix_time += delta;
            }
            finished = false;
        }
        self.chain_scratch = chain;
        finished
    }

    /// Stops a track immediately and removes its queued entries.
    pub fn clear_track(&mut self, track_index: usize) {
        self.clear_track_internal(track_index);
        self.drain_event_queue(None);
    }

    /// Stops all tracks and empties their queues.
    pub fn clear_tracks(&mut self) {
        let old_drain_disabled = self.drain_disabled;
        self.drain_disabled = true;
        for i in 0..self.tracks.len() {
            self.clear_track_internal(i);
        }
        self.tracks.clear();
        self.drain_disabled = old_drain_disabled;
        self.drain_event_queue(None);
    }

    fn clear_track_internal(&mut self, track_index: usize) {
        if track_index >= self.tracks.len() {
            return;
        }
        let Some(entry_id) = self.tracks[track_index].current.take() else {
            return;
        };

        let mut from = self.entry_mut(entry_id).and_then(|e| {
            let f = e.mixing_from;
            e.mixing_from = None;
            e.mixing_to = None;
            e.next = None;
            f
        });
        push_event(&mut self.event_queue, entry_id, AnimationStateEvent::End);
        self.animations_changed = true;

        while let Some(queued) = self.tracks[track_index].queue.pop_front() {
            if let Some(q) = self.entry_mut(queued) {
                q.previous = None;
                q.next = None;
            }
            push_event(&mut self.event_queue, queued, AnimationStateEvent::Dispose);
        }

        while let Some(mixing_from) = from {
            from = self.entry_mut(mixing_from).and_then(|e| {
                let f = e.mixing_from;
                e.mixing_from = None;
                e.mixing_to = None;
                e.next = None;
                f
            });
            push_event(&mut self.event_queue, mixing_from, AnimationStateEvent::End);
            self.animations_changed = true;
        }
    }

    fn ensure_track(&mut self, track_index: usize) {
        if track_index >= self.tracks.len() {
            self.tracks.resize_with(track_index + 1, Track::default);
        }
    }

    fn alloc_entry(&mut self, entry: TrackEntry) -> EntryId {
        if let Some(index) = self.free_list.pop() {
            let slot = &mut self.entries[index];
            slot.entry = Some(entry);
            EntryId {
                index,
                generation: slot.generation,
            }
        } else {
            let index = self.entries.len();
            self.entries.push(EntrySlot {
                generation: 0,
                entry: Some(entry),
            });
            EntryId {
                index,
                generation: 0,
            }
        }
    }

    fn entry(&self, id: EntryId) -> Option<&TrackEntry> {
        let slot = self.entries.get(id.index)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.entry.as_ref()
    }

    fn entry_mut(&mut self, id: EntryId) -> Option<&mut TrackEntry> {
        let slot = self.entries.get_mut(id.index)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.entry.as_mut()
    }

    fn free_entry(&mut self, id: EntryId) {
        let Some(slot) = self.entries.get_mut(id.index) else {
            return;
        };
        if slot.generation != id.generation {
            return;
        }
        slot.entry = None;
        slot.generation = slot.generation.wrapping_add(1);
        self.free_list.push(id.index);
    }

    fn snapshot_record(
        &self,
        entry_id: EntryId,
        handle: TrackEntryHandle,
        event: AnimationStateEvent,
    ) -> Option<AnimationEventRecord> {
        let e = self.entry(entry_id)?;
        Some(AnimationEventRecord {
            track_index: e.track_index,
            animation: Arc::clone(&e.animation),
            entry: handle,
            event,
        })
    }

    fn drain_event_queue(&mut self, mut out_events: Option<&mut Vec<AnimationEventRecord>>) {
        if self.drain_disabled {
            return;
        }
        self.drain_disabled = true;

        struct DrainGuard<'a>(&'a mut AnimationState);
        impl Drop for DrainGuard<'_> {
            fn drop(&mut self) {
                self.0.drain_disabled = false;
                let deferred = std::mem::take(&mut self.0.pending_manual_disposals);
                for id in deferred {
                    self.0.free_entry(id);
                }
            }
        }

        let guard = DrainGuard(self);

        while let Some(queued) = guard.0.event_queue.pop_front() {
            let entry_id = queued.entry;
            let event = queued.event;
            let handle = guard.0.handle(entry_id);

            match event {
                AnimationStateEvent::End => {
                    if let Some(log) = out_events.as_deref_mut()
                        && let Some(rec) =
                            guard
                                .0
                                .snapshot_record(entry_id, handle, AnimationStateEvent::End)
                    {
                        log.push(rec);
                    }
                    let (entry_listener, entry_gen) =
                        guard
                            .0
                            .notify_event_listeners(entry_id, handle, &AnimationStateEvent::End);
                    guard
                        .0
                        .restore_entry_listener_after_event(entry_id, entry_listener, entry_gen);

                    if let Some(entry) = guard.0.entry_mut(entry_id) {
                        entry.disposable = true;
                    }
                    if let Some(log) = out_events.as_deref_mut()
                        && let Some(rec) =
                            guard
                                .0
                                .snapshot_record(entry_id, handle, AnimationStateEvent::Dispose)
                    {
                        log.push(rec);
                    }
                    let (entry_listener, entry_gen) = guard.0.notify_event_listeners(
                        entry_id,
                        handle,
                        &AnimationStateEvent::Dispose,
                    );
                    guard
                        .0
                        .finish_dispose_event(entry_id, entry_listener, entry_gen);
                }
                AnimationStateEvent::Dispose => {
                    if let Some(entry) = guard.0.entry_mut(entry_id) {
                        entry.disposable = true;
                    }
                    if let Some(log) = out_events.as_deref_mut()
                        && let Some(rec) =
                            guard
                                .0
                                .snapshot_record(entry_id, handle, AnimationStateEvent::Dispose)
                    {
                        log.push(rec);
                    }
                    let (entry_listener, entry_gen) = guard.0.notify_event_listeners(
                        entry_id,
                        handle,
                        &AnimationStateEvent::Dispose,
                    );
                    guard
                        .0
                        .finish_dispose_event(entry_id, entry_listener, entry_gen);
                }
                event => {
                    if let Some(log) = out_events.as_deref_mut()
                        && let Some(rec) = guard.0.snapshot_record(entry_id, handle, event.clone())
                    {
                        log.push(rec);
                    }
                    let (entry_listener, entry_gen) =
                        guard.0.notify_event_listeners(entry_id, handle, &event);
                    guard
                        .0
                        .restore_entry_listener_after_event(entry_id, entry_listener, entry_gen);
                }
            }
        }
    }

    fn take_entry_listener(&mut self, id: EntryId) -> (Option<Box<dyn TrackEntryListener>>, u64) {
        self.entry_mut(id)
            .map(|entry| (entry.listener.take(), entry.listener_gen))
            .unwrap_or((None, 0))
    }

    fn restore_entry_listener(
        &mut self,
        id: EntryId,
        listener: Box<dyn TrackEntryListener>,
        gen_before: u64,
    ) {
        if let Some(entry) = self.entry_mut(id)
            && entry.listener.is_none()
            && entry.listener_gen == gen_before
        {
            entry.listener = Some(listener);
        }
    }

    fn notify_event_listeners(
        &mut self,
        entry_id: EntryId,
        entry: TrackEntryHandle,
        event: &AnimationStateEvent,
    ) -> (Option<Box<dyn TrackEntryListener>>, u64) {
        let (mut entry_listener, entry_gen) = self.take_entry_listener(entry_id);
        if let Some(listener) = entry_listener.as_mut() {
            listener.on_event(self, entry, event);
        }

        let state_gen = self.listener_gen;
        let mut state_listener = self.listener.take();
        if let Some(listener) = state_listener.as_mut() {
            listener.on_event(self, entry, event);
        }
        if self.listener.is_none() && self.listener_gen == state_gen {
            self.listener = state_listener;
        }

        (entry_listener, entry_gen)
    }

    fn restore_entry_listener_after_event(
        &mut self,
        entry_id: EntryId,
        entry_listener: Option<Box<dyn TrackEntryListener>>,
        entry_gen: u64,
    ) {
        if let Some(listener) = entry_listener {
            self.restore_entry_listener(entry_id, listener, entry_gen);
        }
    }

    fn finish_dispose_event(
        &mut self,
        entry_id: EntryId,
        entry_listener: Option<Box<dyn TrackEntryListener>>,
        entry_gen: u64,
    ) {
        if self.manual_track_entry_disposal {
            self.restore_entry_listener_after_event(entry_id, entry_listener, entry_gen);
        } else {
            self.free_entry(entry_id);
        }
    }
}

#[inline]
fn push_event(out: &mut VecDeque<QueuedEvent>, entry: EntryId, event: AnimationStateEvent) {
    out.push_back(QueuedEvent { entry, event });
}

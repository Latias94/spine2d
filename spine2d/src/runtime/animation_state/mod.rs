mod entry;
mod events;
mod mixing;

use entry::EntryScratch;
pub use entry::{TrackEntry, TrackEntryHandle};
pub use events::{
    AnimationEventRecord, AnimationStateEvent, AnimationStateListener, EventQueueGuard,
    TrackEntryListener,
};
use events::{QueuedEvent, push_event};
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
    free_list: Vec<(usize, EntryScratch)>,
    event_queue: VecDeque<QueuedEvent>,
    events_scratch: Vec<Event>,
    chain_scratch: Vec<EntryId>,
    time_scale: f32,
    listener: Option<Box<dyn AnimationStateListener>>,
    listener_gen: u64,
    dispatching: bool,
    defer_depth: u32,
    manual_queue_disabled: bool,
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
            events_scratch: Vec::new(),
            chain_scratch: Vec::new(),
            time_scale: 1.0,
            listener: None,
            listener_gen: 0,
            dispatching: false,
            defer_depth: 0,
            manual_queue_disabled: false,
            manual_track_entry_disposal: false,
            pending_manual_disposals: Vec::new(),
            animations_changed: false,
            property_ids: HashMap::new(),
            unkeyed_state: 0,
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
    /// skeleton hot-reload). Listeners for outgoing tracks see the new binding, so
    /// animations bound to the previous asset cannot be scheduled again.
    pub fn rebind_data(&mut self, data: AnimationStateData) {
        let mut scope = self.defer_events();
        scope.clear_tracks();
        scope.data = data;
        drop(scope);
        self.drain_event_queue(None);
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
        let mut scope = self.defer_events();
        for index in 0..scope.tracks.len() {
            if scope.tracks[index].current.is_some() {
                scope.set_empty_animation(index, mix_duration)?;
            }
        }
        drop(scope);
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
                from_for_mix = prev_from;
                interrupt = false;
            }
            self.clear_next_for_track(track_index, old_id);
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
        if clean_delay <= 0.0 {
            let previous_complete = self
                .entry(handle.id)
                .and_then(|entry| entry.previous)
                .and_then(|prev| self.entry(prev))
                .map(TrackEntry::track_complete);
            if let Some(entry) = self.entry_mut(handle.id) {
                if let Some(last_complete) = previous_complete {
                    entry.delay = (clean_delay + last_complete - mix_duration).max(0.0);
                }
                entry.mix_duration = mix_duration;
                entry.track_end = mix_duration;
            }
        } else if let Some(entry) = self.entry_mut(handle.id) {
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
            // The Start listener observes the initial (zero) delay in spine-cpp.
            self.drain_event_queue(None);
            self.handle(entry_id).set_delay(self, delay.max(0.0));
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
                        if old_time_scale != 0.0 {
                            next.track_time +=
                                (next_time / old_time_scale + delta) * next.time_scale;
                        }
                    }
                    self.set_track(track_index, next_id, true);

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

                    continue;
                }
            } else if track_last >= track_end && mixed_out {
                // Upstream #3184 (1ad4e94bc): clear track only after entry was applied mixed out.
                self.tracks[track_index].current = None;
                push_event(&mut self.event_queue, current_id, AnimationStateEvent::End);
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
                    push_event(&mut self.event_queue, from_id, AnimationStateEvent::End);
                    self.animations_changed = true;
                }
            }

            if let Some(current) = self.entry_mut(current_id) {
                current.track_time += current_delta;
            }
        }

        self.drain_event_queue(out_events);
    }

    /// Stops a track immediately and removes its queued entries.
    pub fn clear_track(&mut self, track_index: usize) {
        self.clear_track_internal(track_index);
        self.drain_event_queue(None);
    }

    /// Stops all tracks and empties their queues.
    pub fn clear_tracks(&mut self) {
        for i in 0..self.tracks.len() {
            self.clear_track_internal(i);
        }
        self.tracks.clear();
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

        self.clear_next_for_track(track_index, entry_id);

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
}

use super::*;

/// Playback, mixing, and queue state for one animation on a track.
/// Obtain it through [`TrackEntryHandle::entry`] and use the handle to edit its settings.
pub struct TrackEntry {
    pub(super) track_index: usize,
    pub(super) animation: Arc<Animation>,
    pub(super) looped: bool,
    pub(super) additive: bool,
    pub(super) reverse: bool,
    pub(super) shortest_rotation: bool,
    pub(super) mixed_out: bool,

    pub(super) animation_start: f32,
    pub(super) animation_end: f32,
    pub(super) mix_duration: f32,
    pub(super) mix_time: f32,
    pub(super) mix_interpolation: MixInterpolation,
    pub(super) previous: Option<EntryId>,
    pub(super) next: Option<EntryId>,
    pub(super) mixing_from: Option<EntryId>,
    pub(super) mixing_to: Option<EntryId>,
    pub(super) delay: f32,
    pub(super) track_time: f32,
    pub(super) track_end: f32,
    pub(super) time_scale: f32,

    pub(super) animation_last_time: f32,
    pub(super) track_last_time: f32,
    pub(super) next_animation_last_time: f32,
    pub(super) next_track_last_time: f32,

    pub(super) alpha: f32,
    pub(super) total_alpha: f32,
    pub(super) alpha_attachment_threshold: f32,
    pub(super) mix_attachment_threshold: f32,
    pub(super) mix_draw_order_threshold: f32,
    pub(super) event_threshold: f32,

    pub(super) listener: Option<Box<dyn TrackEntryListener>>,
    pub(super) listener_gen: u64,
    pub(super) disposable: bool,

    pub(super) timeline_mode: Vec<TimelineApplyMode>,
    pub(super) timeline_hold_mix: Vec<Option<EntryId>>,
    pub(super) rotation_state: Vec<f32>,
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
    pub(super) fn new(track_index: usize, animation: Arc<Animation>, looped: bool) -> Self {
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
    pub(super) state_id: u64,
    pub(super) id: EntryId,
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
        if self.state_id == state.state_id
            && let Some(entry) = state.entry_mut(self.id)
        {
            entry.animation = animation;
            entry.rotation_state.clear();
            state.animations_changed = true;
        }
        Ok(())
    }

    /// Sets the delay in seconds. Negative values are ignored and `NaN` becomes zero.
    pub fn set_delay(&self, state: &mut AnimationState, delay: f32) {
        let delay = if delay.is_nan() { 0.0 } else { delay };
        if delay < 0.0 {
            return;
        }
        let Some(entry) = state.entry_for_handle(*self) else {
            return;
        };
        if (entry.delay > 0.0) != (delay > 0.0) && state.track(entry.track_index) == Some(*self) {
            state.animations_changed = true;
        }
        self.with_entry_mut(state, |entry| entry.delay = delay);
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
    /// Treats a `NaN` delay as zero. Rejects negative or non-finite mix durations.
    pub fn set_mix_duration_with_delay(
        &self,
        state: &mut AnimationState,
        mix_duration: f32,
        delay: f32,
    ) -> Result<(), Error> {
        validate_mix_duration(mix_duration)?;
        let delay = if delay.is_nan() { 0.0 } else { delay };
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
        });
        self.set_delay(state, resolved_delay);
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

impl AnimationState {
    pub(super) fn alloc_entry(&mut self, mut entry: TrackEntry) -> EntryId {
        if let Some((index, scratch)) = self.free_list.pop() {
            entry.timeline_mode = scratch.timeline_mode;
            entry.timeline_hold_mix = scratch.timeline_hold_mix;
            entry.rotation_state = scratch.rotation_state;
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

    pub(super) fn entry(&self, id: EntryId) -> Option<&TrackEntry> {
        let slot = self.entries.get(id.index)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.entry.as_ref()
    }

    pub(super) fn entry_mut(&mut self, id: EntryId) -> Option<&mut TrackEntry> {
        let slot = self.entries.get_mut(id.index)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.entry.as_mut()
    }

    pub(super) fn free_entry(&mut self, id: EntryId) {
        let Some(slot) = self.entries.get_mut(id.index) else {
            return;
        };
        if slot.generation != id.generation {
            return;
        }
        let Some(mut entry) = slot.entry.take() else {
            return;
        };
        entry.timeline_mode.clear();
        entry.timeline_hold_mix.clear();
        entry.rotation_state.clear();
        slot.generation = slot.generation.wrapping_add(1);
        self.free_list.push((
            id.index,
            EntryScratch {
                timeline_mode: entry.timeline_mode,
                timeline_hold_mix: entry.timeline_hold_mix,
                rotation_state: entry.rotation_state,
            },
        ));
    }
}

// Only retain the buffers. Animations and captured listener state die with the entry.
pub(super) struct EntryScratch {
    timeline_mode: Vec<TimelineApplyMode>,
    timeline_hold_mix: Vec<Option<EntryId>>,
    rotation_state: Vec<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_live_edits_and_current_delay_transitions_invalidate_mixing() {
        let mut state = AnimationState::new(AnimationStateData::new(Arc::default()));
        let animation = Arc::new(Animation::new("a"));
        let current = state.set_animation(0, &animation, false).unwrap();
        let queued = state.add_animation(0, &animation, false, 1.0).unwrap();
        state.animations_changed = false;
        queued.set_delay(&mut state, 0.0);
        assert!(!state.animations_changed);
        current.set_delay(&mut state, 1.0);
        assert!(state.animations_changed);
        state.animations_changed = false;
        current.set_delay(&mut state, 2.0);
        assert!(!state.animations_changed);
        current
            .set_mix_duration_with_delay(&mut state, 0.0, f32::NAN)
            .unwrap();
        assert_eq!(current.entry(&state).unwrap().delay(), 0.0);
        assert!(state.animations_changed);
        current.set_delay(&mut state, 1.0);
        current.set_delay(&mut state, f32::NAN);
        assert_eq!(current.entry(&state).unwrap().delay(), 0.0);
        state
            .entry_mut(current.id)
            .unwrap()
            .rotation_state
            .push(180.0);
        current
            .set_animation(&mut state, Arc::new(Animation::new("b")))
            .unwrap();
        assert!(current.entry(&state).unwrap().rotation_state.is_empty());
        state.clear_tracks();
        state.animations_changed = false;
        current.set_animation(&mut state, animation).unwrap();
        assert!(!state.animations_changed);
    }
}

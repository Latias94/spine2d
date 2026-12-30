use super::*;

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

/// Owned snapshot emitted by [`AnimationState::capture_events`], [`AnimationState::flush_events`],
/// [`AnimationState::update_with_events`], or [`AnimationState::apply_with_events`].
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
pub(super) struct QueuedEvent {
    entry: EntryId,
    event: AnimationStateEvent,
}

impl AnimationState {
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

    /// Defers dispatch until [`Self::enable_queue`] is called. Inside a listener this
    /// has no lasting effect because dispatch already suppresses recursive drains.
    pub fn disable_queue(&mut self) {
        // An active drain already suppresses re-entry. Disabling from a listener
        // must not suppress the next top-level operation (spine-cpp).
        if !self.dispatching {
            self.manual_queue_disabled = true;
        }
    }

    /// Re-enables event dispatch on subsequent operations that drain the queue.
    pub fn enable_queue(&mut self) {
        self.manual_queue_disabled = false;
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
        if self.dispatching {
            self.pending_manual_disposals.push(handle.id);
        } else {
            self.free_entry(handle.id);
        }
    }

    pub(super) fn collect_reverse_events(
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

    pub(super) fn queue_events(&mut self, entry_id: EntryId, animation_time: f32) {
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
                    &mut self.event_queue,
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
                &mut self.event_queue,
                entry_id,
                AnimationStateEvent::Complete,
            );
        }

        while i < n {
            let ev = &self.events_scratch[i];
            let t = ev.time();
            if t >= animation_start && t <= animation_end {
                push_event(
                    &mut self.event_queue,
                    entry_id,
                    AnimationStateEvent::Event(ev.clone()),
                );
            }
            i += 1;
        }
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
}
#[inline]
pub(super) fn push_event(
    out: &mut VecDeque<QueuedEvent>,
    entry: EntryId,
    event: AnimationStateEvent,
) {
    out.push_back(QueuedEvent { entry, event });
}

/// Defers event dispatch while commands are issued through this guard.
///
/// Dropping the guard (including during unwinding) leaves events queued without
/// calling listeners. Use [Self::flush_events] to release and dispatch explicitly.
#[must_use = "issue commands through the guard to defer event dispatch"]
pub struct EventQueueGuard<'a> {
    state: &'a mut AnimationState,
    active: bool,
}

impl std::ops::Deref for EventQueueGuard<'_> {
    type Target = AnimationState;
    fn deref(&self) -> &Self::Target {
        self.state
    }
}

impl std::ops::DerefMut for EventQueueGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.state
    }
}

impl Drop for EventQueueGuard<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

impl EventQueueGuard<'_> {
    fn release(&mut self) {
        if self.active {
            self.active = false;
            self.state.defer_depth = self.state.defer_depth.saturating_sub(1);
        }
    }

    /// Ends this scope and appends pending records to `out_events` if dispatch is enabled.
    /// An outer scope, manual disable, or active listener keeps the events queued.
    pub fn flush_events(mut self, out_events: &mut Vec<AnimationEventRecord>) {
        self.release();
        self.state.flush_events(out_events);
    }
}

struct DrainGuard<'a> {
    state: &'a mut AnimationState,
    state_id: u64,
}
impl Drop for DrainGuard<'_> {
    fn drop(&mut self) {
        if self.state.state_id != self.state_id {
            return;
        }
        self.state.dispatching = false;
        while let Some(id) = self.state.pending_manual_disposals.pop() {
            self.state.free_entry(id);
        }
    }
}

// End and Dispose form one lifetime boundary, even if either callback unwinds.
struct DisposalGuard<'a> {
    state: &'a mut AnimationState,
    handle: TrackEntryHandle,
}

impl Drop for DisposalGuard<'_> {
    fn drop(&mut self) {
        if self.state.state_id != self.handle.state_id {
            return;
        }
        if self.state.manual_track_entry_disposal {
            if let Some(entry) = self.state.entry_mut(self.handle.id) {
                entry.disposable = true;
            }
        } else {
            self.state.free_entry(self.handle.id);
        }
    }
}

struct ListenerGuard<'a> {
    state: &'a mut AnimationState,
    handle: TrackEntryHandle,
    entry_gen: u64,
    entry_listener: Option<Box<dyn TrackEntryListener>>,
    state_gen: u64,
    state_listener: Option<Box<dyn AnimationStateListener>>,
}

impl Drop for ListenerGuard<'_> {
    fn drop(&mut self) {
        if self.handle.state_id != self.state.state_id {
            return;
        }
        if let Some(entry) = self.state.entry_mut(self.handle.id)
            && entry.listener_gen == self.entry_gen
            && entry.listener.is_none()
        {
            entry.listener = self.entry_listener.take();
        }
        if self.state.listener_gen == self.state_gen && self.state.listener.is_none() {
            self.state.listener = self.state_listener.take();
        }
    }
}

impl AnimationState {
    /// Returns the number of queued event entries currently awaiting drain.
    ///
    /// Note that flushing a queued [`AnimationStateEvent::End`] entry dispatches both `End` and
    /// `Dispose`, and listeners may enqueue additional events during dispatch, so the final number
    /// of emitted [`AnimationEventRecord`]s can exceed this queue length.
    pub fn pending_event_count(&self) -> usize {
        self.event_queue.len()
    }

    /// Returns whether event dispatch is currently deferred or disabled.
    pub fn is_queue_deferred(&self) -> bool {
        self.dispatching || self.defer_depth != 0 || self.manual_queue_disabled
    }

    /// Defers dispatch until this and all enclosing scopes have ended.
    /// Dropping the guard only restores the depth. Pending events remain in FIFO order.
    ///
    /// # Panics
    /// Panics if the nesting depth would exceed [u32::MAX].
    pub fn defer_events(&mut self) -> EventQueueGuard<'_> {
        self.defer_depth = self
            .defer_depth
            .checked_add(1)
            .expect("event deferral depth overflow");
        EventQueueGuard {
            state: self,
            active: true,
        }
    }

    /// Appends queued events to the supplied buffer and notifies listeners in order.
    /// Does nothing during listener dispatch, manual disable, or scoped deferral.
    pub fn flush_events(&mut self, out_events: &mut Vec<AnimationEventRecord>) {
        self.drain_event_queue(Some(out_events));
    }

    /// Runs commands with dispatch deferred and returns their result. On normal
    /// return the outermost scope flushes pending events if draining is enabled.
    /// If the closure panics, commands remain effective and events stay queued.
    ///
    /// ```
    /// use spine2d::{Animation, AnimationState, AnimationStateData, AnimationStateEvent};
    /// let mut state = AnimationState::new(AnimationStateData::new(Default::default()));
    /// let mut records = Vec::new();
    /// let handle = state.capture_events(&mut records, |state| {
    ///     state.set_animation(0, Animation::new("idle"), true).unwrap()
    /// });
    /// assert_eq!(records[0].entry, handle);
    /// assert!(matches!(records[0].event, AnimationStateEvent::Start));
    /// ```
    pub fn capture_events<R>(
        &mut self,
        out_events: &mut Vec<AnimationEventRecord>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let mut scope = self.defer_events();
        let result = f(&mut scope);
        scope.flush_events(out_events);
        result
    }

    pub(super) fn drain_event_queue(&mut self, mut out: Option<&mut Vec<AnimationEventRecord>>) {
        if self.dispatching || self.defer_depth != 0 || self.manual_queue_disabled {
            return;
        }
        let origin_state_id = self.state_id;
        self.dispatching = true;
        let guard = DrainGuard {
            state: self,
            state_id: origin_state_id,
        };
        while guard.state.state_id == origin_state_id
            && let Some(QueuedEvent { entry: id, event }) = guard.state.event_queue.pop_front()
        {
            if matches!(
                event,
                AnimationStateEvent::End | AnimationStateEvent::Dispose
            ) {
                let handle = guard.state.handle(id);
                let disposal = DisposalGuard {
                    state: guard.state,
                    handle,
                };
                if matches!(event, AnimationStateEvent::End) {
                    disposal
                        .state
                        .dispatch_event(id, &event, out.as_deref_mut());
                }
                if disposal.state.state_id != handle.state_id {
                    return;
                }
                if let Some(entry) = disposal.state.entry_mut(id) {
                    entry.disposable = true;
                }
                disposal.state.dispatch_event(
                    id,
                    &AnimationStateEvent::Dispose,
                    out.as_deref_mut(),
                );
            } else {
                guard.state.dispatch_event(id, &event, out.as_deref_mut());
            }
        }
    }

    fn dispatch_event(
        &mut self,
        id: EntryId,
        event: &AnimationStateEvent,
        out: Option<&mut Vec<AnimationEventRecord>>,
    ) {
        let handle = self.handle(id);
        if let Some(log) = out
            && let Some(record) = self.snapshot_record(id, handle, event.clone())
        {
            log.push(record);
        }
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        let mut guard = ListenerGuard {
            handle,
            entry_gen: entry.listener_gen,
            entry_listener: entry.listener.take(),
            state_gen: self.listener_gen,
            state_listener: None,
            state: self,
        };
        if let Some(listener) = &mut guard.entry_listener {
            listener.on_event(guard.state, handle, event);
        }
        if guard.state.state_id != handle.state_id {
            return;
        }
        // The entry callback can replace or remove the state listener for this event.
        guard.state_gen = guard.state.listener_gen;
        guard.state_listener = guard.state.listener.take();
        if let Some(listener) = &mut guard.state_listener {
            listener.on_event(guard.state, handle, event);
        }
    }
}

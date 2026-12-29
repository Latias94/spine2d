use super::*;
use crate::runtime::animation::ApplyContext;

impl AnimationState {
    pub(super) fn mix_duration_from_last(
        &self,
        last: Option<EntryId>,
        animation_name: &str,
    ) -> f32 {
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
                            ApplyContext {
                                last_time: animation_last,
                                time: apply_time,
                                alpha,
                                from: MixFrom::Setup,
                                add: false,
                                out: false,
                                applied_pose: false,
                            },
                            events_opt.as_deref_mut(),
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
                            ApplyContext {
                                last_time: animation_last,
                                time: apply_time,
                                alpha,
                                from: mix_from,
                                add,
                                out: mix_out,
                                applied_pose: false,
                            },
                            events_opt.as_deref_mut(),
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
                    && matches!(
                        timeline,
                        Timeline::DrawOrder(_) | Timeline::DrawOrderFolder(_)
                    )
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
                    || !matches!(
                        timeline,
                        Timeline::DrawOrder(_) | Timeline::DrawOrderFolder(_)
                    )
                    || mix_from == MixFrom::Current;
                let events_out = if collect_forward_events {
                    Some(&mut self.events_scratch)
                } else {
                    None
                };
                apply_timeline(
                    timeline,
                    skeleton,
                    ApplyContext {
                        last_time: animation_last,
                        time: apply_time,
                        alpha,
                        from: mix_from,
                        add: from_additive,
                        out,
                        applied_pose: false,
                    },
                    events_out,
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

    pub(super) fn update_mixing_from(&mut self, root_to_id: EntryId, delta: f32) -> bool {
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
                    push_event(&mut self.event_queue, from_id, AnimationStateEvent::End);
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
}

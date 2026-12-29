use super::*;

pub(super) fn apply_deform(timeline: &DeformTimeline, skeleton: &mut Skeleton, ctx: ApplyContext) {
    let ApplyContext {
        time, applied_pose, ..
    } = ctx;
    if timeline.frames.is_empty() || timeline.vertex_count == 0 {
        return;
    }

    let data = &skeleton.data;
    let bones = &skeleton.bones;
    let slots = &mut skeleton.slots;

    let timeline_slots: &[usize] = data
        .find_skin(timeline.skin.as_ref())
        .and_then(|s| s.attachment(timeline.slot_index, timeline.attachment.as_ref()))
        .map(AttachmentData::timeline_slots)
        .unwrap_or(&[]);

    let is_active = slot_matches_timeline_attachment(
        slots,
        bones,
        timeline.slot_index,
        timeline.timeline_attachment_id,
        applied_pose,
    ) || timeline_slots.iter().any(|&slot_index| {
        slot_matches_timeline_attachment(
            slots,
            bones,
            slot_index,
            timeline.timeline_attachment_id,
            applied_pose,
        )
    });
    if !is_active {
        return;
    }

    if !time.is_finite() {
        return;
    }

    let indices = std::iter::once(timeline.slot_index).chain(timeline_slots.iter().copied());
    if time < timeline.frames[0].time {
        for slot_index in indices {
            apply_deform_before_first_slot(timeline, slots, bones, slot_index, ctx);
        }
        return;
    }

    let last_index = timeline.frames.len() - 1;
    let (v1, v2, percent): (&[f32], Option<&[f32]>, f32) =
        if time >= timeline.frames[last_index].time {
            (&timeline.frames[last_index].vertices, None, 0.0)
        } else {
            let frame_index = search_frame_index(&timeline.frames, time, |f| f.time);
            if frame_index + 1 >= timeline.frames.len() {
                (&timeline.frames[frame_index].vertices, None, 0.0)
            } else {
                let prev = &timeline.frames[frame_index];
                let next = &timeline.frames[frame_index + 1];
                let denom = next.time - prev.time;
                let p = if denom.abs() <= 1.0e-12 {
                    0.0
                } else {
                    curve_value(prev.curve, time, prev.time, 0.0, next.time, 1.0)
                };
                (&prev.vertices, Some(&next.vertices), p)
            }
        };

    let span = DeformSpan { v1, v2, percent };
    for slot_index in indices {
        apply_deform_to_slot(timeline, slots, bones, slot_index, span, ctx);
    }
}

fn apply_deform_before_first_slot(
    timeline: &DeformTimeline,
    slots: &mut [crate::Slot],
    bones: &[crate::Bone],
    slot_index: usize,
    ctx: ApplyContext,
) {
    let ApplyContext {
        alpha,
        mut from,
        applied_pose,
        ..
    } = ctx;
    if !slot_matches_timeline_attachment(
        slots,
        bones,
        slot_index,
        timeline.timeline_attachment_id,
        applied_pose,
    ) {
        return;
    }

    let pose = slots[slot_index].pose_mut_for(applied_pose);
    if pose.deform.is_empty() {
        from = MixFrom::Setup;
    }
    match from {
        MixFrom::Setup => pose.deform.clear(),
        MixFrom::First => {
            if alpha == 1.0 {
                pose.deform.clear();
                return;
            }
            ensure_len_with_zeros(&mut pose.deform, timeline.vertex_count);
            if let Some(setup) = timeline.setup_vertices.as_deref() {
                for (d, &s) in pose.deform.iter_mut().zip(setup.iter()) {
                    *d += (s - *d) * alpha;
                }
            } else {
                let a = 1.0 - alpha;
                for d in &mut pose.deform {
                    *d *= a;
                }
            }
        }
        MixFrom::Current => {}
    }
}

#[derive(Clone, Copy)]
struct DeformSpan<'a> {
    v1: &'a [f32],
    v2: Option<&'a [f32]>,
    percent: f32,
}

fn apply_deform_to_slot(
    timeline: &DeformTimeline,
    slots: &mut [crate::Slot],
    bones: &[crate::Bone],
    slot_index: usize,
    span: DeformSpan<'_>,
    ctx: ApplyContext,
) {
    let DeformSpan { v1, v2, percent } = span;
    let ApplyContext {
        alpha,
        mut from,
        add,
        applied_pose,
        ..
    } = ctx;
    if !slot_matches_timeline_attachment(
        slots,
        bones,
        slot_index,
        timeline.timeline_attachment_id,
        applied_pose,
    ) {
        return;
    }

    let pose = slots[slot_index].pose_mut_for(applied_pose);
    if pose.deform.is_empty() {
        from = MixFrom::Setup;
    }
    let from_setup = from == MixFrom::Setup;
    let vertex_count = timeline.vertex_count;
    ensure_len_with_zeros(&mut pose.deform, vertex_count);
    let deform = &mut pose.deform[..vertex_count];
    let setup = timeline.setup_vertices.as_deref();

    let replace = alpha == 1.0 && (!add || from_setup);
    if replace && (v2.is_none() || percent == 0.0) {
        let n = vertex_count.min(v1.len());
        deform[..n].copy_from_slice(&v1[..n]);
        deform[n..].fill(0.0);
        return;
    }
    let blend = |d: &mut f32, value: f32, base: f32| {
        if replace {
            *d = value;
        } else if from_setup {
            *d = base + (value - base) * alpha;
        } else if add {
            *d += (value - base) * alpha;
        } else {
            *d += (value - *d) * alpha;
        }
    };
    // Full frames are contiguous. Keep the sparse/malformed fallback below.
    if v1.len() == vertex_count
        && v2.is_none_or(|v| v.len() == vertex_count)
        && setup.is_none_or(|v| v.len() == vertex_count)
    {
        for (i, (d, &prev)) in deform.iter_mut().zip(v1).enumerate() {
            let value = v2.map_or(prev, |next| prev + (next[i] - prev) * percent);
            blend(d, value, setup.map_or(0.0, |s| s[i]));
        }
    } else {
        for (i, d) in deform.iter_mut().enumerate() {
            let prev = v1.get(i).copied().unwrap_or(0.0);
            let value = v2
                .and_then(|v| v.get(i))
                .map_or(prev, |next| prev + (next - prev) * percent);
            blend(
                d,
                value,
                setup.and_then(|s| s.get(i)).copied().unwrap_or(0.0),
            );
        }
    }
}

fn ensure_len_with_zeros(buf: &mut Vec<f32>, len: usize) {
    if buf.len() != len {
        buf.clear();
        buf.resize(len, 0.0);
    }
}

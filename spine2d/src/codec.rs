use std::collections::HashMap;
use std::sync::Arc;

#[cfg(feature = "binary")]
use crate::LinkedMeshSource;
#[cfg(feature = "binary")]
use crate::Timeline;
use crate::{AttachmentData, Error, LoadBudget, MeshVertices, SkinData, TransformProperty};

pub(crate) fn validate_load_scale(scale: f32) -> Result<(), Error> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(Error::InvalidValue {
            message: format!("skeleton load scale {scale} must be finite and > 0"),
        });
    }
    Ok(())
}

#[inline]
pub(crate) fn transform_property_scale(prop: TransformProperty, scale: f32) -> f32 {
    if matches!(prop, TransformProperty::X | TransformProperty::Y) {
        scale
    } else {
        1.0
    }
}

pub(crate) fn validate_sequence_params(
    count: usize,
    digits: usize,
    budget: &LoadBudget,
    context: &str,
) -> Result<(), Error> {
    if count == 0 {
        return Err(Error::Validation {
            message: format!("{context}: sequence count must be >= 1"),
        });
    }
    budget.check_count(
        "max_sequence_count",
        count,
        budget.limits().max_sequence_count,
        context,
    )?;
    budget.check_count(
        "max_sequence_digits",
        digits,
        budget.limits().max_sequence_digits,
        context,
    )
}

#[cfg(feature = "binary")]
pub(crate) fn check_timeline_budget(
    timelines: &[Timeline],
    budget: &LoadBudget,
    context: &str,
) -> Result<(), Error> {
    budget.check_count(
        "max_timelines_per_animation",
        timelines.len() + 1,
        budget.limits().max_timelines_per_animation,
        context,
    )
}

#[cfg(feature = "binary")]
pub(crate) fn check_frame_budget<T>(
    count: usize,
    budget: &mut LoadBudget,
    context: &str,
) -> Result<(), Error> {
    budget.check_count(
        "max_frames_per_timeline",
        count,
        budget.limits().max_frames_per_timeline,
        context,
    )?;
    budget.charge_elements::<T>(count, context)
}

/// Builds a slot draw-order permutation from monotonically ordered `(setup_index, signed_offset)`
/// pairs, shared by both the JSON and binary loaders.
pub(crate) fn build_draw_order_permutation<E>(
    slot_count: usize,
    change_count: usize,
    mut next_pair: impl FnMut() -> Result<(usize, isize), Error>,
    make_err: impl Fn(String) -> E,
    context: &str,
) -> Result<Vec<usize>, Error>
where
    E: Into<Error>,
{
    if change_count > slot_count {
        return Err(make_err(format!(
            "{context}: drawOrder changeCount {change_count} exceeds slotCount {slot_count}"
        ))
        .into());
    }

    let mut draw_order: Vec<Option<usize>> = vec![None; slot_count];
    let mut unchanged: Vec<usize> = Vec::with_capacity(slot_count - change_count);
    let mut original_index = 0usize;

    for _ in 0..change_count {
        let (slot_index, offset) = next_pair()?;
        if slot_index < original_index || slot_index >= slot_count {
            return Err(make_err(format!(
                "{context}: drawOrder slot index {slot_index} out of monotonic order (cursor {original_index}, slots {slot_count})"
            ))
            .into());
        }
        while original_index != slot_index {
            unchanged.push(original_index);
            original_index += 1;
        }
        let target = (original_index as isize)
            .checked_add(offset)
            .ok_or_else(|| make_err(format!("{context}: drawOrder target overflow")).into())?;
        if target < 0 || (target as usize) >= slot_count {
            return Err(make_err(format!(
                "{context}: drawOrder target index {target} out of bounds (slots: {slot_count})"
            ))
            .into());
        }
        let target = target as usize;
        if draw_order[target].is_some() {
            return Err(make_err(format!(
                "{context}: duplicate drawOrder destination {target}"
            ))
            .into());
        }
        draw_order[target] = Some(original_index);
        original_index += 1;
    }

    while original_index < slot_count {
        unchanged.push(original_index);
        original_index += 1;
    }

    let mut out = vec![0usize; slot_count];
    let mut unchanged_iter = unchanged.into_iter().rev();
    for i in (0..slot_count).rev() {
        out[i] = match draw_order[i] {
            Some(idx) => idx,
            None => unchanged_iter.next().ok_or_else(|| {
                make_err(format!("{context}: drawOrder unchanged slot underflow")).into()
            })?,
        };
    }

    Ok(out)
}

/// Computes minimal sparse `(setup_index, signed_offset)` draw-order deltas for a permutation
/// `perm[draw_pos] = setup_index` using its Longest Increasing Subsequence (LIS) as the unchanged
/// slot set.
///
/// The resulting pairs are emitted in strictly ascending `setup_index` order and decode back to
/// `perm` identically through [`build_draw_order_permutation`] and upstream `SkeletonBinary.cpp`.
#[cfg(feature = "binary")]
pub(crate) fn encode_draw_order_offsets(perm: &[usize]) -> Vec<(usize, i32)> {
    let n = perm.len();
    if n == 0 || perm.iter().enumerate().all(|(i, &v)| i == v) {
        return Vec::new();
    }

    // Standard O(n log n) patience LIS over `perm`.
    let mut tails: Vec<usize> = Vec::with_capacity(n);
    let mut tail_pos: Vec<usize> = Vec::with_capacity(n);
    let mut prev: Vec<Option<usize>> = vec![None; n];

    for (pos, &val) in perm.iter().enumerate() {
        let idx = tails.partition_point(|&t| t < val);
        if idx > 0 {
            prev[pos] = Some(tail_pos[idx - 1]);
        }
        if idx == tails.len() {
            tails.push(val);
            tail_pos.push(pos);
        } else {
            tails[idx] = val;
            tail_pos[idx] = pos;
        }
    }

    let mut is_unchanged = vec![false; n];
    let mut cur = tail_pos.last().copied();
    while let Some(pos) = cur {
        is_unchanged[perm[pos]] = true;
        cur = prev[pos];
    }

    let mut draw_pos_of = vec![0usize; n];
    for (draw_pos, &setup_idx) in perm.iter().enumerate() {
        draw_pos_of[setup_idx] = draw_pos;
    }

    let mut out = Vec::with_capacity(n.saturating_sub(tails.len()));
    for setup_idx in 0..n {
        if !is_unchanged[setup_idx] {
            let offset = (draw_pos_of[setup_idx] as isize - setup_idx as isize) as i32;
            out.push((setup_idx, offset));
        }
    }
    out
}

pub(crate) struct DeformSetup {
    pub(crate) vertex_id: u32,
    pub(crate) deform_len: usize,
    pub(crate) setup_vertices: Option<Arc<[f32]>>,
}

pub(crate) fn extract_deform_setup(
    attachment: &AttachmentData,
    budget: &mut LoadBudget,
    make_err: impl Fn(String) -> Error,
    context: &str,
) -> Result<DeformSetup, Error> {
    let (vertex_id, mesh_verts) = match attachment {
        AttachmentData::Mesh(m) => (m.vertex_id, m.vertices()),
        AttachmentData::Path(p) => (p.vertex_id, &p.vertices),
        AttachmentData::BoundingBox(b) => (b.vertex_id, &b.vertices),
        AttachmentData::Clipping(c) => (c.vertex_id, &c.vertices),
        _ => {
            return Err(make_err(format!(
                "{context}: deform timeline targets non-vertex attachment '{}'",
                attachment.name()
            )));
        }
    };
    let deform_len = mesh_verts.deform_len();
    let setup_vertices: Option<Arc<[f32]>> = match mesh_verts {
        MeshVertices::Unweighted(pts) => {
            budget.charge_elements::<f32>(deform_len, context)?;
            let mut flat = Vec::with_capacity(deform_len);
            for &[x, y] in pts {
                flat.push(x);
                flat.push(y);
            }
            Some(Arc::from(flat))
        }
        MeshVertices::Weighted(_) => None,
    };
    Ok(DeformSetup {
        vertex_id,
        deform_len,
        setup_vertices,
    })
}

pub(crate) struct PendingLinkedMeshItem {
    pub(crate) skin_index: usize,
    pub(crate) slot_index: usize,
    pub(crate) placeholder: String,
    pub(crate) source_slot_index: usize,
    pub(crate) inherit_timelines: bool,
}

pub(crate) struct LinkedMeshFormat {
    pub(crate) label: &'static str,
    pub(crate) make_parse_err: fn(String) -> Error,
}

/// Shared linked-mesh chain resolver used by both JSON and binary loaders.
///
/// Enforces cycle detection and `max_depth`, shares `Arc<MeshGeometry>`, records cross-slot
/// `timeline_slots` (named deviation U5), updates `timeline_attachment_id`, and stores
/// [`LinkedMeshSource`] provenance for lossless `.skel` encoding.
pub(crate) fn resolve_linked_meshes<P>(
    skins: &mut [SkinData],
    pending: &[P],
    max_depth: usize,
    fmt: LinkedMeshFormat,
    #[cfg(feature = "binary")] linked_sources: &mut HashMap<u32, LinkedMeshSource>,
    item_of: impl Fn(&P) -> PendingLinkedMeshItem,
    resolve_source: impl Fn(&[SkinData], &P) -> Result<(usize, String), Error>,
) -> Result<(), Error> {
    let label = fmt.label;
    let make_parse_err = fmt.make_parse_err;
    if pending.is_empty() {
        return Ok(());
    }

    let items: Vec<PendingLinkedMeshItem> = pending.iter().map(&item_of).collect();
    let mut pending_lookup: HashMap<(usize, usize, &str), usize> =
        HashMap::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        pending_lookup.insert(
            (item.skin_index, item.slot_index, item.placeholder.as_str()),
            i,
        );
    }

    let mut resolved_depth = vec![0usize; items.len()];
    let mut chain = Vec::new();

    for start in 0..items.len() {
        if resolved_depth[start] > 0 {
            continue;
        }
        chain.clear();
        let mut cur = start;
        let mut base_depth = 0usize;
        loop {
            if chain.contains(&cur) {
                return Err(Error::Validation {
                    message: format!(
                        "{label}linked mesh cycle detected involving '{}'",
                        items[cur].placeholder
                    ),
                });
            }
            chain.push(cur);
            if chain.len() > max_depth {
                return Err(Error::LimitExceeded {
                    limit: "max_linked_mesh_depth",
                    actual: chain.len(),
                    max: max_depth,
                    context: format!("{label}linked mesh '{}'", items[cur].placeholder),
                });
            }
            let (src_skin_idx, src_key) = resolve_source(skins, &pending[cur])?;
            if let Some(&next) =
                pending_lookup.get(&(src_skin_idx, items[cur].source_slot_index, src_key.as_str()))
            {
                if resolved_depth[next] == 0 {
                    cur = next;
                    continue;
                }
                base_depth = resolved_depth[next];
                let total_depth = chain.len() + base_depth;
                if total_depth > max_depth {
                    return Err(Error::LimitExceeded {
                        limit: "max_linked_mesh_depth",
                        actual: total_depth,
                        max: max_depth,
                        context: format!("{label}linked mesh '{}'", items[start].placeholder),
                    });
                }
            }
            break;
        }

        for (step, &p_idx) in chain.iter().rev().enumerate() {
            let item = &items[p_idx];
            let (src_skin_idx, src_key) = resolve_source(skins, &pending[p_idx])?;

            let (geometry, width, height, src_object_id) = {
                let src_att = skins[src_skin_idx]
                    .attachment(item.source_slot_index, &src_key)
                    .ok_or_else(|| {
                        make_parse_err(format!(
                            "{label}linked mesh '{}' source '{src_key}' not found in skin '{}' slot {}",
                            item.placeholder,
                            skins[src_skin_idx].name(),
                            item.source_slot_index
                        ))
                    })?;
                let AttachmentData::Mesh(src_mesh) = src_att else {
                    return Err(make_parse_err(format!(
                        "{label}linked mesh '{}' source '{src_key}' is not a mesh attachment",
                        item.placeholder
                    )));
                };
                (
                    Arc::clone(&src_mesh.geometry),
                    src_mesh.width,
                    src_mesh.height,
                    src_mesh.attachment_id,
                )
            };

            // Named deviation U5 (spine-libgdx f83b75ea9): record cross-slot linked mesh slots
            // on the direct timeline source mesh (matching SkeletonJson.cpp:569-581).
            if item.inherit_timelines
                && item.slot_index != item.source_slot_index
                && let Some(slot_map) = skins[src_skin_idx]
                    .attachments
                    .get_mut(&item.source_slot_index)
                && let Some(src_arc) = slot_map.get_mut(&src_key)
                && let AttachmentData::Mesh(src_mesh) = Arc::make_mut(src_arc)
                && !src_mesh.timeline_slots.contains(&item.slot_index)
            {
                src_mesh.timeline_slots.push(item.slot_index);
            }

            if let Some(slot_map) = skins[item.skin_index].attachments.get_mut(&item.slot_index)
                && let Some(dst_arc) = slot_map.get_mut(&item.placeholder)
                && let AttachmentData::Mesh(dst_mesh) = Arc::make_mut(dst_arc)
            {
                dst_mesh.geometry = geometry;
                dst_mesh.width = width;
                dst_mesh.height = height;
                dst_mesh.timeline_attachment_id = if item.inherit_timelines {
                    src_object_id
                } else {
                    dst_mesh.attachment_id
                };
                #[cfg(feature = "binary")]
                {
                    linked_sources.insert(
                        dst_mesh.attachment_id,
                        LinkedMeshSource {
                            skin_index: src_skin_idx,
                            slot_index: item.source_slot_index,
                            placeholder: Arc::from(src_key.as_str()),
                            inherit_timelines: item.inherit_timelines,
                        },
                    );
                }
            }

            resolved_depth[p_idx] = base_depth + step + 1;
        }
    }

    Ok(())
}

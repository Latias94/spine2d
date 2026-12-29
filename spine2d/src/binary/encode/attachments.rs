use indexmap::IndexMap;

use crate::{AttachmentData, Error, MeshVertices, SequenceDef, SkinData};

use super::super::writer::{BinaryOutput, color_to_rgba8888};
use super::{EncodeCtx, encode_err, scale_f32};

const ATTACHMENT_REGION: u8 = 0;
const ATTACHMENT_BOUNDINGBOX: u8 = 1;
const ATTACHMENT_MESH: u8 = 2;
const ATTACHMENT_LINKEDMESH: u8 = 3;
const ATTACHMENT_PATH: u8 = 4;
const ATTACHMENT_POINT: u8 = 5;
const ATTACHMENT_CLIPPING: u8 = 6;

pub(super) fn write_skin_slots(
    out: &mut BinaryOutput,
    enc: &EncodeCtx<'_>,
    skin: &SkinData,
) -> Result<(), Error> {
    let non_empty_buckets: Vec<(usize, &IndexMap<String, std::sync::Arc<AttachmentData>>)> = skin
        .attachments
        .iter()
        .filter(|(_, bucket)| !bucket.is_empty())
        .map(|(&slot_idx, bucket)| (slot_idx, bucket))
        .collect();
    out.write_count(non_empty_buckets.len(), "skin.slots")?;
    for (slot_idx, bucket) in non_empty_buckets {
        out.write_count(slot_idx, "skin.slotIndex")?;
        out.write_count(bucket.len(), "skin.slotAttachments")?;
        for (placeholder, att) in bucket {
            let ctx = format!(
                "skin '{}', slot {slot_idx}, attachment '{placeholder}'",
                skin.name()
            );
            out.write_string_ref(Some(placeholder.as_str()), enc.strings, &ctx)?;
            write_attachment(out, enc, slot_idx, placeholder.as_str(), att.as_ref(), &ctx)?;
        }
    }
    Ok(())
}

fn write_sequence(out: &mut BinaryOutput, seq: &SequenceDef, context: &str) -> Result<(), Error> {
    if !seq.has_path_suffix() {
        return Ok(());
    }
    out.write_count(seq.count(), context)?;
    out.write_varint_u32(seq.start() as u32);
    out.write_count(seq.digits(), context)?;
    out.write_varint_u32(seq.setup_index() as u32);
    Ok(())
}

fn write_vertices(
    out: &mut BinaryOutput,
    verts: &MeshVertices,
    inv_scale: f32,
    context: &str,
) -> Result<(), Error> {
    out.write_count(verts.vertex_count(), context)?;
    match verts {
        MeshVertices::Unweighted(pts) => {
            for &[x, y] in pts {
                out.write_f32_be(scale_f32(x, inv_scale, context)?);
                out.write_f32_be(scale_f32(y, inv_scale, context)?);
            }
        }
        MeshVertices::Weighted(rows) => {
            let mut bones_array_len = 0usize;
            for weights in rows {
                bones_array_len = bones_array_len
                    .checked_add(1)
                    .and_then(|v| v.checked_add(weights.len()))
                    .ok_or_else(|| {
                        encode_err(format!("{context}: weighted vertex array overflow"))
                    })?;
            }
            out.write_count(bones_array_len, context)?;
            for weights in rows {
                out.write_count(weights.len(), context)?;
                for w in weights {
                    out.write_count(w.bone, context)?;
                    out.write_f32_be(scale_f32(w.x, inv_scale, context)?);
                    out.write_f32_be(scale_f32(w.y, inv_scale, context)?);
                    out.write_f32_be(w.weight);
                }
            }
        }
    }
    Ok(())
}

fn write_attachment(
    out: &mut BinaryOutput,
    enc: &EncodeCtx<'_>,
    slot_idx: usize,
    placeholder: &str,
    att: &AttachmentData,
    ctx: &str,
) -> Result<(), Error> {
    let data = enc.data;
    let skin_plan = enc.skin_plan;
    let strings = enc.strings;
    let nonessential = enc.nonessential;
    let inv_scale = enc.inv_scale;
    let name = att.name();
    let has_custom_name = name != placeholder;

    match att {
        AttachmentData::Region(r) => {
            let mut flags = ATTACHMENT_REGION;
            if has_custom_name {
                flags |= 8;
            }
            if r.path != r.name {
                flags |= 16;
            }
            let has_color = color_to_rgba8888(r.color) != 0xffff_ffff;
            if has_color {
                flags |= 32;
            }
            if r.sequence.has_path_suffix() {
                flags |= 64;
            }
            if r.rotation != 0.0 {
                flags |= 128;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            if (flags & 16) != 0 {
                out.write_string_ref(Some(r.path.as_str()), strings, ctx)?;
            }
            if has_color {
                out.write_u32_be(color_to_rgba8888(r.color));
            }
            write_sequence(out, &r.sequence, ctx)?;
            if (flags & 128) != 0 {
                out.write_f32_be(r.rotation);
            }
            out.write_f32_be(scale_f32(r.x, inv_scale, ctx)?);
            out.write_f32_be(scale_f32(r.y, inv_scale, ctx)?);
            out.write_f32_be(r.scale_x);
            out.write_f32_be(r.scale_y);
            out.write_f32_be(scale_f32(r.width, inv_scale, ctx)?);
            out.write_f32_be(scale_f32(r.height, inv_scale, ctx)?);
        }
        AttachmentData::BoundingBox(b) => {
            let weighted = matches!(b.vertices, MeshVertices::Weighted(_));
            let mut flags = ATTACHMENT_BOUNDINGBOX;
            if has_custom_name {
                flags |= 8;
            }
            if weighted {
                flags |= 16;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            write_vertices(out, &b.vertices, inv_scale, ctx)?;
            if nonessential {
                out.write_u32_be(color_to_rgba8888(b.color));
            }
        }
        AttachmentData::Mesh(m) => {
            if let Some((src_wire_skin, src_slot_idx, src_placeholder, inherit_timelines)) =
                skin_plan.resolve_linked_target(data, m)?
            {
                let mut flags = ATTACHMENT_LINKEDMESH;
                if has_custom_name {
                    flags |= 8;
                }
                if m.path != m.name {
                    flags |= 16;
                }
                let has_color = color_to_rgba8888(m.color) != 0xffff_ffff;
                if has_color {
                    flags |= 32;
                }
                if m.sequence.has_path_suffix() {
                    flags |= 64;
                }
                if inherit_timelines {
                    flags |= 128;
                }
                out.write_u8(flags);
                if has_custom_name {
                    out.write_string_ref(Some(name), strings, ctx)?;
                }
                if (flags & 16) != 0 {
                    out.write_string_ref(Some(m.path.as_str()), strings, ctx)?;
                }
                if has_color {
                    out.write_u32_be(color_to_rgba8888(m.color));
                }
                write_sequence(out, &m.sequence, ctx)?;
                out.write_count(src_slot_idx, ctx)?;
                out.write_count(src_wire_skin, ctx)?;
                out.write_string_ref(Some(src_placeholder), strings, ctx)?;
                if nonessential {
                    out.write_f32_be(scale_f32(m.width, inv_scale, ctx)?);
                    out.write_f32_be(scale_f32(m.height, inv_scale, ctx)?);
                }
            } else {
                let geom = m.geometry.as_ref();
                let vcount = geom.vertices.vertex_count();
                let world_len = vcount * 2;
                let tri_count = geom.triangles.len() / 3;
                let hull_wire = if geom.hull_length == 0 && tri_count > 0 {
                    world_len
                        .checked_sub(2)
                        .and_then(|v| v.checked_sub(tri_count))
                        .ok_or_else(|| {
                            encode_err(format!(
                                "{ctx}: mesh triangle count {tri_count} cannot be represented with vertex count {vcount} in .skel"
                            ))
                        })?
                } else {
                    geom.hull_length >> 1
                };
                if hull_wire > vcount {
                    return Err(encode_err(format!(
                        "{ctx}: mesh hull_length {} exceeds vertex count {vcount} in .skel",
                        hull_wire << 1
                    )));
                }
                let expected_tris = world_len
                    .checked_sub(hull_wire)
                    .and_then(|v| v.checked_sub(2))
                    .and_then(|v| v.checked_mul(3));
                if expected_tris != Some(geom.triangles.len()) {
                    return Err(encode_err(format!(
                        "{ctx}: mesh triangles len {} does not satisfy Spine .skel Euler formula (2*V - hull - 2)*3 (V={vcount}, hull={hull_wire})",
                        geom.triangles.len()
                    )));
                }
                for &idx in &geom.triangles {
                    if idx > u32::from(u16::MAX) {
                        return Err(encode_err(format!(
                            "{ctx}: mesh triangle index {idx} exceeds u16::MAX required by official Spine .skel runtimes"
                        )));
                    }
                }
                if nonessential {
                    for &edge in &geom.edges {
                        if edge > u32::from(u16::MAX) {
                            return Err(encode_err(format!(
                                "{ctx}: mesh edge index {edge} exceeds u16::MAX required by official Spine .skel runtimes"
                            )));
                        }
                    }
                }

                let weighted = matches!(geom.vertices, MeshVertices::Weighted(_));
                let mut flags = ATTACHMENT_MESH;
                if has_custom_name {
                    flags |= 8;
                }
                if m.path != m.name {
                    flags |= 16;
                }
                let has_color = color_to_rgba8888(m.color) != 0xffff_ffff;
                if has_color {
                    flags |= 32;
                }
                if m.sequence.has_path_suffix() {
                    flags |= 64;
                }
                if weighted {
                    flags |= 128;
                }
                out.write_u8(flags);
                if has_custom_name {
                    out.write_string_ref(Some(name), strings, ctx)?;
                }
                if (flags & 16) != 0 {
                    out.write_string_ref(Some(m.path.as_str()), strings, ctx)?;
                }
                if has_color {
                    out.write_u32_be(color_to_rgba8888(m.color));
                }
                write_sequence(out, &m.sequence, ctx)?;
                out.write_count(hull_wire, ctx)?;
                write_vertices(out, &geom.vertices, inv_scale, ctx)?;
                for &[u, v] in &geom.uvs {
                    out.write_f32_be(u);
                    out.write_f32_be(v);
                }
                for &idx in &geom.triangles {
                    out.write_varint_u32(idx);
                }
                out.write_count(m.timeline_slots.len(), ctx)?;
                for &tslot in &m.timeline_slots {
                    out.write_count(tslot, ctx)?;
                }
                if nonessential {
                    out.write_count(geom.edges.len(), ctx)?;
                    for &edge in &geom.edges {
                        out.write_varint_u32(edge);
                    }
                    out.write_f32_be(scale_f32(m.width, inv_scale, ctx)?);
                    out.write_f32_be(scale_f32(m.height, inv_scale, ctx)?);
                }
            }
        }
        AttachmentData::Path(p) => {
            let expected_lengths = p.vertices.vertex_count() / 3;
            if p.lengths.len() != expected_lengths {
                return Err(encode_err(format!(
                    "{ctx}: path lengths count {} != expected vertex_count / 3 ({expected_lengths})",
                    p.lengths.len()
                )));
            }
            let weighted = matches!(p.vertices, MeshVertices::Weighted(_));
            let mut flags = ATTACHMENT_PATH;
            if has_custom_name {
                flags |= 8;
            }
            if p.closed {
                flags |= 16;
            }
            if p.constant_speed {
                flags |= 32;
            }
            if weighted {
                flags |= 64;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            write_vertices(out, &p.vertices, inv_scale, ctx)?;
            for &len in &p.lengths {
                out.write_f32_be(scale_f32(len, inv_scale, ctx)?);
            }
            if nonessential {
                out.write_u32_be(color_to_rgba8888(p.color));
            }
        }
        AttachmentData::Point(p) => {
            let mut flags = ATTACHMENT_POINT;
            if has_custom_name {
                flags |= 8;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            out.write_f32_be(p.rotation);
            out.write_f32_be(scale_f32(p.x, inv_scale, ctx)?);
            out.write_f32_be(scale_f32(p.y, inv_scale, ctx)?);
            if nonessential {
                out.write_u32_be(color_to_rgba8888(p.color));
            }
        }
        AttachmentData::Clipping(c) => {
            let weighted = matches!(c.vertices, MeshVertices::Weighted(_));
            let mut flags = ATTACHMENT_CLIPPING;
            if has_custom_name {
                flags |= 8;
            }
            if weighted {
                flags |= 16;
            }
            if c.convex {
                flags |= 32;
            }
            if c.inverse {
                flags |= 64;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            // Wire format has no null sentinel for endSlot; ending on own slot is semantically
            // equivalent to `None` (matches official Spine exports such as coin-pro.skel).
            out.write_count(c.end_slot.unwrap_or(slot_idx), ctx)?;
            write_vertices(out, &c.vertices, inv_scale, ctx)?;
            if nonessential {
                out.write_u32_be(color_to_rgba8888(c.color));
            }
        }
    }
    Ok(())
}

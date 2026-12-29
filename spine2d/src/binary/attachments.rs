use std::sync::Arc;

use crate::{
    AttachmentData, BoundingBoxAttachmentData, ClippingAttachmentData, Error, IdAllocator,
    MeshAttachmentData, MeshGeometry, MeshVertices, PathAttachmentData, PointAttachmentData,
    RegionAttachmentData, SequenceDef, VertexWeight,
};

use super::reader::{BinaryInput, rgba8888_to_color};

const ATTACHMENT_REGION: u8 = 0;
const ATTACHMENT_BOUNDINGBOX: u8 = 1;
const ATTACHMENT_MESH: u8 = 2;
const ATTACHMENT_LINKEDMESH: u8 = 3;
const ATTACHMENT_PATH: u8 = 4;
const ATTACHMENT_POINT: u8 = 5;
const ATTACHMENT_CLIPPING: u8 = 6;

pub(crate) struct PendingBinaryLinkedMesh {
    pub skin_index: usize,
    pub slot_index: usize,
    pub placeholder: String,
    pub source_skin_index: usize,
    pub source_slot_index: usize,
    pub source_name: String,
    pub inherit_timelines: bool,
}

fn read_sequence(
    input: &mut BinaryInput<'_>,
    has_path_suffix: bool,
    id_alloc: &mut IdAllocator,
    context: &str,
) -> Result<SequenceDef, Error> {
    let seq_id = id_alloc.next_sequence_id();
    if !has_path_suffix {
        return Ok(SequenceDef::default_single(seq_id));
    }
    let count = input.read_count(0, context)?;
    let start = input.read_varint_u32(context)? as i32;
    let digits = input.read_count(0, context)?;
    let setup_index = input.read_varint_u32(context)? as i32;
    crate::codec::validate_sequence_params(count, digits, &input.budget, context)?;
    Ok(SequenceDef::new(seq_id, count, start, digits, setup_index))
}

pub(crate) fn read_vertices(
    input: &mut BinaryInput<'_>,
    weighted: bool,
    scale: f32,
    context: &str,
) -> Result<(MeshVertices, usize), Error> {
    let vertex_count = input.read_count(0, context)?;
    input.budget.check_count(
        "max_vertices_per_attachment",
        vertex_count,
        input.budget.limits().max_vertices_per_attachment,
        context,
    )?;
    let world_vertices_len = vertex_count
        .checked_mul(2)
        .ok_or_else(|| Error::BinaryParse {
            message: format!("{context}: vertex count overflow"),
        })?;

    if !weighted {
        let floats = input.read_float_array(world_vertices_len, scale, context)?;
        let mut pts = Vec::with_capacity(vertex_count);
        for &[x, y] in floats.as_chunks::<2>().0 {
            pts.push([x, y]);
        }
        return Ok((MeshVertices::Unweighted(pts), world_vertices_len));
    }

    let bones_array_len = input.read_count(1, context)?;
    input
        .budget
        .charge_elements::<Vec<VertexWeight>>(vertex_count, context)?;
    let mut rows: Vec<Vec<VertexWeight>> = Vec::with_capacity(vertex_count);
    let mut consumed = 0usize;
    while consumed < bones_array_len {
        if rows.len() >= vertex_count {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: weighted vertex rows exceed declared vertexCount {vertex_count}"
                ),
            });
        }
        let bone_count = input.read_count(13, context)?;
        consumed = consumed
            .checked_add(1)
            .and_then(|v| v.checked_add(bone_count))
            .ok_or_else(|| Error::BinaryParse {
                message: format!("{context}: weighted vertex bone count overflow"),
            })?;
        if consumed > bones_array_len {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: weighted vertex entries ({consumed}) exceed declared length ({bones_array_len})"
                ),
            });
        }
        input
            .budget
            .charge_elements::<VertexWeight>(bone_count, context)?;
        let mut weights = Vec::with_capacity(bone_count);
        for _ in 0..bone_count {
            let bone = input.read_count(0, context)?;
            let x = input.read_f32_be(context)? * scale;
            let y = input.read_f32_be(context)? * scale;
            let weight = input.read_f32_be(context)?;
            weights.push(VertexWeight { bone, x, y, weight });
        }
        rows.push(weights);
    }

    if rows.len() != vertex_count {
        return Err(Error::BinaryParse {
            message: format!(
                "{context}: weighted vertex row count {} != declared vertexCount {vertex_count}",
                rows.len()
            ),
        });
    }

    Ok((MeshVertices::Weighted(rows), world_vertices_len))
}

#[expect(
    clippy::too_many_arguments,
    reason = "reads one binary Spine 4.3 attachment entry into AttachmentData"
)]
pub(crate) fn read_attachment(
    input: &mut BinaryInput<'_>,
    strings: &[Arc<str>],
    skin_index: usize,
    skin_name: &Arc<str>,
    slot_index: usize,
    slot_count: usize,
    placeholder: &str,
    nonessential: bool,
    scale: f32,
    id_alloc: &mut IdAllocator,
    pending_linked: &mut Vec<PendingBinaryLinkedMesh>,
) -> Result<AttachmentData, Error> {
    let ctx = format!("skin '{skin_name}', slot {slot_index}, attachment '{placeholder}'");
    let flags = input.read_u8(&ctx)?;
    let name_ref = if (flags & 8) != 0 {
        input.read_string_ref(strings, &ctx)?.unwrap_or("")
    } else {
        placeholder
    };
    input.budget.charge_bytes(name_ref.len(), &ctx)?;
    let name = name_ref.to_owned();
    let att_type = flags & 0x7;
    let att_id = id_alloc.next_attachment_id();

    match att_type {
        ATTACHMENT_REGION => {
            let path_ref = if (flags & 16) != 0 {
                input.read_string_ref(strings, &ctx)?.unwrap_or("")
            } else {
                name.as_str()
            };
            input.budget.charge_bytes(path_ref.len(), &ctx)?;
            let path = path_ref.to_owned();
            let color = if (flags & 32) != 0 {
                rgba8888_to_color(input.read_u32_be(&ctx)?)
            } else {
                [1.0, 1.0, 1.0, 1.0]
            };
            let sequence = read_sequence(input, (flags & 64) != 0, id_alloc, &ctx)?;
            let rotation = if (flags & 128) != 0 {
                input.read_f32_be(&ctx)?
            } else {
                0.0
            };
            let x = input.read_f32_be(&ctx)? * scale;
            let y = input.read_f32_be(&ctx)? * scale;
            let scale_x = input.read_f32_be(&ctx)?;
            let scale_y = input.read_f32_be(&ctx)?;
            let width = input.read_f32_be(&ctx)? * scale;
            let height = input.read_f32_be(&ctx)? * scale;

            Ok(AttachmentData::Region(RegionAttachmentData {
                attachment_id: att_id,
                timeline_attachment_id: att_id,
                name,
                path,
                sequence,
                color,
                timeline_slots: Vec::new(),
                x,
                y,
                rotation,
                scale_x,
                scale_y,
                width,
                height,
            }))
        }
        ATTACHMENT_BOUNDINGBOX => {
            let (vertices, _) = read_vertices(input, (flags & 16) != 0, scale, &ctx)?;
            let color = if nonessential {
                rgba8888_to_color(input.read_u32_be(&ctx)?)
            } else {
                BoundingBoxAttachmentData::DEFAULT_COLOR
            };
            Ok(AttachmentData::BoundingBox(BoundingBoxAttachmentData {
                attachment_id: att_id,
                timeline_attachment_id: att_id,
                vertex_id: id_alloc.next_vertex_id(),
                name,
                color,
                vertices,
                timeline_slots: Vec::new(),
            }))
        }
        ATTACHMENT_MESH => {
            let path_ref = if (flags & 16) != 0 {
                input.read_string_ref(strings, &ctx)?.unwrap_or("")
            } else {
                name.as_str()
            };
            input.budget.charge_bytes(path_ref.len(), &ctx)?;
            let path = path_ref.to_owned();
            let color = if (flags & 32) != 0 {
                rgba8888_to_color(input.read_u32_be(&ctx)?)
            } else {
                [1.0, 1.0, 1.0, 1.0]
            };
            let sequence = read_sequence(input, (flags & 64) != 0, id_alloc, &ctx)?;
            let hull_length = input.read_count(0, &ctx)?;
            let (vertices, world_vertices_len) =
                read_vertices(input, (flags & 128) != 0, scale, &ctx)?;
            let uvs_flat = input.read_float_array(world_vertices_len, 1.0, &ctx)?;
            let mut uvs = Vec::with_capacity(world_vertices_len / 2);
            for &[u, v] in uvs_flat.as_chunks::<2>().0 {
                uvs.push([u, v]);
            }
            let tri_count = world_vertices_len
                .checked_sub(hull_length)
                .and_then(|v| v.checked_sub(2))
                .and_then(|v| v.checked_mul(3))
                .ok_or_else(|| Error::BinaryParse {
                    message: format!(
                        "{ctx}: invalid mesh hull_length {hull_length} for world_vertices_len {world_vertices_len}"
                    ),
                })?;
            let triangles = input.read_u32_varint_array(tri_count, &ctx)?;

            let timeline_slot_count = input.read_count(1, &ctx)?;
            input
                .budget
                .charge_elements::<usize>(timeline_slot_count, &ctx)?;
            let mut timeline_slots = Vec::with_capacity(timeline_slot_count);
            for _ in 0..timeline_slot_count {
                timeline_slots.push(input.read_index(slot_count, &ctx)?);
            }

            let (edges, width, height) = if nonessential {
                let edge_count = input.read_count(1, &ctx)?;
                let edges = input.read_u32_varint_array(edge_count, &ctx)?;
                let w = input.read_f32_be(&ctx)? * scale;
                let h = input.read_f32_be(&ctx)? * scale;
                (edges, w, h)
            } else {
                (Vec::new(), 0.0, 0.0)
            };

            Ok(AttachmentData::Mesh(MeshAttachmentData {
                attachment_id: att_id,
                timeline_attachment_id: att_id,
                vertex_id: id_alloc.next_vertex_id(),
                name,
                path,
                timeline_slots,
                sequence,
                color,
                geometry: Arc::new(MeshGeometry {
                    vertices,
                    uvs,
                    triangles,
                    hull_length: hull_length << 1,
                    edges,
                }),
                width,
                height,
            }))
        }
        ATTACHMENT_LINKEDMESH => {
            let path_ref = if (flags & 16) != 0 {
                input.read_string_ref(strings, &ctx)?.unwrap_or("")
            } else {
                name.as_str()
            };
            input.budget.charge_bytes(path_ref.len(), &ctx)?;
            let path = path_ref.to_owned();
            let color = if (flags & 32) != 0 {
                rgba8888_to_color(input.read_u32_be(&ctx)?)
            } else {
                [1.0, 1.0, 1.0, 1.0]
            };
            let sequence = read_sequence(input, (flags & 64) != 0, id_alloc, &ctx)?;
            let inherit_timelines = (flags & 128) != 0;
            let source_slot_index = input.read_index(slot_count, &ctx)?;
            let source_skin_index = input.read_count(0, &ctx)?;
            let source_name_ref =
                input
                    .read_string_ref(strings, &ctx)?
                    .ok_or_else(|| Error::BinaryParse {
                        message: format!("{ctx}: linked mesh missing source name"),
                    })?;
            input
                .budget
                .charge_bytes(placeholder.len() + source_name_ref.len(), &ctx)?;
            let source_name = source_name_ref.to_owned();
            let (width, height) = if nonessential {
                (
                    input.read_f32_be(&ctx)? * scale,
                    input.read_f32_be(&ctx)? * scale,
                )
            } else {
                (0.0, 0.0)
            };

            pending_linked.push(PendingBinaryLinkedMesh {
                skin_index,
                slot_index,
                placeholder: placeholder.to_owned(),
                source_skin_index,
                source_slot_index,
                source_name,
                inherit_timelines,
            });

            Ok(AttachmentData::Mesh(MeshAttachmentData {
                attachment_id: att_id,
                timeline_attachment_id: att_id,
                vertex_id: id_alloc.next_vertex_id(),
                name,
                path,
                timeline_slots: Vec::new(),
                sequence,
                color,
                geometry: Arc::new(MeshGeometry {
                    vertices: MeshVertices::Unweighted(Vec::new()),
                    uvs: Vec::new(),
                    triangles: Vec::new(),
                    hull_length: 0,
                    edges: Vec::new(),
                }),
                width,
                height,
            }))
        }
        ATTACHMENT_PATH => {
            let closed = (flags & 16) != 0;
            let constant_speed = (flags & 32) != 0;
            let (vertices, world_vertices_len) =
                read_vertices(input, (flags & 64) != 0, scale, &ctx)?;
            let lengths = input.read_float_array(world_vertices_len / 6, scale, &ctx)?;
            let color = if nonessential {
                rgba8888_to_color(input.read_u32_be(&ctx)?)
            } else {
                PathAttachmentData::DEFAULT_COLOR
            };
            Ok(AttachmentData::Path(PathAttachmentData {
                attachment_id: att_id,
                timeline_attachment_id: att_id,
                vertex_id: id_alloc.next_vertex_id(),
                name,
                color,
                vertices,
                lengths,
                closed,
                constant_speed,
                timeline_slots: Vec::new(),
            }))
        }
        ATTACHMENT_POINT => {
            let rotation = input.read_f32_be(&ctx)?;
            let x = input.read_f32_be(&ctx)? * scale;
            let y = input.read_f32_be(&ctx)? * scale;
            let color = if nonessential {
                rgba8888_to_color(input.read_u32_be(&ctx)?)
            } else {
                PointAttachmentData::DEFAULT_COLOR
            };
            Ok(AttachmentData::Point(PointAttachmentData {
                attachment_id: att_id,
                timeline_attachment_id: att_id,
                name,
                x,
                y,
                rotation,
                color,
                timeline_slots: Vec::new(),
            }))
        }
        ATTACHMENT_CLIPPING => {
            let end_slot = Some(input.read_index(slot_count, &ctx)?);
            let (vertices, _) = read_vertices(input, (flags & 16) != 0, scale, &ctx)?;
            let convex = (flags & 32) != 0;
            let inverse = (flags & 64) != 0;
            let color = if nonessential {
                rgba8888_to_color(input.read_u32_be(&ctx)?)
            } else {
                ClippingAttachmentData::DEFAULT_COLOR
            };
            Ok(AttachmentData::Clipping(ClippingAttachmentData {
                attachment_id: att_id,
                timeline_attachment_id: att_id,
                vertex_id: id_alloc.next_vertex_id(),
                name,
                color,
                vertices,
                end_slot,
                convex,
                inverse,
                timeline_slots: Vec::new(),
            }))
        }
        other => Err(Error::BinaryParse {
            message: format!("{ctx}: invalid attachment type {other}"),
        }),
    }
}

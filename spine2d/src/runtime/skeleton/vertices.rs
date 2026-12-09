use crate::{AtlasRegion, MeshVertices, RegionAttachmentData};

use super::{Bone, Skeleton, cos_f32, sin_f32};

/// Single authoritative world-vertex computation for vertex-bearing attachments (`Mesh`, `Path`,
/// `BoundingBox`, `Clipping`), shared by constraints, bounds, hit-testing, and rendering.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_attachment_world_vertices(
    skeleton: &Skeleton,
    slot_index: usize,
    vertices: &MeshVertices,
    start: usize,
    count: usize,
    world_vertices: &mut Vec<f32>,
    offset: usize,
    stride: usize,
) {
    let Some(slot) = skeleton.slots.get(slot_index) else {
        return;
    };
    let Some(bone) = skeleton.bones.get(slot.bone) else {
        return;
    };

    let start_vertex = start / 2;
    let vertex_count = count / 2;
    let out_end = offset + vertex_count * stride;
    if world_vertices.len() < out_end {
        world_vertices.resize(out_end, 0.0);
    }

    match vertices {
        MeshVertices::Unweighted(v) => {
            if start_vertex >= v.len() {
                return;
            }
            let available = v.len().saturating_sub(start_vertex);
            let n = vertex_count.min(available);
            let deform = slot.applied_deform();
            let use_deform = !deform.is_empty() && deform.len() >= v.len() * 2;
            for i in 0..n {
                let vi = start_vertex + i;
                let (vx, vy) = if use_deform {
                    (
                        deform.get(vi * 2).copied().unwrap_or(0.0),
                        deform.get(vi * 2 + 1).copied().unwrap_or(0.0),
                    )
                } else {
                    let p = v[vi];
                    (p[0], p[1])
                };
                let w = offset + i * stride;
                world_vertices[w] = vx * bone.a + vy * bone.b + bone.world_x;
                world_vertices[w + 1] = vx * bone.c + vy * bone.d + bone.world_y;
            }
        }
        MeshVertices::Weighted(v) => {
            if start_vertex >= v.len() {
                return;
            }
            let available = v.len().saturating_sub(start_vertex);
            let n = vertex_count.min(available);

            let mut skip_weights = 0usize;
            for weights in v.iter().take(start_vertex) {
                skip_weights = skip_weights.saturating_add(weights.len());
            }
            let mut f = skip_weights * 2;
            let deform = slot.applied_deform();

            for i in 0..n {
                let vi = start_vertex + i;
                let mut wx = 0.0f32;
                let mut wy = 0.0f32;
                for wgt in &v[vi] {
                    let Some(b) = skeleton.bones.get(wgt.bone) else {
                        f = f.saturating_add(2);
                        continue;
                    };
                    let dx = deform.get(f).copied().unwrap_or(0.0);
                    let dy = deform.get(f + 1).copied().unwrap_or(0.0);
                    f += 2;
                    let vx = wgt.x + dx;
                    let vy = wgt.y + dy;
                    let x = b.a * vx + b.b * vy + b.world_x;
                    let y = b.c * vx + b.d * vy + b.world_y;
                    wx += x * wgt.weight;
                    wy += y * wgt.weight;
                }
                let w = offset + i * stride;
                world_vertices[w] = wx;
                world_vertices[w + 1] = wy;
            }
        }
    }
}

/// Computes the 4 local region corners in upstream order `[BR, BL, UL, UR]`, incorporating atlas
/// trim offsets when `atlas_region` is provided.
#[allow(clippy::too_many_arguments)]
pub(crate) fn region_local_vertices_with_atlas_region(
    attachment_x: f32,
    attachment_y: f32,
    rotation_degrees: f32,
    width: f32,
    height: f32,
    scale_x: f32,
    scale_y: f32,
    atlas_region: Option<&AtlasRegion>,
) -> [(f32, f32); 4] {
    let (region_scale_x, region_scale_y) = if let Some(r) = atlas_region {
        let ow = r.original_width().max(1) as f32;
        let oh = r.original_height().max(1) as f32;
        (width / ow * scale_x, height / oh * scale_y)
    } else {
        (scale_x, scale_y)
    };

    let (local_x, local_y, local_x2, local_y2) = if let Some(r) = atlas_region {
        let ox = r.offset_x();
        let oy = r.offset_y();
        let local_x = -width * 0.5 * scale_x + ox * region_scale_x;
        let local_y = -height * 0.5 * scale_y + oy * region_scale_y;
        let (packed_x, packed_y) = if r.degrees() == 90 {
            (r.packed_height(), r.packed_width())
        } else {
            (r.packed_width(), r.packed_height())
        };
        let local_x2 = local_x + packed_x as f32 * region_scale_x;
        let local_y2 = local_y + packed_y as f32 * region_scale_y;
        (local_x, local_y, local_x2, local_y2)
    } else {
        (
            -width * 0.5 * scale_x,
            -height * 0.5 * scale_y,
            width * 0.5 * scale_x,
            height * 0.5 * scale_y,
        )
    };

    let r = rotation_degrees.to_radians();
    let cos = cos_f32(r);
    let sin = sin_f32(r);

    let local_x_cos = local_x * cos + attachment_x;
    let local_x_sin = local_x * sin;
    let local_y_cos = local_y * cos + attachment_y;
    let local_y_sin = local_y * sin;
    let local_x2_cos = local_x2 * cos + attachment_x;
    let local_x2_sin = local_x2 * sin;
    let local_y2_cos = local_y2 * cos + attachment_y;
    let local_y2_sin = local_y2 * sin;

    let bl = (local_x_cos - local_y_sin, local_y_cos + local_x_sin);
    let ul = (local_x_cos - local_y2_sin, local_y2_cos + local_x_sin);
    let ur = (local_x2_cos - local_y2_sin, local_y2_cos + local_x2_sin);
    let br = (local_x2_cos - local_y_sin, local_y_cos + local_x2_sin);

    [br, bl, ul, ur]
}

/// Computes the 4 world-space corners of a [`RegionAttachmentData`] in order `[BR, BL, UL, UR]`.
pub(crate) fn region_world_vertices(
    region: &RegionAttachmentData,
    bone: &Bone,
    atlas_region: Option<&AtlasRegion>,
) -> [f32; 8] {
    let local = region_local_vertices_with_atlas_region(
        region.x,
        region.y,
        region.rotation,
        region.width,
        region.height,
        region.scale_x,
        region.scale_y,
        atlas_region,
    );
    let mut out = [0.0f32; 8];
    for (i, (x, y)) in local.into_iter().enumerate() {
        out[i * 2] = bone.a * x + bone.b * y + bone.world_x;
        out[i * 2 + 1] = bone.c * x + bone.d * y + bone.world_y;
    }
    out
}

use super::*;
use crate::{Atlas, geometry::SkeletonClipper};

fn include_flat_vertices_in_bounds(
    vertices: &[f32],
    min_x: &mut f32,
    min_y: &mut f32,
    max_x: &mut f32,
    max_y: &mut f32,
    has_vertices: &mut bool,
) -> bool {
    let (pts, _) = vertices.as_chunks::<2>();
    for &[x, y] in pts {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        *has_vertices = true;
        *min_x = (*min_x).min(x);
        *min_y = (*min_y).min(y);
        *max_x = (*max_x).max(x);
        *max_y = (*max_y).max(y);
    }
    true
}

impl Skeleton {
    pub(crate) fn render_bounds_with_scratch(
        &self,
        atlas: Option<&Atlas>,
        clipper: &mut SkeletonClipper,
        scratch: &mut Vec<f32>,
        path_buf: &mut String,
    ) -> Option<(f32, f32, f32, f32)> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut has_vertices = false;
        let mut clip_end_slot: Option<usize> = None;
        clipper.clip_end();

        for &slot_index in self.draw_order() {
            let mut call_clip_end = true;

            'slot_body: {
                let Some(slot) = self.slots.get(slot_index) else {
                    break 'slot_body;
                };
                let Some(bone) = self.bones.get(slot.bone) else {
                    break 'slot_body;
                };
                if !bone.active {
                    break 'slot_body;
                }
                let Some(attachment) = slot.applied_attachment() else {
                    break 'slot_body;
                };

                match attachment {
                    AttachmentData::Region(region) => {
                        let slot_color = slot.applied_color();
                        if slot_color[3] <= 0.0 || region.color[3] <= 0.0 {
                            break 'slot_body;
                        }
                        let path = region.sequence.resolve_path(
                            region.path.as_str(),
                            slot.applied_sequence_index(),
                            path_buf,
                        );
                        let atlas_region = atlas.and_then(|a| a.find_region(path));
                        let verts = vertices::region_world_vertices(region, bone, atlas_region);
                        let ok = if clipper.is_clipping() {
                            clipper.clip_triangles_positions(&verts, &[0, 1, 2, 2, 3, 0]);
                            include_flat_vertices_in_bounds(
                                clipper.clipped_vertices(),
                                &mut min_x,
                                &mut min_y,
                                &mut max_x,
                                &mut max_y,
                                &mut has_vertices,
                            )
                        } else {
                            include_flat_vertices_in_bounds(
                                &verts,
                                &mut min_x,
                                &mut min_y,
                                &mut max_x,
                                &mut max_y,
                                &mut has_vertices,
                            )
                        };
                        if !ok {
                            clipper.clip_end();
                            return None;
                        }
                    }
                    AttachmentData::Mesh(mesh) => {
                        let slot_color = slot.applied_color();
                        if slot_color[3] <= 0.0 || mesh.color[3] <= 0.0 {
                            break 'slot_body;
                        }
                        let len = mesh.geometry.vertices.world_vertices_len();
                        if len == 0 {
                            break 'slot_body;
                        }
                        scratch.resize(len, 0.0);
                        vertices::compute_attachment_world_vertices(
                            self,
                            slot_index,
                            &mesh.geometry.vertices,
                            0,
                            len,
                            scratch,
                            0,
                            2,
                        );
                        if clipper.is_clipping() {
                            clipper.clip_triangles_positions(
                                &scratch[..len],
                                &mesh.geometry.triangles,
                            );
                            if !include_flat_vertices_in_bounds(
                                clipper.clipped_vertices(),
                                &mut min_x,
                                &mut min_y,
                                &mut max_x,
                                &mut max_y,
                                &mut has_vertices,
                            ) {
                                clipper.clip_end();
                                return None;
                            }
                        } else {
                            for &tri_idx in &mesh.geometry.triangles {
                                let off = (tri_idx as usize) * 2;
                                if let (Some(&x), Some(&y)) =
                                    (scratch.get(off), scratch.get(off + 1))
                                {
                                    if !x.is_finite() || !y.is_finite() {
                                        clipper.clip_end();
                                        return None;
                                    }
                                    has_vertices = true;
                                    min_x = min_x.min(x);
                                    min_y = min_y.min(y);
                                    max_x = max_x.max(x);
                                    max_y = max_y.max(y);
                                }
                            }
                        }
                    }
                    AttachmentData::Clipping(clip) => {
                        if clipper.is_clipping() {
                            if clip_end_slot == Some(slot_index) {
                                clipper.clip_end();
                                clip_end_slot = None;
                            } else {
                                call_clip_end = false;
                                break 'slot_body;
                            }
                        }
                        call_clip_end = false;
                        let len = clip.vertices.world_vertices_len();
                        if len < 6 {
                            break 'slot_body;
                        }
                        scratch.resize(len, 0.0);
                        vertices::compute_attachment_world_vertices(
                            self,
                            slot_index,
                            &clip.vertices,
                            0,
                            len,
                            scratch,
                            0,
                            2,
                        );
                        if clipper.clip_start(&scratch[..len], clip.convex, clip.inverse) {
                            clip_end_slot = clip.end_slot;
                        }
                    }
                    _ => {}
                }
            }

            if call_clip_end && clipper.is_clipping() && clip_end_slot == Some(slot_index) {
                clipper.clip_end();
                clip_end_slot = None;
            }
        }

        clipper.clip_end();
        if !has_vertices {
            return None;
        }
        let width = max_x - min_x;
        let height = max_y - min_y;
        (width.is_finite() && height.is_finite()).then_some((min_x, min_y, width, height))
    }

    /// Fast unclipped, no-atlas AABB estimate over active region and mesh attachments.
    pub fn estimate_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut has_vertices = false;
        let mut scratch = Vec::new();

        for &slot_index in self.draw_order() {
            let Some(slot) = self.slots.get(slot_index) else {
                continue;
            };
            let Some(bone) = self.bones.get(slot.bone) else {
                continue;
            };
            if !bone.active {
                continue;
            }
            match slot.applied_attachment() {
                Some(AttachmentData::Region(region)) => {
                    let verts = vertices::region_world_vertices(region, bone, None);
                    if !include_flat_vertices_in_bounds(
                        &verts,
                        &mut min_x,
                        &mut min_y,
                        &mut max_x,
                        &mut max_y,
                        &mut has_vertices,
                    ) {
                        return None;
                    }
                }
                Some(AttachmentData::Mesh(mesh)) => {
                    let len = mesh.geometry.vertices.world_vertices_len();
                    scratch.resize(len, 0.0);
                    vertices::compute_attachment_world_vertices(
                        self,
                        slot_index,
                        &mesh.geometry.vertices,
                        0,
                        len,
                        &mut scratch,
                        0,
                        2,
                    );
                    if !include_flat_vertices_in_bounds(
                        &scratch[..len],
                        &mut min_x,
                        &mut min_y,
                        &mut max_x,
                        &mut max_y,
                        &mut has_vertices,
                    ) {
                        return None;
                    }
                }
                _ => {}
            }
        }

        if !has_vertices {
            return None;
        }
        let width = max_x - min_x;
        let height = max_y - min_y;
        (width.is_finite() && height.is_finite()).then_some((min_x, min_y, width, height))
    }

    /// Returns the renderable geometry's `(min_x, min_y, width, height)` in world units,
    /// accounting for atlas trim and clipping. Call after computing world transforms.
    /// Returns `None` when no vertices contribute to the bounds or any contributing vertex is
    /// non-finite.
    pub fn render_bounds(
        &self,
        atlas: Option<&Atlas>,
        clipper: &mut SkeletonClipper,
    ) -> Option<(f32, f32, f32, f32)> {
        let mut scratch = Vec::new();
        let mut path_buf = String::new();
        self.render_bounds_with_scratch(atlas, clipper, &mut scratch, &mut path_buf)
    }
}

use std::collections::HashSet;
use std::sync::Arc;

use crate::geometry::SkeletonClipper;
use crate::runtime::{compute_attachment_world_vertices, region_local_vertices_with_atlas_region};
use crate::{Atlas, AtlasId, AtlasPage, AtlasRegion, AttachmentData, BlendMode, Skeleton};

/// Packed GPU-ready Spine vertex (guaranteed 48-byte C ABI: offsets `0 / 8 / 16 / 32`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "bytemuck", derive(bytemuck::Pod, bytemuck::Zeroable))]
pub struct Vertex {
    /// World-space position in skeleton units.
    pub position: [f32; 2],
    /// Normalized texture coordinates for the draw's texture.
    pub uv: [f32; 2],
    /// Light RGBA tint in the draw's alpha encoding.
    pub color: [f32; 4],
    /// Two-color dark RGB tint with Spine's alpha encoding flag in the fourth component.
    pub dark_color: [f32; 4],
}

const _: () = {
    assert!(std::mem::size_of::<Vertex>() == 48);
    assert!(std::mem::offset_of!(Vertex, position) == 0);
    assert!(std::mem::offset_of!(Vertex, uv) == 8);
    assert!(std::mem::offset_of!(Vertex, color) == 16);
    assert!(std::mem::offset_of!(Vertex, dark_color) == 32);
};

/// Render batch metadata for a contiguous slice of [`DrawList::indices`].
///
/// Carries both `(atlas_id, page_index)` for collision-free multi-atlas page binding and
/// `texture_path` for human-readable inspection or fallback texture lookup.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// Identity of the resolved atlas, if the attachment resolved to a usable atlas page.
    pub atlas_id: Option<AtlasId>,
    /// Index of the resolved page in its atlas, if present.
    pub page_index: Option<usize>,
    /// Shared atlas texture path or fallback attachment path.
    pub texture_path: Arc<str>,
    /// Blend mode for the entire batch.
    pub blend: BlendMode,
    /// Whether the texture and vertex tint use premultiplied alpha.
    pub premultiplied_alpha: bool,
    /// Offset of the batch's first index in [`DrawList::indices`].
    pub first_index: usize,
    /// Number of indices in the batch, with three indices per triangle.
    pub index_count: usize,
}

/// Reusable output buffers and ordered batches produced by [`SkeletonRenderer`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawList {
    /// Vertex buffer shared by all batches in this list.
    pub vertices: Vec<Vertex>,
    /// Triangle indices into [`Self::vertices`].
    pub indices: Vec<u32>,
    /// Batches in submission order.
    pub draws: Vec<Draw>,
}

impl DrawList {
    /// Creates an empty list ready to receive draws.
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes all draws, indices, and vertices while retaining buffer capacity.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
    }
}

/// Configuration controlling draw-call batching inside [`SkeletonRenderer`].
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DrawListOptions {
    /// Splits batches when adjacent slots differ in light or dark vertex tint.
    pub batch_by_color: bool,
    /// Optional per-draw index count ceiling (`None` uses full `u32` range).
    /// Rounded down to a multiple of three with a minimum of three to preserve triangles.
    /// Merges may reach the limit, except for the exact [Self::oracle_compatible] settings,
    /// which require a combined count strictly below 65,535.
    pub max_indices_per_draw: Option<usize>,
}

impl DrawListOptions {
    /// Batching options matching `spine-cpp` `SkeletonRenderer` per-command splitting.
    pub const fn oracle_compatible() -> Self {
        Self {
            batch_by_color: true,
            max_indices_per_draw: Some(0xffff),
        }
    }
}

/// Stateful, reusable Spine renderer that retains clipping and vertex scratch buffers across
/// frames for zero steady-state heap allocations.
#[derive(Clone, Debug)]
pub struct SkeletonRenderer {
    clipper: SkeletonClipper,
    options: DrawListOptions,
    world_positions: Vec<f32>,
    uvs_scratch: Vec<f32>,
    path_buf: String,
    fallback_asset: Option<crate::SkeletonDataId>,
    fallback_paths: HashSet<Arc<str>>,
}

impl Default for SkeletonRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl SkeletonRenderer {
    /// Creates a renderer with the default batching options.
    pub fn new() -> Self {
        Self::with_options(DrawListOptions::default())
    }

    /// Creates a renderer with custom batching options and empty scratch buffers.
    pub fn with_options(options: DrawListOptions) -> Self {
        Self {
            clipper: SkeletonClipper::new(),
            options,
            world_positions: Vec::new(),
            uvs_scratch: Vec::new(),
            path_buf: String::new(),
            fallback_asset: None,
            fallback_paths: HashSet::new(),
        }
    }

    /// Returns the batching options in effect for subsequent rendering.
    pub fn options(&self) -> DrawListOptions {
        self.options
    }

    /// Sets the batching options for subsequent rendering.
    pub fn set_options(&mut self, options: DrawListOptions) {
        self.options = options;
    }

    /// Clears `out` and populates it with draw calls for `skeleton`.
    pub fn render(&mut self, skeleton: &Skeleton, atlas: Option<&Atlas>, out: &mut DrawList) {
        out.clear();
        self.append(skeleton, atlas, out);
    }

    /// Appends draw calls for `skeleton` into `out` without clearing existing vertices/draws.
    pub fn append(&mut self, skeleton: &Skeleton, atlas: Option<&Atlas>, out: &mut DrawList) {
        if self.fallback_asset != Some(skeleton.data().id()) {
            self.fallback_paths.clear();
            self.fallback_asset = Some(skeleton.data().id());
        }
        let v_flipped = atlas.is_some_and(Atlas::is_v_flipped);
        self.clipper.clip_end();
        let mut clip_end_slot: Option<usize> = None;

        for &slot_index in skeleton.draw_order() {
            let mut call_clip_end_for_slot = true;

            'process_slot: {
                let Some(slot) = skeleton.slots().get(slot_index) else {
                    break 'process_slot;
                };
                let Some(attachment) = slot.applied_attachment() else {
                    break 'process_slot;
                };

                match attachment {
                    AttachmentData::Region(region) => {
                        let Some(bone) = skeleton.bones().get(slot.bone_index()) else {
                            break 'process_slot;
                        };
                        let slot_color = slot.applied_color();
                        if slot_color[3] <= 0.0 || !bone.is_active() || region.color[3] <= 0.0 {
                            break 'process_slot;
                        }

                        let attachment_path = region.sequence.resolve_path(
                            region.path.as_str(),
                            slot.applied_sequence_index(),
                            &mut self.path_buf,
                        );
                        let atlas_region_opt = atlas.and_then(|a| a.find_region(attachment_path));

                        let local = region_local_vertices_with_atlas_region(
                            region.x,
                            region.y,
                            region.rotation,
                            region.width,
                            region.height,
                            region.scale_x,
                            region.scale_y,
                            atlas_region_opt,
                        );
                        let world = local.map(|(x, y)| {
                            (
                                bone.a() * x + bone.b() * y + bone.world_x(),
                                bone.c() * x + bone.d() * y + bone.world_y(),
                            )
                        });

                        let blend = skeleton
                            .data()
                            .slots()
                            .get(slot.data_index())
                            .map_or(BlendMode::Normal, |d| d.blend_mode());

                        let RegionMaterial {
                            atlas_id,
                            page_index,
                            texture_path,
                            uvs,
                            premultiplied_alpha,
                        } = resolve_region_material(
                            &mut self.fallback_paths,
                            atlas,
                            atlas_region_opt,
                            attachment_path,
                        );

                        let light_unpma = multiply_rgba(
                            multiply_rgba(skeleton.color(), slot_color),
                            region.color,
                        );
                        let light_alpha = light_unpma[3];
                        let color = apply_pma(light_unpma, premultiplied_alpha);
                        let dark_color =
                            slot_dark_color_rgba(slot, premultiplied_alpha, light_alpha);

                        if !self.clipper.is_clipping() {
                            let quad = [
                                Vertex {
                                    position: [world[0].0, world[0].1],
                                    uv: uvs[0],
                                    color,
                                    dark_color,
                                },
                                Vertex {
                                    position: [world[1].0, world[1].1],
                                    uv: uvs[1],
                                    color,
                                    dark_color,
                                },
                                Vertex {
                                    position: [world[2].0, world[2].1],
                                    uv: uvs[2],
                                    color,
                                    dark_color,
                                },
                                Vertex {
                                    position: [world[3].0, world[3].1],
                                    uv: uvs[3],
                                    color,
                                    dark_color,
                                },
                            ];
                            append_batch(
                                out,
                                &self.options,
                                atlas_id,
                                page_index,
                                texture_path,
                                blend,
                                premultiplied_alpha,
                                &quad,
                                &[0_u32, 1, 2, 2, 3, 0],
                            );
                        } else {
                            let positions: [f32; 8] = [
                                world[0].0, world[0].1, world[1].0, world[1].1, world[2].0,
                                world[2].1, world[3].0, world[3].1,
                            ];
                            let uvs_flat: [f32; 8] = [
                                uvs[0][0], uvs[0][1], uvs[1][0], uvs[1][1], uvs[2][0], uvs[2][1],
                                uvs[3][0], uvs[3][1],
                            ];
                            let indices: [u32; 6] = [0, 1, 2, 2, 3, 0];

                            self.clipper
                                .clip_triangles(&positions, &indices, &uvs_flat, 2);
                            append_clipped_batch(
                                out,
                                &self.options,
                                &self.clipper,
                                atlas_id,
                                page_index,
                                texture_path,
                                blend,
                                premultiplied_alpha,
                                color,
                                dark_color,
                            );
                        }
                    }
                    AttachmentData::Clipping(clip) => {
                        // Named deviation U6 (spine-ts 966736b7a, matching spine-cpp getBounds):
                        // If this slot is the active clipper's end slot, end the previous clip
                        // before starting the new clip on the same slot.
                        if self.clipper.is_clipping() {
                            if clip_end_slot == Some(slot_index) {
                                self.clipper.clip_end();
                                clip_end_slot = None;
                            } else {
                                call_clip_end_for_slot = false;
                                break 'process_slot;
                            }
                        }

                        let Some(bone) = skeleton.bones().get(slot.bone_index()) else {
                            break 'process_slot;
                        };
                        if !bone.is_active() {
                            break 'process_slot;
                        }

                        call_clip_end_for_slot = false;
                        let world_len = clip.vertices.world_vertices_len();
                        if world_len < 6 {
                            break 'process_slot;
                        }
                        self.world_positions.resize(world_len, 0.0);
                        compute_attachment_world_vertices(
                            skeleton,
                            slot_index,
                            &clip.vertices,
                            0,
                            world_len,
                            &mut self.world_positions,
                            0,
                            2,
                        );
                        if self.clipper.clip_start(
                            &self.world_positions[..world_len],
                            clip.convex,
                            clip.inverse,
                        ) {
                            clip_end_slot = clip.end_slot;
                        }
                    }
                    AttachmentData::Mesh(mesh) => {
                        let Some(bone) = skeleton.bones().get(slot.bone_index()) else {
                            break 'process_slot;
                        };
                        let slot_color = slot.applied_color();
                        if slot_color[3] <= 0.0 || !bone.is_active() || mesh.color[3] <= 0.0 {
                            break 'process_slot;
                        }

                        let blend = skeleton
                            .data()
                            .slots()
                            .get(slot.data_index())
                            .map_or(BlendMode::Normal, |d| d.blend_mode());

                        let attachment_path = mesh.sequence.resolve_path(
                            mesh.path.as_str(),
                            slot.applied_sequence_index(),
                            &mut self.path_buf,
                        );

                        let MeshMaterial {
                            atlas_id,
                            page_index,
                            texture_path,
                            region_and_page: atlas_region_and_page,
                            premultiplied_alpha: pma,
                        } = resolve_mesh_material(&mut self.fallback_paths, atlas, attachment_path);

                        let light_unpma =
                            multiply_rgba(multiply_rgba(skeleton.color(), slot_color), mesh.color);
                        let light_alpha = light_unpma[3];
                        let color = apply_pma(light_unpma, pma);
                        let dark_color = slot_dark_color_rgba(slot, pma, light_alpha);

                        let world_len = mesh.geometry.vertices.world_vertices_len();
                        let vcount = world_len / 2;
                        if vcount == 0 || mesh.geometry.triangles.is_empty() {
                            break 'process_slot;
                        }
                        self.world_positions.resize(world_len, 0.0);
                        compute_attachment_world_vertices(
                            skeleton,
                            slot_index,
                            &mesh.geometry.vertices,
                            0,
                            world_len,
                            &mut self.world_positions,
                            0,
                            2,
                        );

                        if !self.clipper.is_clipping() {
                            let base = out.vertices.len() as u32;
                            out.vertices.reserve(vcount);
                            for i in 0..vcount {
                                let raw_uv =
                                    mesh.geometry.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                                let uv = atlas_region_and_page
                                    .map(|(r, p)| map_mesh_uv_to_page(raw_uv, r, p, v_flipped))
                                    .unwrap_or(raw_uv);
                                out.vertices.push(Vertex {
                                    position: [
                                        self.world_positions[i * 2],
                                        self.world_positions[i * 2 + 1],
                                    ],
                                    uv,
                                    color,
                                    dark_color,
                                });
                            }
                            append_indices_and_draw(
                                out,
                                &self.options,
                                base,
                                atlas_id,
                                page_index,
                                texture_path,
                                blend,
                                pma,
                                &mesh.geometry.triangles,
                            );
                        } else {
                            self.uvs_scratch.clear();
                            self.uvs_scratch.reserve(world_len);
                            for i in 0..vcount {
                                let raw_uv =
                                    mesh.geometry.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                                let uv = atlas_region_and_page
                                    .map(|(r, p)| map_mesh_uv_to_page(raw_uv, r, p, v_flipped))
                                    .unwrap_or(raw_uv);
                                self.uvs_scratch.push(uv[0]);
                                self.uvs_scratch.push(uv[1]);
                            }
                            self.clipper.clip_triangles(
                                &self.world_positions[..world_len],
                                &mesh.geometry.triangles,
                                &self.uvs_scratch,
                                2,
                            );
                            append_clipped_batch(
                                out,
                                &self.options,
                                &self.clipper,
                                atlas_id,
                                page_index,
                                texture_path,
                                blend,
                                pma,
                                color,
                                dark_color,
                            );
                        }
                    }
                    AttachmentData::Point(_)
                    | AttachmentData::Path(_)
                    | AttachmentData::BoundingBox(_) => {}
                }
            }

            if call_clip_end_for_slot
                && self.clipper.is_clipping()
                && clip_end_slot == Some(slot_index)
            {
                self.clipper.clip_end();
                clip_end_slot = None;
            }
        }

        self.clipper.clip_end();
    }
}

/// Stateless convenience helper for one-off rendering without an atlas.
pub fn build_draw_list(skeleton: &Skeleton) -> DrawList {
    let mut out = DrawList::default();
    let mut renderer = SkeletonRenderer::new();
    renderer.render(skeleton, None, &mut out);
    out
}

/// Stateless convenience helper for one-off rendering with an atlas.
pub fn build_draw_list_with_atlas(skeleton: &Skeleton, atlas: &Atlas) -> DrawList {
    let mut out = DrawList::default();
    let mut renderer = SkeletonRenderer::new();
    renderer.render(skeleton, Some(atlas), &mut out);
    out
}

/// Stateless convenience helper appending into an existing [`DrawList`].
pub fn append_draw_list_with_atlas(out: &mut DrawList, skeleton: &Skeleton, atlas: &Atlas) {
    let mut renderer = SkeletonRenderer::new();
    renderer.append(skeleton, Some(atlas), out);
}

fn shared_path(paths: &mut HashSet<Arc<str>>, path: &str) -> Arc<str> {
    if let Some(shared) = paths.get(path) {
        return Arc::clone(shared);
    }
    let shared: Arc<str> = Arc::from(path);
    paths.insert(Arc::clone(&shared));
    shared
}

struct RegionMaterial {
    atlas_id: Option<AtlasId>,
    page_index: Option<usize>,
    texture_path: Arc<str>,
    uvs: [[f32; 2]; 4],
    premultiplied_alpha: bool,
}

struct MeshMaterial<'a> {
    atlas_id: Option<AtlasId>,
    page_index: Option<usize>,
    texture_path: Arc<str>,
    region_and_page: Option<(&'a AtlasRegion, &'a AtlasPage)>,
    premultiplied_alpha: bool,
}

#[inline]
fn resolve_region_material(
    paths: &mut HashSet<Arc<str>>,
    atlas: Option<&Atlas>,
    atlas_region_opt: Option<&AtlasRegion>,
    fallback_path: &str,
) -> RegionMaterial {
    const FALLBACK_UVS: [[f32; 2]; 4] = [[1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0]];
    if let (Some(atlas), Some(atlas_region)) = (atlas, atlas_region_opt) {
        let page_idx = atlas_region.page();
        if let Some(page) = atlas.pages().get(page_idx)
            && page.width > 0
            && page.height > 0
        {
            let path = atlas
                .page_path_arc(page_idx)
                .cloned()
                .unwrap_or_else(|| shared_path(paths, page.texture_path.as_str()));
            return RegionMaterial {
                atlas_id: Some(atlas.id()),
                page_index: Some(page_idx),
                texture_path: path,
                uvs: atlas_region_uvs_for_region_attachment(atlas_region),
                premultiplied_alpha: page.pma,
            };
        }
    }
    RegionMaterial {
        atlas_id: None,
        page_index: None,
        texture_path: shared_path(paths, fallback_path),
        uvs: FALLBACK_UVS,
        premultiplied_alpha: false,
    }
}

#[inline]
fn resolve_mesh_material<'a>(
    paths: &mut HashSet<Arc<str>>,
    atlas: Option<&'a Atlas>,
    attachment_path: &str,
) -> MeshMaterial<'a> {
    if let Some(atlas) = atlas
        && let Some(atlas_region) = atlas.find_region(attachment_path)
    {
        let page_idx = atlas_region.page();
        if let Some(page) = atlas.pages().get(page_idx)
            && page.width > 0
            && page.height > 0
        {
            let path = atlas
                .page_path_arc(page_idx)
                .cloned()
                .unwrap_or_else(|| shared_path(paths, page.texture_path.as_str()));
            return MeshMaterial {
                atlas_id: Some(atlas.id()),
                page_index: Some(page_idx),
                texture_path: path,
                region_and_page: Some((atlas_region, page)),
                premultiplied_alpha: page.pma,
            };
        }
    }
    MeshMaterial {
        atlas_id: None,
        page_index: None,
        texture_path: shared_path(paths, attachment_path),
        region_and_page: None,
        premultiplied_alpha: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn append_clipped_batch(
    out: &mut DrawList,
    options: &DrawListOptions,
    clipper: &SkeletonClipper,
    atlas_id: Option<AtlasId>,
    page_index: Option<usize>,
    texture_path: Arc<str>,
    blend: BlendMode,
    premultiplied_alpha: bool,
    color: [f32; 4],
    dark_color: [f32; 4],
) {
    let pos = clipper.clipped_vertices();
    let uvs = clipper.clipped_uvs();
    let idx = clipper.clipped_triangles();
    if pos.is_empty() || uvs.is_empty() || idx.is_empty() {
        return;
    }

    let base = out.vertices.len() as u32;
    let count = pos.len() / 2;
    out.vertices.reserve(count);
    for i in 0..count {
        out.vertices.push(Vertex {
            position: [pos[i * 2], pos[i * 2 + 1]],
            uv: [uvs[i * 2], uvs[i * 2 + 1]],
            color,
            dark_color,
        });
    }
    append_indices_and_draw(
        out,
        options,
        base,
        atlas_id,
        page_index,
        texture_path,
        blend,
        premultiplied_alpha,
        idx,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_batch(
    out: &mut DrawList,
    options: &DrawListOptions,
    atlas_id: Option<AtlasId>,
    page_index: Option<usize>,
    texture_path: Arc<str>,
    blend: BlendMode,
    premultiplied_alpha: bool,
    vertices: &[Vertex],
    indices: &[u32],
) {
    if vertices.is_empty() || indices.is_empty() {
        return;
    }
    let base = out.vertices.len() as u32;
    out.vertices.extend_from_slice(vertices);
    append_indices_and_draw(
        out,
        options,
        base,
        atlas_id,
        page_index,
        texture_path,
        blend,
        premultiplied_alpha,
        indices,
    );
}

#[inline]
fn pack_rgba8(color: [f32; 4]) -> u32 {
    let r = (color[0].clamp(0.0, 1.0) * 255.0) as u32;
    let g = (color[1].clamp(0.0, 1.0) * 255.0) as u32;
    let b = (color[2].clamp(0.0, 1.0) * 255.0) as u32;
    let a = (color[3].clamp(0.0, 1.0) * 255.0) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

#[allow(clippy::too_many_arguments)]
fn append_indices_and_draw(
    out: &mut DrawList,
    options: &DrawListOptions,
    base: u32,
    atlas_id: Option<AtlasId>,
    page_index: Option<usize>,
    texture_path: Arc<str>,
    blend: BlendMode,
    premultiplied_alpha: bool,
    indices: &[u32],
) {
    if indices.is_empty() {
        return;
    }

    let chunk_limit = options.max_indices_per_draw.map(|max| (max.max(3) / 3) * 3);
    let mut offset = 0usize;
    while offset < indices.len() {
        let take = match chunk_limit {
            Some(max) => (indices.len() - offset).min(max),
            None => indices.len() - offset,
        };
        let slice = &indices[offset..offset + take];
        offset += take;

        let first_index = out.indices.len();
        out.indices.reserve(slice.len());
        for &idx in slice {
            out.indices.push(base + idx);
        }

        let mut merged = false;
        if let Some(last) = out.draws.last_mut() {
            let expected = last.first_index + last.index_count;
            let combined = last.index_count + slice.len();
            let within_index_limit = if *options == DrawListOptions::oracle_compatible() {
                combined < 0xffff
            } else {
                chunk_limit.is_none_or(|max| combined <= max)
            };
            let colors_match = if options.batch_by_color {
                let last_first = out.indices[last.first_index] as usize;
                let first_new = out.indices[first_index] as usize;
                out.vertices
                    .get(last_first)
                    .zip(out.vertices.get(first_new))
                    .is_some_and(|(a, b)| {
                        pack_rgba8(a.color) == pack_rgba8(b.color)
                            && pack_rgba8(a.dark_color) == pack_rgba8(b.dark_color)
                    })
            } else {
                true
            };
            let same_texture = match (last.atlas_id, atlas_id, last.page_index, page_index) {
                (Some(a0), Some(a1), Some(p0), Some(p1)) => a0 == a1 && p0 == p1,
                (None, None, _, _) => last.texture_path == texture_path,
                _ => false,
            };

            if same_texture
                && last.blend == blend
                && last.premultiplied_alpha == premultiplied_alpha
                && expected == first_index
                && colors_match
                && within_index_limit
            {
                last.index_count += slice.len();
                merged = true;
            }
        }

        if !merged {
            out.draws.push(Draw {
                atlas_id,
                page_index,
                texture_path: texture_path.clone(),
                blend,
                premultiplied_alpha,
                first_index,
                index_count: slice.len(),
            });
        }
    }
}

fn atlas_region_uvs_for_region_attachment(region: &AtlasRegion) -> [[f32; 2]; 4] {
    let u = region.u();
    let v = region.v();
    let u2 = region.u2();
    let v2 = region.v2();
    if region.degrees() == 90 {
        [[u2, v], [u2, v2], [u, v2], [u, v]]
    } else {
        [[u2, v2], [u, v2], [u, v], [u2, v]]
    }
}

fn map_mesh_uv_to_page(
    region_uv: [f32; 2],
    region: &AtlasRegion,
    page: &AtlasPage,
    v_flipped: bool,
) -> [f32; 2] {
    let tex_w = page.width.max(1) as f32;
    let tex_h = page.height.max(1) as f32;

    let mut u = region.x() as f32 / tex_w;
    let mut v = region.y() as f32 / tex_h;

    let ow = region.original_width().max(1) as f32;
    let oh = region.original_height().max(1) as f32;
    let ox = region.offset_x();
    let oy = region.offset_y();
    let pw = region.packed_width() as f32;
    let ph = region.packed_height() as f32;

    let [out_u, mut out_v] = match region.degrees() {
        90 => {
            u -= (oh - oy - pw) / tex_w;
            v -= (ow - ox - ph) / tex_h;
            let width = oh / tex_w;
            let height = ow / tex_h;
            [u + region_uv[1] * width, v + (1.0 - region_uv[0]) * height]
        }
        180 => {
            u -= (ow - ox - pw) / tex_w;
            v -= oy / tex_h;
            let width = ow / tex_w;
            let height = oh / tex_h;
            [
                u + (1.0 - region_uv[0]) * width,
                v + (1.0 - region_uv[1]) * height,
            ]
        }
        270 => {
            u -= oy / tex_w;
            v -= ox / tex_h;
            let width = oh / tex_w;
            let height = ow / tex_h;
            [u + (1.0 - region_uv[1]) * width, v + region_uv[0] * height]
        }
        _ => {
            u -= ox / tex_w;
            v -= (oh - oy - ph) / tex_h;
            let width = ow / tex_w;
            let height = oh / tex_h;
            [u + region_uv[0] * width, v + region_uv[1] * height]
        }
    };
    if v_flipped {
        out_v = 1.0 - out_v;
    }
    [out_u, out_v]
}

#[inline]
fn apply_pma(mut color: [f32; 4], premultiplied_alpha: bool) -> [f32; 4] {
    if premultiplied_alpha {
        let a = color[3];
        color[0] *= a;
        color[1] *= a;
        color[2] *= a;
    }
    color
}

#[inline]
fn multiply_rgba(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

#[inline]
fn slot_dark_color_rgba(
    slot: &crate::runtime::Slot,
    premultiplied_alpha: bool,
    light_alpha: f32,
) -> [f32; 4] {
    if !slot.applied_has_dark_color() {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let dc = slot.applied_dark_color();
    if premultiplied_alpha {
        [
            dc[0] * light_alpha,
            dc[1] * light_alpha,
            dc[2] * light_alpha,
            1.0,
        ]
    } else {
        [dc[0], dc[1], dc[2], 0.0]
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    #[test]
    fn draw_limits_preserve_triangles_and_only_oracle_merges_are_strict() {
        let mut out = DrawList::new();
        let mut append = |options: DrawListOptions, first: usize, second: usize| {
            out.clear();
            out.vertices.push(Vertex {
                position: [0.0; 2],
                uv: [0.0; 2],
                color: [1.0; 4],
                dark_color: [0.0; 4],
            });
            for count in [first, second] {
                append_indices_and_draw(
                    &mut out,
                    &options,
                    0,
                    None,
                    None,
                    Arc::from("a"),
                    BlendMode::Normal,
                    false,
                    &vec![0; count],
                );
            }
            out.draws
                .iter()
                .map(|draw| draw.index_count)
                .collect::<Vec<_>>()
        };
        for max in 0..6 {
            assert_eq!(
                append(
                    DrawListOptions {
                        batch_by_color: false,
                        max_indices_per_draw: Some(max)
                    },
                    6,
                    3
                ),
                [3, 3, 3]
            );
        }
        let oracle = DrawListOptions::oracle_compatible();
        assert_eq!(append(oracle, 65532, 3), [65532, 3]);
        assert_eq!(
            append(
                DrawListOptions {
                    batch_by_color: false,
                    ..oracle
                },
                65532,
                3
            ),
            [65535]
        );
        assert_eq!(
            append(
                DrawListOptions {
                    batch_by_color: true,
                    max_indices_per_draw: Some(6)
                },
                3,
                3
            ),
            [6]
        );
    }
}

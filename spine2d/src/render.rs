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

    /// Returns finite world-space minimum and maximum coordinates across indexed vertices.
    ///
    /// Iterates [`Self::indices`] in `O(I)` time so unreferenced vertices are ignored, matching
    /// [`Skeleton::render_bounds`]. Returns `None` if no indexed vertices are present or any
    /// referenced vertex coordinate is non-finite.
    pub fn bounds_min_max(&self) -> Option<([f32; 2], [f32; 2])> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut has_vertices = false;
        for &index in &self.indices {
            let Some(vertex) = self.vertices.get(index as usize) else {
                continue;
            };
            let [x, y] = vertex.position;
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            has_vertices = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        has_vertices.then_some(([min_x, min_y], [max_x, max_y]))
    }

    /// Returns finite world-space bounds as `(min_x, min_y, width, height)` across indexed
    /// vertices.
    ///
    /// Iterates [`Self::indices`] in `O(I)` time, returning `None` when empty, when any
    /// referenced vertex coordinate is non-finite, or when `width`/`height` overflows `f32`.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let ([min_x, min_y], [max_x, max_y]) = self.bounds_min_max()?;
        let width = max_x - min_x;
        let height = max_y - min_y;
        (width.is_finite() && height.is_finite()).then_some((min_x, min_y, width, height))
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

/// One visible, post-clipping attachment emitted in draw order.
#[non_exhaustive]
#[derive(Copy, Clone, Debug)]
pub struct RenderPart<'a> {
    /// Zero-based setup slot index in [`Skeleton::slots`]; parts are emitted in
    /// [`Skeleton::draw_order`] order.
    pub slot_index: usize,
    /// Attachment that produced this geometry.
    pub attachment: &'a AttachmentData,
    /// Identity of the resolved atlas, if any.
    pub atlas_id: Option<AtlasId>,
    /// Index of the resolved atlas page, if any.
    pub page_index: Option<usize>,
    /// Index into the resolved atlas region table, if any.
    pub region_index: Option<usize>,
    /// Resolved atlas region, if any.
    pub atlas_region: Option<&'a AtlasRegion>,
    /// Resolved atlas page, if any.
    pub atlas_page: Option<&'a AtlasPage>,
    /// Shared texture path for the material.
    pub texture_path: &'a Arc<str>,
    /// Blend mode for the geometry.
    pub blend: BlendMode,
    /// Whether the light tint uses premultiplied-alpha encoding.
    pub premultiplied_alpha: bool,
    /// World-space position pairs.
    pub positions: &'a [[f32; 2]],
    /// Normalized texture-coordinate pairs.
    pub uvs: &'a [[f32; 2]],
    /// Zero-based triangle indices into positions and uvs.
    pub indices: &'a [u32],
    /// Light RGBA tint.
    pub color: [f32; 4],
    /// Two-color dark tint with Spine's alpha flag in the fourth component.
    pub dark_color: [f32; 4],
}

impl RenderPart<'_> {
    /// Returns the number of emitted position pairs.
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// Returns the packed atlas region's normalized UV bounds, if resolved.
    pub fn uv_bounds(&self) -> Option<[f32; 4]> {
        self.atlas_region.map(AtlasRegion::uv_bounds)
    }

    /// Returns packed atlas UV bounds inset by page texels, if both are resolved.
    pub fn uv_bounds_inset(&self, inset_texels: f32) -> Option<[f32; 4]> {
        self.atlas_region
            .zip(self.atlas_page)
            .map(|(region, page)| region.uv_bounds_inset(page, inset_texels))
    }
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

    /// Returns renderable world-space bounds using the renderer's reusable scratch buffers.
    pub fn render_bounds(
        &mut self,
        skeleton: &Skeleton,
        atlas: Option<&Atlas>,
    ) -> Option<(f32, f32, f32, f32)> {
        skeleton.render_bounds_with_scratch(
            atlas,
            &mut self.clipper,
            &mut self.world_positions,
            &mut self.path_buf,
        )
    }

    /// Appends draw calls for `skeleton` into `out` without clearing existing vertices/draws.
    pub fn append(&mut self, skeleton: &Skeleton, atlas: Option<&Atlas>, out: &mut DrawList) {
        let options = self.options;
        self.emit(skeleton, atlas, |part| {
            let key = DrawKey {
                atlas_id: part.atlas_id,
                page_index: part.page_index,
                texture_path: Arc::clone(part.texture_path),
                blend: part.blend,
                premultiplied_alpha: part.premultiplied_alpha,
            };
            let base = out.vertices.len() as u32;
            out.vertices.reserve(part.vertex_count());
            for (&position, &uv) in part.positions.iter().zip(part.uvs.iter()) {
                out.vertices.push(Vertex {
                    position,
                    uv,
                    color: part.color,
                    dark_color: part.dark_color,
                });
            }
            append_indices_and_draw(out, &options, base, key, part.indices);
        });
    }

    /// Emits visible, post-clipping geometry in skeleton draw order.
    pub fn emit(
        &mut self,
        skeleton: &Skeleton,
        atlas: Option<&Atlas>,
        mut on_part: impl FnMut(RenderPart<'_>),
    ) {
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
                        let region_index_opt =
                            atlas.and_then(|a| a.find_region_index(attachment_path));
                        let atlas_region_opt = atlas
                            .zip(region_index_opt)
                            .and_then(|(a, idx)| a.region(idx));
                        let local =
                            region_local_vertices_with_atlas_region(region, atlas_region_opt);
                        let world = local.map(|(x, y)| {
                            [
                                bone.a() * x + bone.b() * y + bone.world_x(),
                                bone.c() * x + bone.d() * y + bone.world_y(),
                            ]
                        });

                        let blend = skeleton
                            .data()
                            .slots()
                            .get(slot.data_index())
                            .map_or(BlendMode::Normal, |data| data.blend_mode());
                        let material = resolve_part_material(
                            &mut self.fallback_paths,
                            atlas,
                            region_index_opt,
                            atlas_region_opt,
                            attachment_path,
                            blend,
                            skeleton.color(),
                            slot,
                            slot_color,
                            region.color,
                        );
                        let uvs = material.atlas_region.map_or(
                            [[1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0]],
                            atlas_region_uvs_for_region_attachment,
                        );
                        emit_part(
                            &mut self.clipper,
                            slot_index,
                            attachment,
                            &material,
                            &world,
                            &uvs,
                            &[0_u32, 1, 2, 2, 3, 0],
                            &mut on_part,
                        );
                    }
                    AttachmentData::Clipping(clip) => {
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
                            .map_or(BlendMode::Normal, |data| data.blend_mode());
                        let attachment_path = mesh.sequence.resolve_path(
                            mesh.path.as_str(),
                            slot.applied_sequence_index(),
                            &mut self.path_buf,
                        );
                        let region_index_opt =
                            atlas.and_then(|a| a.find_region_index(attachment_path));
                        let atlas_region_opt = atlas
                            .zip(region_index_opt)
                            .and_then(|(a, idx)| a.region(idx));
                        let material = resolve_part_material(
                            &mut self.fallback_paths,
                            atlas,
                            region_index_opt,
                            atlas_region_opt,
                            attachment_path,
                            blend,
                            skeleton.color(),
                            slot,
                            slot_color,
                            mesh.color,
                        );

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
                        self.uvs_scratch.clear();
                        self.uvs_scratch.reserve(world_len);
                        for i in 0..vcount {
                            let raw_uv = mesh.geometry.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                            let uv = material
                                .atlas_region
                                .zip(material.atlas_page)
                                .map(|(region, page)| {
                                    map_mesh_uv_to_page(raw_uv, region, page, v_flipped)
                                })
                                .unwrap_or(raw_uv);
                            self.uvs_scratch.extend_from_slice(&uv);
                        }

                        let (positions, _) = self.world_positions[..world_len].as_chunks::<2>();
                        let (uvs, _) = self.uvs_scratch.as_chunks::<2>();
                        emit_part(
                            &mut self.clipper,
                            slot_index,
                            attachment,
                            &material,
                            positions,
                            uvs,
                            &mesh.geometry.triangles,
                            &mut on_part,
                        );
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

struct DrawKey {
    atlas_id: Option<AtlasId>,
    page_index: Option<usize>,
    texture_path: Arc<str>,
    blend: BlendMode,
    premultiplied_alpha: bool,
}

struct ResolvedPartMaterial<'a> {
    key: DrawKey,
    region_index: Option<usize>,
    atlas_region: Option<&'a AtlasRegion>,
    atlas_page: Option<&'a AtlasPage>,
    color: [f32; 4],
    dark_color: [f32; 4],
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn resolve_part_material<'a>(
    paths: &mut HashSet<Arc<str>>,
    atlas: Option<&'a Atlas>,
    region_index: Option<usize>,
    region: Option<&'a AtlasRegion>,
    attachment_path: &str,
    blend: BlendMode,
    skeleton_color: [f32; 4],
    slot: &crate::runtime::Slot,
    slot_color: [f32; 4],
    attachment_color: [f32; 4],
) -> ResolvedPartMaterial<'a> {
    let (key, resolved) =
        resolve_material(paths, atlas, region_index, region, attachment_path, blend);
    let (region_index, atlas_region, atlas_page) = match resolved {
        Some((idx, r, p)) => (Some(idx), Some(r), Some(p)),
        None => (None, None, None),
    };
    let light_unpma = multiply_rgba(multiply_rgba(skeleton_color, slot_color), attachment_color);
    let light_alpha = light_unpma[3];
    let color = apply_pma(light_unpma, key.premultiplied_alpha);
    let dark_color = slot_dark_color_rgba(slot, key.premultiplied_alpha, light_alpha);
    ResolvedPartMaterial {
        key,
        region_index,
        atlas_region,
        atlas_page,
        color,
        dark_color,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_part(
    clipper: &mut SkeletonClipper,
    slot_index: usize,
    attachment: &AttachmentData,
    material: &ResolvedPartMaterial<'_>,
    positions: &[[f32; 2]],
    uvs: &[[f32; 2]],
    indices: &[u32],
    on_part: &mut impl FnMut(RenderPart<'_>),
) {
    let (out_positions, out_uvs, out_indices) = if !clipper.is_clipping() {
        (positions, uvs, indices)
    } else {
        clipper.clip_triangles(positions.as_flattened(), indices, uvs.as_flattened(), 2);
        let clipped_pos = clipper.clipped_vertices();
        let clipped_uvs = clipper.clipped_uvs();
        let clipped_idx = clipper.clipped_triangles();
        if clipped_pos.is_empty() || clipped_uvs.is_empty() || clipped_idx.is_empty() {
            return;
        }
        let (clipped_positions, _) = clipped_pos.as_chunks::<2>();
        let (clipped_uvs, _) = clipped_uvs.as_chunks::<2>();
        (clipped_positions, clipped_uvs, clipped_idx)
    };
    on_part(RenderPart {
        slot_index,
        attachment,
        atlas_id: material.key.atlas_id,
        page_index: material.key.page_index,
        region_index: material.region_index,
        atlas_region: material.atlas_region,
        atlas_page: material.atlas_page,
        texture_path: &material.key.texture_path,
        blend: material.key.blend,
        premultiplied_alpha: material.key.premultiplied_alpha,
        positions: out_positions,
        uvs: out_uvs,
        indices: out_indices,
        color: material.color,
        dark_color: material.dark_color,
    });
}

#[inline]
fn resolve_material<'a>(
    paths: &mut HashSet<Arc<str>>,
    atlas: Option<&'a Atlas>,
    region_index: Option<usize>,
    region: Option<&'a AtlasRegion>,
    attachment_path: &str,
    blend: BlendMode,
) -> (DrawKey, Option<(usize, &'a AtlasRegion, &'a AtlasPage)>) {
    if let (Some(atlas), Some(region_index), Some(region)) = (atlas, region_index, region)
        && let Some(page) = atlas.pages().get(region.page())
        && page.width > 0
        && page.height > 0
    {
        let page_index = region.page();
        let key = DrawKey {
            atlas_id: Some(atlas.id()),
            page_index: Some(page_index),
            texture_path: atlas
                .page_path_arc(page_index)
                .cloned()
                .unwrap_or_else(|| shared_path(paths, page.texture_path.as_str())),
            blend,
            premultiplied_alpha: page.pma,
        };
        return (key, Some((region_index, region, page)));
    }
    let key = DrawKey {
        atlas_id: None,
        page_index: None,
        texture_path: shared_path(paths, attachment_path),
        blend,
        premultiplied_alpha: false,
    };
    (key, None)
}

#[inline]
fn pack_rgba8(color: [f32; 4]) -> u32 {
    let r = (color[0].clamp(0.0, 1.0) * 255.0) as u32;
    let g = (color[1].clamp(0.0, 1.0) * 255.0) as u32;
    let b = (color[2].clamp(0.0, 1.0) * 255.0) as u32;
    let a = (color[3].clamp(0.0, 1.0) * 255.0) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

fn append_indices_and_draw(
    out: &mut DrawList,
    options: &DrawListOptions,
    base: u32,
    key: DrawKey,
    indices: &[u32],
) {
    if indices.is_empty() {
        return;
    }

    let DrawKey {
        atlas_id,
        page_index,
        texture_path,
        blend,
        premultiplied_alpha,
    } = key;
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
    match region.degrees() {
        90 => [[u2, v], [u2, v2], [u, v2], [u, v]],
        180 => [[u, v], [u2, v], [u2, v2], [u, v2]],
        270 => [[u, v2], [u, v], [u2, v], [u2, v2]],
        _ => [[u2, v2], [u, v2], [u, v], [u2, v]],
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
                    DrawKey {
                        atlas_id: None,
                        page_index: None,
                        texture_path: Arc::from("a"),
                        blend: BlendMode::Normal,
                        premultiplied_alpha: false,
                    },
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

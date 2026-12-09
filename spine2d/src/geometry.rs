/// Ear-clipping triangulator and convex polygon decomposer matching upstream `spine::Triangulator`.
#[derive(Clone, Debug, Default)]
pub struct Triangulator {
    indices: Vec<usize>,
    is_concave_flags: Vec<bool>,
    triangles: Vec<u32>,
    /// Reusable polygon pool (`active_convex` tracks how many entries are live).
    convex_polygons: Vec<Vec<f32>>,
    convex_polygons_indices: Vec<Vec<usize>>,
}

impl Triangulator {
    /// Creates a triangulator with reusable scratch buffers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Triangulates a simple polygon of interleaved `[x, y]` pairs.
    /// The returned indices form triples and address vertices, starting at zero.
    pub fn triangulate(&mut self, vertices: &[f32]) -> &[u32] {
        self.triangulate_inner(vertices);
        &self.triangles
    }

    fn triangulate_inner(&mut self, vertices: &[f32]) {
        let mut vertex_count = vertices.len() / 2;
        self.triangles.clear();
        if vertex_count < 3 {
            return;
        }

        self.indices.clear();
        self.indices.extend(0..vertex_count);
        self.is_concave_flags.clear();
        self.is_concave_flags.extend(
            (0..vertex_count).map(|i| is_concave_at(i, vertex_count, vertices, &self.indices)),
        );

        let needed = vertex_count.saturating_sub(2) * 3;
        if self.triangles.capacity() < needed {
            self.triangles.reserve(needed - self.triangles.capacity());
        }

        while vertex_count > 3 {
            let mut previous = vertex_count - 1;
            let mut next = 1usize;
            let mut i = 0usize;

            loop {
                if !self.is_concave_flags[i] {
                    let p1 = self.indices[previous] * 2;
                    let p2 = self.indices[i] * 2;
                    let p3 = self.indices[next] * 2;

                    let p1x = vertices[p1];
                    let p1y = vertices[p1 + 1];
                    let p2x = vertices[p2];
                    let p2y = vertices[p2 + 1];
                    let p3x = vertices[p3];
                    let p3y = vertices[p3 + 1];

                    let mut ear = true;
                    let mut ii = (next + 1) % vertex_count;
                    while ii != previous {
                        if self.is_concave_flags[ii] {
                            let v = self.indices[ii] * 2;
                            let vx = vertices[v];
                            let vy = vertices[v + 1];
                            if positive_area(p3x, p3y, p1x, p1y, vx, vy)
                                && positive_area(p1x, p1y, p2x, p2y, vx, vy)
                                && positive_area(p2x, p2y, p3x, p3y, vx, vy)
                            {
                                ear = false;
                                break;
                            }
                        }
                        ii = (ii + 1) % vertex_count;
                    }

                    if ear {
                        break;
                    }
                }

                if next == 0 {
                    while i > 0 {
                        if !self.is_concave_flags[i] {
                            break;
                        }
                        i -= 1;
                    }
                    break;
                }

                previous = i;
                i = next;
                next = (next + 1) % vertex_count;
            }

            self.triangles
                .push(self.indices[(vertex_count + i - 1) % vertex_count] as u32);
            self.triangles.push(self.indices[i] as u32);
            self.triangles
                .push(self.indices[(i + 1) % vertex_count] as u32);

            self.indices.remove(i);
            self.is_concave_flags.remove(i);
            vertex_count -= 1;

            let previous_index = (vertex_count + i - 1) % vertex_count;
            let next_index = if i == vertex_count { 0 } else { i };
            self.is_concave_flags[previous_index] =
                is_concave_at(previous_index, vertex_count, vertices, &self.indices);
            self.is_concave_flags[next_index] =
                is_concave_at(next_index, vertex_count, vertices, &self.indices);
        }

        if vertex_count == 3 {
            self.triangles.push(self.indices[2] as u32);
            self.triangles.push(self.indices[0] as u32);
            self.triangles.push(self.indices[1] as u32);
        }
    }

    /// Triangulates and decomposes a polygon directly into `out_pool` (reusing inner `Vec<f32>`
    /// allocations across calls) and returns the number of active clockwise closed convex polygons.
    fn triangulate_and_decompose_into(
        &mut self,
        vertices: &[f32],
        out_pool: &mut Vec<Vec<f32>>,
    ) -> usize {
        self.triangulate_inner(vertices);
        let n = decompose_pooled(
            vertices,
            &self.triangles,
            &mut self.convex_polygons,
            &mut self.convex_polygons_indices,
        );
        let mut active = 0usize;
        for poly in self.convex_polygons.iter_mut().take(n) {
            if poly.is_empty() {
                continue;
            }
            make_clockwise(poly);
            if poly.len() >= 6 {
                let x0 = poly[0];
                let y0 = poly[1];
                if active >= out_pool.len() {
                    out_pool.push(Vec::new());
                }
                let dst = &mut out_pool[active];
                dst.clear();
                dst.extend_from_slice(poly);
                dst.push(x0);
                dst.push(y0);
                active += 1;
            }
        }
        active
    }

    /// Merges triangles from `vertices` into owned convex polygons of interleaved `[x, y]` pairs.
    /// Pass triples of vertex indices from a triangulation of the same polygon.
    pub fn decompose(&mut self, vertices: &[f32], triangles: &[u32]) -> Vec<Vec<f32>> {
        let n = decompose_pooled(
            vertices,
            triangles,
            &mut self.convex_polygons,
            &mut self.convex_polygons_indices,
        );
        let mut out = Vec::with_capacity(n);
        for poly in self.convex_polygons.iter().take(n) {
            if !poly.is_empty() {
                out.push(poly.clone());
            }
        }
        out
    }
}

/// Decomposes `triangles` into convex polygons inside reusable pools `polygons` / `polygons_indices`
/// without freeing inner `Vec` capacities. Returns the number of candidate slots populated.
fn decompose_pooled(
    vertices: &[f32],
    triangles: &[u32],
    polygons: &mut Vec<Vec<f32>>,
    polygons_indices: &mut Vec<Vec<usize>>,
) -> usize {
    let mut active = 0usize;
    let mut cur_slot: Option<usize> = None;
    let mut fan_base_index: Option<usize> = None;
    let mut last_winding: i32 = 0;

    let (tri_chunks, _) = triangles.as_chunks::<3>();
    for &[i0, i1, i2] in tri_chunks {
        let Some(t1) = (i0 as usize).checked_mul(2) else {
            continue;
        };
        let Some(t2) = (i1 as usize).checked_mul(2) else {
            continue;
        };
        let Some(t3) = (i2 as usize).checked_mul(2) else {
            continue;
        };
        if t1 + 1 >= vertices.len() || t2 + 1 >= vertices.len() || t3 + 1 >= vertices.len() {
            continue;
        }

        let x1 = vertices[t1];
        let y1 = vertices[t1 + 1];
        let x2 = vertices[t2];
        let y2 = vertices[t2 + 1];
        let x3 = vertices[t3];
        let y3 = vertices[t3 + 1];

        let mut merged = false;
        if let Some(slot) = cur_slot
            && fan_base_index == Some(t1)
            && polygons[slot].len() >= 4
        {
            let poly = &mut polygons[slot];
            let o = poly.len() - 4;
            let winding1 = winding(poly[o], poly[o + 1], poly[o + 2], poly[o + 3], x3, y3);
            let winding2 = winding(x3, y3, poly[0], poly[1], poly[2], poly[3]);
            if winding1 == last_winding && winding2 == last_winding {
                poly.push(x3);
                poly.push(y3);
                polygons_indices[slot].push(t3);
                merged = true;
            }
        }

        if !merged {
            let slot = active;
            active += 1;
            if slot >= polygons.len() {
                polygons.push(Vec::with_capacity(8));
                polygons_indices.push(Vec::with_capacity(4));
            }
            let poly = &mut polygons[slot];
            poly.clear();
            poly.extend_from_slice(&[x1, y1, x2, y2, x3, y3]);
            let idxs = &mut polygons_indices[slot];
            idxs.clear();
            idxs.extend_from_slice(&[t1, t2, t3]);
            last_winding = winding(x1, y1, x2, y2, x3, y3);
            fan_base_index = Some(t1);
            cur_slot = Some(slot);
        }
    }

    let n = active;
    for i in 0..n {
        if polygons_indices[i].is_empty() {
            continue;
        }

        let first_index = polygons_indices[i][0];
        let mut last_index = *polygons_indices[i].last().unwrap();

        let poly_len = polygons[i].len();
        let o = poly_len - 4;
        let mut prev_prev_x = polygons[i][o];
        let mut prev_prev_y = polygons[i][o + 1];
        let mut prev_x = polygons[i][o + 2];
        let mut prev_y = polygons[i][o + 3];
        let first_x = polygons[i][0];
        let first_y = polygons[i][1];
        let second_x = polygons[i][2];
        let second_y = polygons[i][3];
        let winding0 = winding(prev_prev_x, prev_prev_y, prev_x, prev_y, first_x, first_y);

        let mut ii = 0usize;
        while ii < n {
            if ii == i || polygons_indices[ii].len() != 3 {
                ii += 1;
                continue;
            }

            let other_first_index = polygons_indices[ii][0];
            let other_second_index = polygons_indices[ii][1];
            let other_last_index = polygons_indices[ii][2];
            if other_first_index != first_index || other_second_index != last_index {
                ii += 1;
                continue;
            }

            let other_len = polygons[ii].len();
            let x3 = polygons[ii][other_len - 2];
            let y3 = polygons[ii][other_len - 1];

            let winding1 = winding(prev_prev_x, prev_prev_y, prev_x, prev_y, x3, y3);
            let winding2 = winding(x3, y3, first_x, first_y, second_x, second_y);
            if winding1 == winding0 && winding2 == winding0 {
                polygons[ii].clear();
                polygons_indices[ii].clear();
                polygons[i].push(x3);
                polygons[i].push(y3);
                polygons_indices[i].push(other_last_index);

                prev_prev_x = prev_x;
                prev_prev_y = prev_y;
                prev_x = x3;
                prev_y = y3;
                last_index = other_last_index;
                ii = 0;
                continue;
            }

            ii += 1;
        }
    }

    n
}

#[inline]
fn positive_area(p1x: f32, p1y: f32, p2x: f32, p2y: f32, p3x: f32, p3y: f32) -> bool {
    p1x * (p3y - p2y) + p2x * (p1y - p3y) + p3x * (p2y - p1y) >= 0.0
}

fn is_concave_at(index: usize, vertex_count: usize, vertices: &[f32], indices: &[usize]) -> bool {
    let previous = indices[(vertex_count + index - 1) % vertex_count] * 2;
    let current = indices[index] * 2;
    let next = indices[(index + 1) % vertex_count] * 2;
    !positive_area(
        vertices[previous],
        vertices[previous + 1],
        vertices[current],
        vertices[current + 1],
        vertices[next],
        vertices[next + 1],
    )
}

#[inline]
fn winding(p1x: f32, p1y: f32, p2x: f32, p2y: f32, p3x: f32, p3y: f32) -> i32 {
    let px = p2x - p1x;
    let py = p2y - p1y;
    if p3x * py - p3y * px + px * p1y - p1x * py >= 0.0 {
        1
    } else {
        -1
    }
}

/// Reusable Spine 4.3 Sutherland-Hodgman polygon clipper aligned with `spine-cpp@75a8048c`
/// (`#3206`, `#3209`, `a1f7e8d9c`, `31e3df470`) with `u32` output indices and zero steady-state
/// heap allocations.
#[derive(Clone, Debug, Default)]
pub struct SkeletonClipper {
    triangulator: Triangulator,
    /// Pool of reusable clipping polygons (we track active count to avoid freeing inner `Vec`s).
    clipping_polygons: Vec<Vec<f32>>,
    clip_base: Vec<f32>,
    clipping: bool,
    active_polygons: usize,
    inverse: bool,
    inverse_vertices: Vec<f32>,
    clip_output: Vec<f32>,
    scratch: Vec<f32>,
    clipped_vertices: Vec<f32>,
    clipped_uvs: Vec<f32>,
    clipped_triangles: Vec<u32>,
}

impl SkeletonClipper {
    /// Creates an inactive clipper with reusable scratch buffers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts clipping against `polygon_vertices` (flat `[x0, y0, x1, y1, ...]`).
    ///
    /// Returns `true` if clipping became active. No-ops and returns `false` if already clipping
    /// or the input has fewer than 3 coordinate pairs. A valid input polygon that collapses to
    /// zero area still activates clipping with zero polygons (clipping away all geometry under
    /// normal clipping, or keeping all geometry under inverse clipping) until [`Self::clip_end`].
    pub fn clip_start(
        &mut self,
        polygon_vertices: &[f32],
        convex_flag: bool,
        inverse: bool,
    ) -> bool {
        if self.clipping {
            return false;
        }
        if polygon_vertices.len() < 6 || !polygon_vertices.len().is_multiple_of(2) {
            return false;
        }

        self.clip_base.clear();
        self.clip_base.extend_from_slice(polygon_vertices);

        let convex = make_clockwise(&mut self.clip_base);
        self.inverse = inverse;

        if convex || convex_flag || inverse {
            if !convex {
                make_convex(&mut self.clip_base, &mut self.clip_output);
            }
            if self.clip_base.len() < 6 {
                self.clipping = true;
                self.active_polygons = 0;
                return true;
            }
            if self.clipping_polygons.is_empty() {
                self.clipping_polygons.push(Vec::new());
            }
            let poly0 = &mut self.clipping_polygons[0];
            poly0.clear();
            poly0.extend_from_slice(&self.clip_base);
            let x0 = poly0[0];
            let y0 = poly0[1];
            poly0.push(x0);
            poly0.push(y0);
            self.clipping = true;
            self.active_polygons = 1;
            return true;
        }

        // Non-convex polygon: triangulate and decompose into pooled convex clockwise polygons
        // with zero steady-state heap allocations.
        self.active_polygons = self
            .triangulator
            .triangulate_and_decompose_into(&self.clip_base, &mut self.clipping_polygons);
        self.clipping = true;
        true
    }

    /// Stops clipping and releases the active mask for reuse.
    pub fn clip_end(&mut self) {
        self.clipping = false;
        self.active_polygons = 0;
        self.inverse = false;
        self.inverse_vertices.clear();
        self.clip_output.clear();
        self.scratch.clear();
    }

    /// Returns whether a clipping mask is active.
    pub fn is_clipping(&self) -> bool {
        self.clipping
    }

    /// Returns interleaved `[x, y]` pairs from the last clipping operation.
    pub fn clipped_vertices(&self) -> &[f32] {
        &self.clipped_vertices
    }

    /// Returns interpolated `[u, v]` pairs from the last UV-aware clipping operation.
    pub fn clipped_uvs(&self) -> &[f32] {
        &self.clipped_uvs
    }

    /// Returns triangle index triples addressing [`Self::clipped_vertices`].
    pub fn clipped_triangles(&self) -> &[u32] {
        &self.clipped_triangles
    }

    /// Clips triangles with UVs into internal reusable buffers.
    ///
    /// Returns `true` if any triangle was clipped (including being completely clipped away) or
    /// inverse clipping is active, matching upstream `SkeletonClipping::clipTriangles`.
    /// `vertices` uses `stride` floats per vertex (`>= 2`), while `uvs` always uses 2 floats per
    /// vertex (`vertex * 2`), matching upstream `uvs[t << 1]`.
    pub fn clip_triangles(
        &mut self,
        vertices: &[f32],
        triangles: &[u32],
        uvs: &[f32],
        stride: usize,
    ) -> bool {
        self.clipped_vertices.clear();
        self.clipped_uvs.clear();
        self.clipped_triangles.clear();

        if !self.clipping || stride < 2 {
            return false;
        }

        let mut index: u32 = 0;
        let (tri_chunks, _) = triangles.as_chunks::<3>();

        if self.active_polygons == 0 {
            if !self.inverse {
                // Degenerate normal clip mask has zero area: clip away all geometry.
                return true;
            }
            // Degenerate inverse clip mask removes zero area: preserve all valid triangles.
            for &[t0, t1, t2] in tri_chunks {
                let (Some((x1, y1, u1, v1)), Some((x2, y2, u2, v2)), Some((x3, y3, u3, v3))) = (
                    read_vertex_checked(vertices, uvs, t0, stride),
                    read_vertex_checked(vertices, uvs, t1, stride),
                    read_vertex_checked(vertices, uvs, t2, stride),
                ) else {
                    continue;
                };
                self.clipped_vertices
                    .extend_from_slice(&[x1, y1, x2, y2, x3, y3]);
                self.clipped_uvs
                    .extend_from_slice(&[u1, v1, u2, v2, u3, v3]);
                self.clipped_triangles.push(index);
                self.clipped_triangles.push(index + 1);
                self.clipped_triangles.push(index + 2);
                index += 3;
            }
            return true;
        }

        if self.inverse {
            for &[t0, t1, t2] in tri_chunks {
                let (Some((x1, y1, u1, v1)), Some((x2, y2, u2, v2)), Some((x3, y3, u3, v3))) = (
                    read_vertex_checked(vertices, uvs, t0, stride),
                    read_vertex_checked(vertices, uvs, t1, stride),
                    read_vertex_checked(vertices, uvs, t2, stride),
                ) else {
                    continue;
                };

                let d0 = y2 - y3;
                let d1 = x3 - x2;
                let d2 = x1 - x3;
                let d4 = y3 - y1;
                let denom = d0 * d2 - d1 * d4;
                if !denom.is_finite() || denom.abs() <= 1e-12 {
                    continue;
                }
                let d = 1.0 / denom;

                clip_inverse(
                    &mut self.inverse_vertices,
                    &mut self.clip_output,
                    &mut self.scratch,
                    x1,
                    y1,
                    x2,
                    y2,
                    x3,
                    y3,
                    &self.clipping_polygons[0],
                );
                if self.inverse_vertices.is_empty() {
                    continue;
                }

                let mut offset = 0usize;
                while offset < self.inverse_vertices.len() {
                    let polygon_size = self.inverse_vertices[offset] as usize;
                    offset += 1;
                    let vertex_count = polygon_size / 2;

                    let s = self.clipped_vertices.len();
                    self.clipped_vertices.resize(s + polygon_size, 0.0);
                    self.clipped_uvs.resize(s + polygon_size, 0.0);

                    let fragment = &self.inverse_vertices[offset..offset + polygon_size];
                    let (frag_pts, _) = fragment.as_chunks::<2>();
                    for (ii, &[x, y]) in frag_pts.iter().enumerate() {
                        let write = s + ii * 2;
                        self.clipped_vertices[write] = x;
                        self.clipped_vertices[write + 1] = y;

                        let c0 = x - x3;
                        let c1 = y - y3;
                        let a = (d0 * c0 + d1 * c1) * d;
                        let b = (d4 * c0 + d2 * c1) * d;
                        let c = 1.0 - a - b;
                        self.clipped_uvs[write] = u1 * a + u2 * b + u3 * c;
                        self.clipped_uvs[write + 1] = v1 * a + v2 * b + v3 * c;
                    }

                    let tris_needed = 3 * vertex_count.saturating_sub(2);
                    self.clipped_triangles.reserve(tris_needed);
                    for ii in 1..vertex_count.saturating_sub(1) {
                        self.clipped_triangles.push(index);
                        self.clipped_triangles.push(index + ii as u32);
                        self.clipped_triangles.push(index + ii as u32 + 1);
                    }
                    index += vertex_count as u32;
                    offset += polygon_size;
                }
            }
            return true;
        }

        let mut any_clipped = false;
        let polygons_count = self.active_polygons;
        'outer: for &[t0, t1, t2] in tri_chunks {
            let (Some((x1, y1, u1, v1)), Some((x2, y2, u2, v2)), Some((x3, y3, u3, v3))) = (
                read_vertex_checked(vertices, uvs, t0, stride),
                read_vertex_checked(vertices, uvs, t1, stride),
                read_vertex_checked(vertices, uvs, t2, stride),
            ) else {
                continue;
            };
            let (mut d0, mut d1, mut d2, mut d4, mut d) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);

            for p in 0..polygons_count {
                let s = self.clipped_vertices.len();
                let was_clipped = clip_triangle(
                    &mut self.clip_output,
                    &mut self.scratch,
                    x1,
                    y1,
                    x2,
                    y2,
                    x3,
                    y3,
                    &self.clipping_polygons[p],
                );

                if was_clipped {
                    any_clipped = true;
                    if self.clip_output.is_empty() {
                        continue;
                    }

                    if d == 0.0 {
                        d0 = y2 - y3;
                        d1 = x3 - x2;
                        d2 = x1 - x3;
                        d4 = y3 - y1;
                        let denom = d0 * d2 - d1 * d4;
                        if !denom.is_finite() || denom.abs() <= 1e-12 {
                            continue 'outer;
                        }
                        d = 1.0 / denom;
                    }

                    let clip_output_count = self.clip_output.len() / 2;
                    self.clipped_vertices.resize(s + clip_output_count * 2, 0.0);
                    self.clipped_uvs.resize(s + clip_output_count * 2, 0.0);

                    let mut write = s;
                    let (out_pts, _) = self.clip_output.as_chunks::<2>();
                    for &[x, y] in out_pts {
                        self.clipped_vertices[write] = x;
                        self.clipped_vertices[write + 1] = y;

                        let c0 = x - x3;
                        let c1 = y - y3;
                        let a = (d0 * c0 + d1 * c1) * d;
                        let b = (d4 * c0 + d2 * c1) * d;
                        let c = 1.0 - a - b;
                        self.clipped_uvs[write] = u1 * a + u2 * b + u3 * c;
                        self.clipped_uvs[write + 1] = v1 * a + v2 * b + v3 * c;
                        write += 2;
                    }

                    let clip_output_count_minus1 = clip_output_count - 1;
                    self.clipped_triangles
                        .reserve(3 * clip_output_count_minus1.saturating_sub(1));
                    for ii in 1..clip_output_count_minus1 {
                        self.clipped_triangles.push(index);
                        self.clipped_triangles.push(index + ii as u32);
                        self.clipped_triangles.push(index + ii as u32 + 1);
                    }
                    index += clip_output_count as u32;
                } else {
                    self.clipped_vertices.resize(s + 6, 0.0);
                    self.clipped_uvs.resize(s + 6, 0.0);

                    self.clipped_vertices[s] = x1;
                    self.clipped_vertices[s + 1] = y1;
                    self.clipped_vertices[s + 2] = x2;
                    self.clipped_vertices[s + 3] = y2;
                    self.clipped_vertices[s + 4] = x3;
                    self.clipped_vertices[s + 5] = y3;

                    self.clipped_uvs[s] = u1;
                    self.clipped_uvs[s + 1] = v1;
                    self.clipped_uvs[s + 2] = u2;
                    self.clipped_uvs[s + 3] = v2;
                    self.clipped_uvs[s + 4] = u3;
                    self.clipped_uvs[s + 5] = v3;

                    self.clipped_triangles.push(index);
                    self.clipped_triangles.push(index + 1);
                    self.clipped_triangles.push(index + 2);
                    index += 3;
                    continue 'outer;
                }
            }
        }

        any_clipped
    }

    /// Clips triangles without UVs (used for bounds computation) into `clipped_vertices()`.
    pub fn clip_triangles_positions(&mut self, vertices: &[f32], triangles: &[u32]) -> bool {
        self.clipped_vertices.clear();
        self.clipped_triangles.clear();

        if !self.clipping {
            return false;
        }

        let mut index: u32 = 0;
        let (tri_chunks, _) = triangles.as_chunks::<3>();

        if self.active_polygons == 0 {
            if !self.inverse {
                return true;
            }
            for &[t0, t1, t2] in tri_chunks {
                let (Some((x1, y1)), Some((x2, y2)), Some((x3, y3))) = (
                    read_pos_checked(vertices, t0),
                    read_pos_checked(vertices, t1),
                    read_pos_checked(vertices, t2),
                ) else {
                    continue;
                };
                self.clipped_vertices
                    .extend_from_slice(&[x1, y1, x2, y2, x3, y3]);
                self.clipped_triangles.push(index);
                self.clipped_triangles.push(index + 1);
                self.clipped_triangles.push(index + 2);
                index += 3;
            }
            return true;
        }

        if self.inverse {
            for &[t0, t1, t2] in tri_chunks {
                let (Some((x1, y1)), Some((x2, y2)), Some((x3, y3))) = (
                    read_pos_checked(vertices, t0),
                    read_pos_checked(vertices, t1),
                    read_pos_checked(vertices, t2),
                ) else {
                    continue;
                };

                clip_inverse(
                    &mut self.inverse_vertices,
                    &mut self.clip_output,
                    &mut self.scratch,
                    x1,
                    y1,
                    x2,
                    y2,
                    x3,
                    y3,
                    &self.clipping_polygons[0],
                );
                let mut offset = 0usize;
                while offset < self.inverse_vertices.len() {
                    let polygon_size = self.inverse_vertices[offset] as usize;
                    offset += 1;
                    let vertex_count = polygon_size / 2;
                    self.clipped_vertices
                        .extend_from_slice(&self.inverse_vertices[offset..offset + polygon_size]);
                    for ii in 1..vertex_count.saturating_sub(1) {
                        self.clipped_triangles.push(index);
                        self.clipped_triangles.push(index + ii as u32);
                        self.clipped_triangles.push(index + ii as u32 + 1);
                    }
                    index += vertex_count as u32;
                    offset += polygon_size;
                }
            }
            return true;
        }

        let mut any_clipped = false;
        let polygons_count = self.active_polygons;
        'outer: for &[t0, t1, t2] in tri_chunks {
            let (Some((x1, y1)), Some((x2, y2)), Some((x3, y3))) = (
                read_pos_checked(vertices, t0),
                read_pos_checked(vertices, t1),
                read_pos_checked(vertices, t2),
            ) else {
                continue;
            };

            for p in 0..polygons_count {
                let was_clipped = clip_triangle(
                    &mut self.clip_output,
                    &mut self.scratch,
                    x1,
                    y1,
                    x2,
                    y2,
                    x3,
                    y3,
                    &self.clipping_polygons[p],
                );
                if was_clipped {
                    any_clipped = true;
                    if self.clip_output.is_empty() {
                        continue;
                    }
                    let count = self.clip_output.len() / 2;
                    self.clipped_vertices.extend_from_slice(&self.clip_output);
                    for ii in 1..count.saturating_sub(1) {
                        self.clipped_triangles.push(index);
                        self.clipped_triangles.push(index + ii as u32);
                        self.clipped_triangles.push(index + ii as u32 + 1);
                    }
                    index += count as u32;
                } else {
                    self.clipped_vertices
                        .extend_from_slice(&[x1, y1, x2, y2, x3, y3]);
                    self.clipped_triangles.push(index);
                    self.clipped_triangles.push(index + 1);
                    self.clipped_triangles.push(index + 2);
                    index += 3;
                    continue 'outer;
                }
            }
        }
        any_clipped
    }
}

#[inline]
fn read_vertex_checked(
    vertices: &[f32],
    uvs: &[f32],
    vertex: u32,
    stride: usize,
) -> Option<(f32, f32, f32, f32)> {
    let v_off = (vertex as usize).checked_mul(stride)?;
    let uv_off = (vertex as usize).checked_mul(2)?;
    let x = *vertices.get(v_off)?;
    let y = *vertices.get(v_off.checked_add(1)?)?;
    let u = *uvs.get(uv_off)?;
    let v = *uvs.get(uv_off.checked_add(1)?)?;
    Some((x, y, u, v))
}

#[inline]
fn read_pos_checked(vertices: &[f32], vertex: u32) -> Option<(f32, f32)> {
    let p = (vertex as usize).checked_mul(2)?;
    Some((*vertices.get(p)?, *vertices.get(p.checked_add(1)?)?))
}

/// Ensures `polygon` is wound clockwise and returns whether it is convex (including `#3206`
/// direction-flip guard `flips <= 2` so folded/self-overlapping polygons are not misclassified).
pub(crate) fn make_clockwise(polygon: &mut [f32]) -> bool {
    let n = polygon.len();
    if n < 6 {
        return false;
    }

    let mut flips = 0i32;
    let mut no_cw = true;
    let mut no_ccw = true;
    let mut x = polygon[n - 2];
    let mut y = polygon[n - 1];
    let mut dx = x - polygon[n - 4];
    let mut dy = y - polygon[n - 3];
    let mut dir = if dx != 0.0 { dx } else { dy };
    let mut area = 0.0f32;

    let mut i = 0usize;
    while i < n {
        let nx = polygon[i];
        let ny = polygon[i + 1];
        let ndx = nx - x;
        let ndy = ny - y;
        let ndir = if ndx != 0.0 { ndx } else { ndy };
        area += x * ny - nx * y;
        let cross = dx * ndy - dy * ndx;
        no_ccw &= cross <= 0.0;
        no_cw &= cross >= 0.0;
        if dir * ndir <= 0.0 {
            flips += 1;
        }
        x = nx;
        y = ny;
        dx = ndx;
        dy = ndy;
        dir = ndir;
        i += 2;
    }

    if area >= 0.0 {
        let last_x = n - 2;
        let half = n >> 1;
        let mut i = 0usize;
        while i < half {
            let other = last_x - i;
            polygon.swap(i, other);
            polygon.swap(i + 1, other + 1);
            i += 2;
        }
        no_cw && flips <= 2
    } else {
        no_ccw && flips <= 2
    }
}

/// Replaces `polygon` with its clockwise convex hull using Andrew's monotone chain (`n * 2`
/// capacity matching upstream `SkeletonClipping::makeConvex`).
pub(crate) fn make_convex(polygon: &mut Vec<f32>, sorted: &mut Vec<f32>) {
    let n = polygon.len();
    if n < 6 {
        return;
    }

    sorted.clear();
    sorted.extend_from_slice(polygon);
    let mut i = 2usize;
    while i < n {
        let x = sorted[i];
        let y = sorted[i + 1];
        let mut p = i as isize - 2;
        while p >= 0 {
            let pi = p as usize;
            if sorted[pi] < x || (sorted[pi] == x && sorted[pi + 1] <= y) {
                break;
            }
            sorted[pi + 2] = sorted[pi];
            sorted[pi + 3] = sorted[pi + 1];
            p -= 2;
        }
        let target = (p + 2) as usize;
        sorted[target] = x;
        sorted[target + 1] = y;
        i += 2;
    }

    polygon.resize(n * 2, 0.0);
    polygon[0] = sorted[0];
    polygon[1] = sorted[1];
    polygon[2] = sorted[2];
    polygon[3] = sorted[3];

    let mut s = 4usize;
    let mut i = 4usize;
    while i < n {
        let x = sorted[i];
        let y = sorted[i + 1];
        while (polygon[s - 2] - polygon[s - 4]) * (y - polygon[s - 3])
            - (polygon[s - 1] - polygon[s - 3]) * (x - polygon[s - 4])
            >= 0.0
        {
            s -= 2;
            if s == 2 {
                break;
            }
        }
        polygon[s] = x;
        polygon[s + 1] = y;
        s += 2;
        i += 2;
    }

    polygon[s] = sorted[n - 4];
    polygon[s + 1] = sorted[n - 3];
    let t = s;
    s += 2;

    let mut i = n as isize - 6;
    while i >= 0 {
        let x = sorted[i as usize];
        let y = sorted[i as usize + 1];
        while (polygon[s - 2] - polygon[s - 4]) * (y - polygon[s - 3])
            - (polygon[s - 1] - polygon[s - 3]) * (x - polygon[s - 4])
            >= 0.0
        {
            s -= 2;
            if s == t {
                break;
            }
        }
        polygon[s] = x;
        polygon[s + 1] = y;
        s += 2;
        i -= 2;
    }

    polygon.truncate(s.saturating_sub(2));
}

#[allow(clippy::too_many_arguments)]
fn clip_triangle(
    out: &mut Vec<f32>,
    scratch: &mut Vec<f32>,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    x3: f32,
    y3: f32,
    clipping_area: &[f32],
) -> bool {
    let mut clipped = false;
    let mut input_is_original_output = clipping_area.len() % 4 >= 2;
    let mut output_is_original_output = !input_is_original_output;
    let (mut input, mut output): (&mut Vec<f32>, &mut Vec<f32>) = if input_is_original_output {
        (out, scratch)
    } else {
        (scratch, out)
    };

    input.clear();
    input.extend_from_slice(&[x1, y1, x2, y2, x3, y3, x1, y1]);
    output.clear();

    let last = clipping_area.len() - 4;
    let mut i = 0usize;
    loop {
        let edge_x = clipping_area[i];
        let edge_y = clipping_area[i + 1];
        let ex = edge_x - clipping_area[i + 2];
        let ey = edge_y - clipping_area[i + 3];
        let output_start = output.len();

        let mut vx1 = input[0];
        let mut vy1 = input[1];
        let mut s1 = ey * (edge_x - vx1) - ex * (edge_y - vy1);
        let mut ii = 2usize;
        let nn = input.len() - 2;
        while ii <= nn {
            let vx2 = input[ii];
            let vy2 = input[ii + 1];
            let s2 = ey * (edge_x - vx2) - ex * (edge_y - vy2);

            if s1 > 0.0 {
                if s2 > 0.0 {
                    output.push(vx2);
                    output.push(vy2);
                } else {
                    let ix = vx2 - vx1;
                    let iy = vy2 - vy1;
                    let t = s1 / (ix * ey - iy * ex);
                    if (0.0..=1.0).contains(&t) {
                        output.push(vx1 + ix * t);
                        output.push(vy1 + iy * t);
                        clipped = true;
                    } else {
                        output.push(vx2);
                        output.push(vy2);
                    }
                }
            } else if s2 > 0.0 {
                let ix = vx2 - vx1;
                let iy = vy2 - vy1;
                let t = s1 / (ix * ey - iy * ex);
                if (0.0..=1.0).contains(&t) {
                    output.push(vx1 + ix * t);
                    output.push(vy1 + iy * t);
                    output.push(vx2);
                    output.push(vy2);
                    clipped = true;
                } else {
                    output.push(vx2);
                    output.push(vy2);
                }
            } else {
                clipped = true;
            }

            vx1 = vx2;
            vy1 = vy2;
            s1 = s2;
            ii += 2;
        }

        if output_start == output.len() {
            if output_is_original_output {
                output.clear();
            } else {
                input.clear();
            }
            return true;
        }

        output.push(output[0]);
        output.push(output[1]);

        if i == last {
            break;
        }

        std::mem::swap(&mut input, &mut output);
        std::mem::swap(
            &mut input_is_original_output,
            &mut output_is_original_output,
        );
        output.clear();
        i += 2;
    }

    let output_len = output.len().saturating_sub(2);
    if output_is_original_output {
        output.truncate(output_len);
    } else {
        input.clear();
        input.extend_from_slice(&output[..output_len]);
    }

    clipped
}

#[allow(clippy::too_many_arguments)]
fn clip_inverse(
    inverse_vertices: &mut Vec<f32>,
    clip_output: &mut Vec<f32>,
    scratch: &mut Vec<f32>,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    x3: f32,
    y3: f32,
    polygon: &[f32],
) {
    inverse_vertices.clear();
    if polygon.len() < 4 {
        return;
    }
    let reserve_needed = polygon.len() * 3;
    if inverse_vertices.capacity() < reserve_needed {
        inverse_vertices.reserve(reserve_needed - inverse_vertices.capacity());
    }

    let (mut input, mut output): (&mut Vec<f32>, &mut Vec<f32>) = if polygon.len() % 4 >= 2 {
        (clip_output, scratch)
    } else {
        (scratch, clip_output)
    };

    input.clear();
    input.extend_from_slice(&[x1, y1, x2, y2, x3, y3, x1, y1]);
    output.clear();

    let last = polygon.len() - 4;
    let mut i = 0usize;
    loop {
        let edge_x = polygon[i];
        let edge_y = polygon[i + 1];
        let ex = edge_x - polygon[i + 2];
        let ey = edge_y - polygon[i + 3];
        let output_start = output.len();
        let fragment_start = inverse_vertices.len();
        inverse_vertices.push(0.0);

        let mut vx1 = input[0];
        let mut vy1 = input[1];
        let mut s1 = ey * (edge_x - vx1) - ex * (edge_y - vy1);
        let mut ii = 2usize;
        let nn = input.len() - 2;
        while ii <= nn {
            let vx2 = input[ii];
            let vy2 = input[ii + 1];
            let s2 = ey * (edge_x - vx2) - ex * (edge_y - vy2);

            if s1 > 0.0 {
                if s2 > 0.0 {
                    output.push(vx2);
                    output.push(vy2);
                } else {
                    let ix = vx2 - vx1;
                    let iy = vy2 - vy1;
                    let t = s1 / (ix * ey - iy * ex);
                    if (0.0..=1.0).contains(&t) {
                        let cx = vx1 + ix * t;
                        let cy = vy1 + iy * t;
                        output.push(cx);
                        output.push(cy);
                        inverse_vertices.push(cx);
                        inverse_vertices.push(cy);
                        inverse_vertices.push(vx2);
                        inverse_vertices.push(vy2);
                    } else {
                        output.push(vx2);
                        output.push(vy2);
                    }
                }
            } else if s2 > 0.0 {
                let ix = vx2 - vx1;
                let iy = vy2 - vy1;
                let t = s1 / (ix * ey - iy * ex);
                if (0.0..=1.0).contains(&t) {
                    let cx = vx1 + ix * t;
                    let cy = vy1 + iy * t;
                    inverse_vertices.push(cx);
                    inverse_vertices.push(cy);
                    output.push(cx);
                    output.push(cy);
                    output.push(vx2);
                    output.push(vy2);
                } else {
                    output.push(vx2);
                    output.push(vy2);
                }
            } else {
                inverse_vertices.push(vx2);
                inverse_vertices.push(vy2);
            }

            vx1 = vx2;
            vy1 = vy2;
            s1 = s2;
            ii += 2;
        }

        let fragment_size = inverse_vertices.len() - fragment_start - 1;
        if fragment_size >= 6 {
            inverse_vertices[fragment_start] = fragment_size as f32;
        } else {
            inverse_vertices.truncate(fragment_start);
        }

        if output_start == output.len() {
            break;
        }

        output.push(output[0]);
        output.push(output[1]);

        if i == last {
            break;
        }

        std::mem::swap(&mut input, &mut output);
        output.clear();
        i += 2;
    }
}

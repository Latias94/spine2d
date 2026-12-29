use crate::runtime::compute_attachment_world_vertices;
use crate::{AttachmentData, BoundingBoxAttachmentData, Skeleton, SkeletonDataId};

/// Hit-testing and AABB queries over a [`Skeleton`]'s active [`BoundingBoxAttachmentData`]s.
///
/// Matches upstream `spine::SkeletonBounds`: collects world polygons in raw slot order (using the
/// applied slot pose) and reuses polygon storage across frames for zero steady-state allocations.
#[derive(Clone, Debug, Default)]
pub struct SkeletonBounds {
    data_id: Option<SkeletonDataId>,
    slot_indices: Vec<usize>,
    attachment_ids: Vec<u32>,
    polygons: Vec<Vec<f32>>,
    active_count: usize,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl SkeletonBounds {
    /// Creates an empty cache for subsequent [`Self::update`] calls.
    pub fn new() -> Self {
        Self::default()
    }

    /// Recomputes world-space bounding-box polygons for `skeleton` in raw slot order.
    ///
    /// When `update_aabb` is `true`, updates [`Self::min_x`], [`Self::min_y`], [`Self::max_x`],
    /// and [`Self::max_y`] for fast AABB rejection before exact polygon tests.
    pub fn update(&mut self, skeleton: &Skeleton, update_aabb: bool) {
        self.data_id = Some(skeleton.data().id());
        self.slot_indices.clear();
        self.attachment_ids.clear();
        self.active_count = 0;

        for (slot_index, slot) in skeleton.slots().iter().enumerate() {
            let Some(bone) = skeleton.bones().get(slot.bone_index()) else {
                continue;
            };
            if !bone.is_active() {
                continue;
            }
            let Some(AttachmentData::BoundingBox(bb)) = slot.applied_attachment() else {
                continue;
            };

            let len = bb.vertices().world_vertices_len();
            if self.active_count == self.polygons.len() {
                self.polygons.push(Vec::new());
            }
            let poly = &mut self.polygons[self.active_count];
            poly.resize(len, 0.0);
            compute_attachment_world_vertices(
                skeleton,
                slot_index,
                bb.vertices(),
                0,
                len,
                poly,
                0,
                2,
            );
            self.slot_indices.push(slot_index);
            self.attachment_ids.push(bb.attachment_id);
            self.active_count += 1;
        }

        if update_aabb {
            self.aabb_compute();
        } else {
            self.min_x = f32::NEG_INFINITY;
            self.min_y = f32::NEG_INFINITY;
            self.max_x = f32::INFINITY;
            self.max_y = f32::INFINITY;
        }
    }

    fn aabb_compute(&mut self) {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for poly in &self.polygons[..self.active_count] {
            let (pts, _) = poly.as_chunks::<2>();
            for &[x, y] in pts {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }

        self.min_x = min_x;
        self.min_y = min_y;
        self.max_x = max_x;
        self.max_y = max_y;
    }

    /// Returns the cached minimum world X coordinate.
    pub fn min_x(&self) -> f32 {
        self.min_x
    }

    /// Returns the cached minimum world Y coordinate.
    pub fn min_y(&self) -> f32 {
        self.min_y
    }

    /// Returns the cached maximum world X coordinate.
    pub fn max_x(&self) -> f32 {
        self.max_x
    }

    /// Returns the cached maximum world Y coordinate.
    pub fn max_y(&self) -> f32 {
        self.max_y
    }

    /// Returns `max_x - min_x` in world units. Use [`Self::aabb`] to check for finite bounds.
    pub fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    /// Returns `max_y - min_y` in world units. Use [`Self::aabb`] to check for finite bounds.
    pub fn height(&self) -> f32 {
        self.max_y - self.min_y
    }

    /// Returns `(min_x, min_y, width, height)` in world units when a finite AABB was computed.
    pub fn aabb(&self) -> Option<(f32, f32, f32, f32)> {
        if self.active_count == 0 {
            return None;
        }
        let width = self.width();
        let height = self.height();
        if ![self.min_x, self.min_y, width, height]
            .into_iter()
            .all(f32::is_finite)
        {
            return None;
        }
        Some((self.min_x, self.min_y, width, height))
    }

    /// Returns the skeleton slot index for each entry in [`Self::polygons`].
    pub fn slot_indices(&self) -> &[usize] {
        &self.slot_indices
    }

    /// Returns active bounding polygons as interleaved `[x, y]` coordinates in world space.
    pub fn polygons(&self) -> &[Vec<f32>] {
        &self.polygons[..self.active_count]
    }

    /// Returns `true` if `(x, y)` lies inside the cached AABB.
    pub fn aabb_contains_point(&self, x: f32, y: f32) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }

    /// Returns `true` if the segment `(x1, y1) -> (x2, y2)` intersects the cached AABB.
    pub fn aabb_intersects_segment(&self, x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
        if self.min_x > self.max_x || self.min_y > self.max_y {
            return false;
        }
        let mut t0 = 0.0f32;
        let mut t1 = 1.0f32;
        let dx = x2 - x1;
        let dy = y2 - y1;
        for (p, q) in [
            (-dx, x1 - self.min_x),
            (dx, self.max_x - x1),
            (-dy, y1 - self.min_y),
            (dy, self.max_y - y1),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    return false;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    if r > t1 {
                        return false;
                    }
                    if r > t0 {
                        t0 = r;
                    }
                } else {
                    if r < t0 {
                        return false;
                    }
                    if r < t1 {
                        t1 = r;
                    }
                }
            }
        }
        t0 <= t1
    }

    /// Returns `true` if this AABB overlaps `other`'s AABB.
    pub fn aabb_intersects_skeleton(&self, other: &Self) -> bool {
        self.min_x < other.max_x
            && self.max_x > other.min_x
            && self.min_y < other.max_y
            && self.max_y > other.min_y
    }

    /// Returns the first bounding-box slot index containing `(x, y)`.
    pub fn contains_point_slot(&self, x: f32, y: f32) -> Option<usize> {
        for (i, poly) in self.polygons[..self.active_count].iter().enumerate() {
            if polygon_contains_point(poly, x, y) {
                return Some(self.slot_indices[i]);
            }
        }
        None
    }

    /// Returns the first [`BoundingBoxAttachmentData`] containing `(x, y)`.
    pub fn contains_point<'a>(
        &self,
        skeleton: &'a Skeleton,
        x: f32,
        y: f32,
    ) -> Option<&'a BoundingBoxAttachmentData> {
        if self.data_id != Some(skeleton.data().id()) {
            return None;
        }
        for (i, poly) in self.polygons[..self.active_count].iter().enumerate() {
            if polygon_contains_point(poly, x, y) {
                let slot_idx = self.slot_indices[i];
                let cached_id = self.attachment_ids[i];
                return match skeleton.slots().get(slot_idx)?.applied_attachment()? {
                    AttachmentData::BoundingBox(bb) if bb.attachment_id == cached_id => Some(bb),
                    _ => None,
                };
            }
        }
        None
    }

    /// Returns the first bounding-box slot index intersected by segment `(x1, y1) -> (x2, y2)`.
    pub fn intersects_segment_slot(&self, x1: f32, y1: f32, x2: f32, y2: f32) -> Option<usize> {
        for (i, poly) in self.polygons[..self.active_count].iter().enumerate() {
            if polygon_intersects_segment(poly, x1, y1, x2, y2) {
                return Some(self.slot_indices[i]);
            }
        }
        None
    }

    /// Returns the first [`BoundingBoxAttachmentData`] intersected by `(x1, y1) -> (x2, y2)`.
    pub fn intersects_segment<'a>(
        &self,
        skeleton: &'a Skeleton,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> Option<&'a BoundingBoxAttachmentData> {
        if self.data_id != Some(skeleton.data().id()) {
            return None;
        }
        for (i, poly) in self.polygons[..self.active_count].iter().enumerate() {
            if polygon_intersects_segment(poly, x1, y1, x2, y2) {
                let slot_idx = self.slot_indices[i];
                let cached_id = self.attachment_ids[i];
                return match skeleton.slots().get(slot_idx)?.applied_attachment()? {
                    AttachmentData::BoundingBox(bb) if bb.attachment_id == cached_id => Some(bb),
                    _ => None,
                };
            }
        }
        None
    }
}

/// Tests a point against a closed polygon of interleaved `[x, y]` coordinate pairs.
pub fn polygon_contains_point(polygon: &[f32], x: f32, y: f32) -> bool {
    let nn = polygon.len() & !1;
    if nn < 6 {
        return false;
    }
    let mut prev_index = nn - 2;
    let mut inside = false;
    let mut ii = 0usize;
    while ii < nn {
        let vertex_y = polygon[ii + 1];
        let prev_y = polygon[prev_index + 1];
        if (vertex_y < y && prev_y >= y) || (prev_y < y && vertex_y >= y) {
            let vertex_x = polygon[ii];
            if vertex_x + (y - vertex_y) / (prev_y - vertex_y) * (polygon[prev_index] - vertex_x)
                < x
            {
                inside = !inside;
            }
        }
        prev_index = ii;
        ii += 2;
    }
    inside
}

/// Tests whether a segment crosses an edge of a closed polygon of interleaved `[x, y]` pairs.
pub fn polygon_intersects_segment(polygon: &[f32], x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
    let nn = polygon.len() & !1;
    if nn < 6 {
        return false;
    }
    let width12 = x1 - x2;
    let height12 = y1 - y2;
    let det1 = x1 * y2 - y1 * x2;
    let mut x3 = polygon[nn - 2];
    let mut y3 = polygon[nn - 1];
    let mut ii = 0usize;
    while ii < nn {
        let x4 = polygon[ii];
        let y4 = polygon[ii + 1];
        let det2 = x3 * y4 - y3 * x4;
        let width34 = x3 - x4;
        let height34 = y3 - y4;
        let det3 = width12 * height34 - height12 * width34;
        if det3 != 0.0 {
            let x = (det1 * width34 - width12 * det2) / det3;
            if ((x >= x3 && x <= x4) || (x >= x4 && x <= x3))
                && ((x >= x1 && x <= x2) || (x >= x2 && x <= x1))
            {
                let y = (det1 * height34 - height12 * det2) / det3;
                if ((y >= y3 && y <= y4) || (y >= y4 && y <= y3))
                    && ((y >= y1 && y <= y2) || (y >= y2 && y <= y1))
                {
                    return true;
                }
            }
        }
        x3 = x4;
        y3 = y4;
        ii += 2;
    }
    false
}

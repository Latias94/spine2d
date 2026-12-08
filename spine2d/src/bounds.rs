use crate::runtime::compute_attachment_world_vertices;
use crate::{AttachmentData, BoundingBoxAttachmentData, Skeleton};

/// Hit-testing and AABB queries over a [`Skeleton`]'s active [`BoundingBoxAttachmentData`]s.
///
/// Matches upstream `spine::SkeletonBounds`: collects world polygons in raw slot order (using the
/// applied slot pose) and reuses polygon storage across frames for zero steady-state allocations.
#[derive(Clone, Debug, Default)]
pub struct SkeletonBounds {
    slot_indices: Vec<usize>,
    polygons: Vec<Vec<f32>>,
    active_count: usize,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl SkeletonBounds {
    pub fn new() -> Self {
        Self::default()
    }

    /// Recomputes world-space bounding-box polygons for `skeleton` in raw slot order.
    ///
    /// When `update_aabb` is `true`, updates [`Self::min_x`], [`Self::min_y`], [`Self::max_x`],
    /// and [`Self::max_y`] for fast AABB rejection before exact polygon tests.
    pub fn update(&mut self, skeleton: &Skeleton, update_aabb: bool) {
        self.slot_indices.clear();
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

    pub fn min_x(&self) -> f32 {
        self.min_x
    }

    pub fn min_y(&self) -> f32 {
        self.min_y
    }

    pub fn max_x(&self) -> f32 {
        self.max_x
    }

    pub fn max_y(&self) -> f32 {
        self.max_y
    }

    pub fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    pub fn height(&self) -> f32 {
        self.max_y - self.min_y
    }

    pub fn aabb(&self) -> Option<(f32, f32, f32, f32)> {
        if self.active_count == 0 || !self.min_x.is_finite() || !self.max_x.is_finite() {
            return None;
        }
        Some((self.min_x, self.min_y, self.width(), self.height()))
    }

    pub fn slot_indices(&self) -> &[usize] {
        &self.slot_indices
    }

    pub fn polygons(&self) -> &[Vec<f32>] {
        &self.polygons[..self.active_count]
    }

    /// Returns `true` if `(x, y)` lies inside the cached AABB.
    pub fn aabb_contains_point(&self, x: f32, y: f32) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }

    /// Returns `true` if the segment `(x1, y1) -> (x2, y2)` intersects the cached AABB.
    pub fn aabb_intersects_segment(&self, x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
        if (x1 <= self.min_x && x2 <= self.min_x)
            || (y1 <= self.min_y && y2 <= self.min_y)
            || (x1 >= self.max_x && x2 >= self.max_x)
            || (y1 >= self.max_y && y2 >= self.max_y)
        {
            return false;
        }
        let m = (y2 - y1) / (x2 - x1);
        let y = m * (self.min_x - x1) + y1;
        if y > self.min_y && y < self.max_y {
            return true;
        }
        let y = m * (self.max_x - x1) + y1;
        if y > self.min_y && y < self.max_y {
            return true;
        }
        let x = (self.min_y - y1) / m + x1;
        if x > self.min_x && x < self.max_x {
            return true;
        }
        let x = (self.max_y - y1) / m + x1;
        x > self.min_x && x < self.max_x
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
        let slot_idx = self.contains_point_slot(x, y)?;
        match skeleton.slots().get(slot_idx)?.applied_attachment()? {
            AttachmentData::BoundingBox(bb) => Some(bb),
            _ => None,
        }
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
        let slot_idx = self.intersects_segment_slot(x1, y1, x2, y2)?;
        match skeleton.slots().get(slot_idx)?.applied_attachment()? {
            AttachmentData::BoundingBox(bb) => Some(bb),
            _ => None,
        }
    }
}

pub fn polygon_contains_point(polygon: &[f32], x: f32, y: f32) -> bool {
    let nn = polygon.len();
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

pub fn polygon_intersects_segment(polygon: &[f32], x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
    let nn = polygon.len();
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

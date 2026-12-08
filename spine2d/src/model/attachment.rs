use std::fmt::Write as _;
use std::sync::Arc;

use super::{SkeletonData, SlotData};

/// Sequence definition attached to a [`RegionAttachmentData`] or [`MeshAttachmentData`].
///
/// Matches upstream `spine::Sequence`: every region/mesh attachment owns a `SequenceDef` with a
/// unique local `id`; non-sequenced attachments use `SequenceDef::default_single(id)`
/// (`count = 1, path_suffix = false`).
#[derive(Clone, Debug)]
pub struct SequenceDef {
    pub(crate) id: u32,
    pub(crate) count: usize,
    pub(crate) path_suffix: bool,
    pub(crate) start: i32,
    pub(crate) digits: usize,
    pub(crate) setup_index: i32,
}

impl SequenceDef {
    pub fn default_single(id: u32) -> Self {
        Self {
            id,
            count: 1,
            path_suffix: false,
            start: 0,
            digits: 0,
            setup_index: 0,
        }
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn new(id: u32, count: usize, start: i32, digits: usize, setup_index: i32) -> Self {
        Self {
            id,
            count,
            path_suffix: true,
            start,
            digits,
            setup_index,
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn has_path_suffix(&self) -> bool {
        self.path_suffix
    }

    pub fn start(&self) -> i32 {
        self.start
    }

    pub fn digits(&self) -> usize {
        self.digits
    }

    pub fn setup_index(&self) -> i32 {
        self.setup_index
    }

    /// Resolves the active frame index for a slot's `sequence_index` (`-1` selects `setup_index`).
    pub fn resolve_index(&self, slot_sequence_index: i32) -> usize {
        let mut idx = if slot_sequence_index == -1 {
            self.setup_index
        } else {
            slot_sequence_index
        };
        if idx < 0 {
            idx = 0;
        }
        let idx = idx as usize;
        if self.count == 0 {
            0
        } else {
            idx.min(self.count - 1)
        }
    }

    /// Formats the resolved atlas region name into `buf` without heap allocation once `buf` has
    /// sufficient capacity. Returns `&str` directly pointing to `base_path` when `path_suffix` is
    /// false.
    pub fn resolve_path<'a>(
        &self,
        base_path: &'a str,
        slot_sequence_index: i32,
        buf: &'a mut String,
    ) -> &'a str {
        if !self.path_suffix {
            return base_path;
        }
        let frame_idx = self.resolve_index(slot_sequence_index);
        let frame_num = self.start.saturating_add(frame_idx as i32);
        buf.clear();
        buf.push_str(base_path);
        if self.digits > 0 {
            let _ = write!(buf, "{frame_num:0width$}", width = self.digits);
        } else {
            let _ = write!(buf, "{frame_num}");
        }
        buf.as_str()
    }
}

#[derive(Clone, Debug)]
pub struct VertexWeight {
    pub bone: usize,
    pub x: f32,
    pub y: f32,
    pub weight: f32,
}

#[derive(Clone, Debug)]
pub enum MeshVertices {
    Unweighted(Vec<[f32; 2]>),
    Weighted(Vec<Vec<VertexWeight>>),
}

impl MeshVertices {
    pub fn vertex_count(&self) -> usize {
        match self {
            Self::Unweighted(verts) => verts.len(),
            Self::Weighted(verts) => verts.len(),
        }
    }

    /// Number of floats required for world vertices (`vertex_count * 2`).
    pub fn world_vertices_len(&self) -> usize {
        self.vertex_count() * 2
    }

    /// Number of floats stored in a deform keyframe for this attachment.
    pub fn deform_len(&self) -> usize {
        match self {
            Self::Unweighted(verts) => verts.len() * 2,
            Self::Weighted(verts) => verts.iter().map(|w| w.len() * 2).sum(),
        }
    }
}

/// Shared geometry payload for a [`MeshAttachmentData`].
///
/// Linked meshes share the same `Arc<MeshGeometry>` in O(1) memory, preventing quadratic memory
/// amplification when many linked meshes reference a large parent mesh, while preserving
/// copy-on-write mutation via `Arc::make_mut`.
#[derive(Clone, Debug)]
pub struct MeshGeometry {
    pub vertices: MeshVertices,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<u32>,
    pub hull_length: usize,
    pub edges: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct RegionAttachmentData {
    pub(crate) attachment_id: u32,
    pub(crate) timeline_attachment_id: u32,
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) sequence: SequenceDef,
    pub(crate) color: [f32; 4],
    pub(crate) timeline_slots: Vec<usize>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) rotation: f32,
    pub(crate) scale_x: f32,
    pub(crate) scale_y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl RegionAttachmentData {
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    pub fn set_path(&mut self, path: impl Into<String>) {
        self.path = path.into();
    }

    pub fn sequence(&self) -> &SequenceDef {
        &self.sequence
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    pub fn x(&self) -> f32 {
        self.x
    }

    pub fn set_x(&mut self, x: f32) {
        self.x = x;
    }

    pub fn y(&self) -> f32 {
        self.y
    }

    pub fn set_y(&mut self, y: f32) {
        self.y = y;
    }

    pub fn scale_x(&self) -> f32 {
        self.scale_x
    }

    pub fn set_scale_x(&mut self, scale_x: f32) {
        self.scale_x = scale_x;
    }

    pub fn scale_y(&self) -> f32 {
        self.scale_y
    }

    pub fn set_scale_y(&mut self, scale_y: f32) {
        self.scale_y = scale_y;
    }

    pub fn rotation(&self) -> f32 {
        self.rotation
    }

    pub fn set_rotation(&mut self, rotation: f32) {
        self.rotation = rotation;
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn set_height(&mut self, height: f32) {
        self.height = height;
    }
}

#[derive(Clone, Debug)]
pub struct MeshAttachmentData {
    pub(crate) attachment_id: u32,
    pub(crate) timeline_attachment_id: u32,
    pub(crate) vertex_id: u32,
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) timeline_slots: Vec<usize>,
    pub(crate) sequence: SequenceDef,
    pub(crate) color: [f32; 4],
    pub(crate) geometry: Arc<MeshGeometry>,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl MeshAttachmentData {
    /// Creates a linked copy sharing `geometry` and deform/timeline identity while receiving a
    /// distinct `attachment_id`. Mirrors C++ `MeshAttachment::newLinkedMesh()`.
    pub(crate) fn new_linked(&self, new_attachment_id: u32) -> Self {
        Self {
            attachment_id: new_attachment_id,
            timeline_attachment_id: self.timeline_attachment_id,
            vertex_id: self.vertex_id,
            name: self.name.clone(),
            path: self.path.clone(),
            timeline_slots: self.timeline_slots.clone(),
            sequence: self.sequence.clone(),
            color: self.color,
            geometry: Arc::clone(&self.geometry),
            width: self.width,
            height: self.height,
        }
    }

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    pub fn set_path(&mut self, path: impl Into<String>) {
        self.path = path.into();
    }

    pub fn sequence(&self) -> &SequenceDef {
        &self.sequence
    }

    pub(crate) fn timeline_slots(&self) -> &[usize] {
        self.timeline_slots.as_slice()
    }

    pub fn vertices(&self) -> &MeshVertices {
        &self.geometry.vertices
    }

    pub fn region_uvs(&self) -> &[[f32; 2]] {
        &self.geometry.uvs
    }

    pub fn region_uvs_mut(&mut self) -> &mut Vec<[f32; 2]> {
        &mut Arc::make_mut(&mut self.geometry).uvs
    }

    pub fn triangles(&self) -> &[u32] {
        &self.geometry.triangles
    }

    pub fn triangles_mut(&mut self) -> &mut Vec<u32> {
        &mut Arc::make_mut(&mut self.geometry).triangles
    }

    pub fn hull_length(&self) -> usize {
        self.geometry.hull_length
    }

    pub fn set_hull_length(&mut self, hull_length: usize) {
        Arc::make_mut(&mut self.geometry).hull_length = hull_length;
    }

    pub fn edges(&self) -> &[u32] {
        &self.geometry.edges
    }

    pub fn edges_mut(&mut self) -> &mut Vec<u32> {
        &mut Arc::make_mut(&mut self.geometry).edges
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn set_height(&mut self, height: f32) {
        self.height = height;
    }
}

#[derive(Clone, Debug)]
pub struct PointAttachmentData {
    pub(crate) attachment_id: u32,
    pub(crate) timeline_attachment_id: u32,
    pub(crate) name: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) rotation: f32,
    pub(crate) color: [f32; 4],
    pub(crate) timeline_slots: Vec<usize>,
}

impl PointAttachmentData {
    pub const DEFAULT_COLOR: [f32; 4] = [0.9451, 0.9451, 0.0, 1.0];

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn x(&self) -> f32 {
        self.x
    }

    pub fn set_x(&mut self, x: f32) {
        self.x = x;
    }

    pub fn y(&self) -> f32 {
        self.y
    }

    pub fn set_y(&mut self, y: f32) {
        self.y = y;
    }

    pub fn rotation(&self) -> f32 {
        self.rotation
    }

    pub fn set_rotation(&mut self, rotation: f32) {
        self.rotation = rotation;
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

#[derive(Clone, Debug)]
pub struct PathAttachmentData {
    pub(crate) attachment_id: u32,
    pub(crate) timeline_attachment_id: u32,
    pub(crate) vertex_id: u32,
    pub(crate) name: String,
    pub(crate) color: [f32; 4],
    pub(crate) vertices: MeshVertices,
    pub(crate) lengths: Vec<f32>,
    pub(crate) closed: bool,
    pub(crate) constant_speed: bool,
    pub(crate) timeline_slots: Vec<usize>,
}

impl PathAttachmentData {
    pub const DEFAULT_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn vertices(&self) -> &MeshVertices {
        &self.vertices
    }

    pub fn lengths(&self) -> &[f32] {
        &self.lengths
    }

    pub fn lengths_mut(&mut self) -> &mut Vec<f32> {
        &mut self.lengths
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn set_closed(&mut self, closed: bool) {
        self.closed = closed;
    }

    pub fn constant_speed(&self) -> bool {
        self.constant_speed
    }

    pub fn set_constant_speed(&mut self, constant_speed: bool) {
        self.constant_speed = constant_speed;
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

#[derive(Clone, Debug)]
pub struct BoundingBoxAttachmentData {
    pub(crate) attachment_id: u32,
    pub(crate) timeline_attachment_id: u32,
    pub(crate) vertex_id: u32,
    pub(crate) name: String,
    pub(crate) color: [f32; 4],
    pub(crate) vertices: MeshVertices,
    pub(crate) timeline_slots: Vec<usize>,
}

impl BoundingBoxAttachmentData {
    pub const DEFAULT_COLOR: [f32; 4] = [0.38, 0.94, 0.0, 1.0];

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn vertices(&self) -> &MeshVertices {
        &self.vertices
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

#[derive(Clone, Debug)]
pub struct ClippingAttachmentData {
    pub(crate) attachment_id: u32,
    pub(crate) timeline_attachment_id: u32,
    pub(crate) vertex_id: u32,
    pub(crate) name: String,
    pub(crate) color: [f32; 4],
    pub(crate) vertices: MeshVertices,
    pub(crate) end_slot: Option<usize>,
    pub(crate) convex: bool,
    pub(crate) inverse: bool,
    pub(crate) timeline_slots: Vec<usize>,
}

impl ClippingAttachmentData {
    pub const DEFAULT_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    pub fn vertices(&self) -> &MeshVertices {
        &self.vertices
    }

    pub fn end_slot_index(&self) -> Option<usize> {
        self.end_slot
    }

    pub fn end_slot<'a>(&self, skeleton_data: &'a SkeletonData) -> Option<&'a SlotData> {
        self.end_slot
            .and_then(|index| skeleton_data.slots.get(index))
    }

    pub fn set_end_slot(&mut self, end_slot: Option<&SlotData>) {
        self.end_slot = end_slot.map(SlotData::index);
    }

    pub fn convex(&self) -> bool {
        self.convex
    }

    pub fn set_convex(&mut self, convex: bool) {
        self.convex = convex;
    }

    pub fn inverse(&self) -> bool {
        self.inverse
    }

    pub fn set_inverse(&mut self, inverse: bool) {
        self.inverse = inverse;
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

#[derive(Clone, Debug)]
pub enum AttachmentData {
    Region(RegionAttachmentData),
    Mesh(MeshAttachmentData),
    Point(PointAttachmentData),
    Path(PathAttachmentData),
    BoundingBox(BoundingBoxAttachmentData),
    Clipping(ClippingAttachmentData),
}

impl AttachmentData {
    pub fn name(&self) -> &str {
        match self {
            Self::Region(a) => a.name.as_str(),
            Self::Mesh(a) => a.name.as_str(),
            Self::Point(a) => a.name.as_str(),
            Self::Path(a) => a.name.as_str(),
            Self::BoundingBox(a) => a.name.as_str(),
            Self::Clipping(a) => a.name.as_str(),
        }
    }

    pub(crate) fn attachment_id(&self) -> u32 {
        match self {
            Self::Region(a) => a.attachment_id,
            Self::Mesh(a) => a.attachment_id,
            Self::Point(a) => a.attachment_id,
            Self::Path(a) => a.attachment_id,
            Self::BoundingBox(a) => a.attachment_id,
            Self::Clipping(a) => a.attachment_id,
        }
    }

    pub(crate) fn timeline_attachment_id(&self) -> u32 {
        match self {
            Self::Region(a) => a.timeline_attachment_id,
            Self::Mesh(a) => a.timeline_attachment_id,
            Self::Point(a) => a.timeline_attachment_id,
            Self::Path(a) => a.timeline_attachment_id,
            Self::BoundingBox(a) => a.timeline_attachment_id,
            Self::Clipping(a) => a.timeline_attachment_id,
        }
    }

    pub(crate) fn timeline_slots(&self) -> &[usize] {
        match self {
            Self::Region(a) => a.timeline_slots.as_slice(),
            Self::Mesh(a) => a.timeline_slots(),
            Self::Point(a) => a.timeline_slots.as_slice(),
            Self::Path(a) => a.timeline_slots.as_slice(),
            Self::BoundingBox(a) => a.timeline_slots.as_slice(),
            Self::Clipping(a) => a.timeline_slots.as_slice(),
        }
    }

    pub(crate) fn vertex_attachment_id(&self) -> Option<u32> {
        match self {
            Self::Mesh(a) => Some(a.vertex_id),
            Self::Path(a) => Some(a.vertex_id),
            Self::BoundingBox(a) => Some(a.vertex_id),
            Self::Clipping(a) => Some(a.vertex_id),
            Self::Region(_) | Self::Point(_) => None,
        }
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn sequence(&self) -> Option<&SequenceDef> {
        match self {
            Self::Region(a) => Some(&a.sequence),
            Self::Mesh(a) => Some(&a.sequence),
            Self::Point(_) | Self::Path(_) | Self::BoundingBox(_) | Self::Clipping(_) => None,
        }
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn sequence_id(&self) -> Option<u32> {
        self.sequence().map(SequenceDef::id)
    }

    pub(crate) fn copy_for_skin(&self, new_attachment_id: u32) -> Self {
        match self {
            Self::Mesh(m) => Self::Mesh(m.new_linked(new_attachment_id)),
            Self::Region(r) => {
                let mut c = r.clone();
                c.attachment_id = new_attachment_id;
                c.timeline_attachment_id = new_attachment_id;
                Self::Region(c)
            }
            Self::Point(p) => {
                let mut c = p.clone();
                c.attachment_id = new_attachment_id;
                c.timeline_attachment_id = new_attachment_id;
                Self::Point(c)
            }
            Self::Path(p) => {
                let mut c = p.clone();
                c.attachment_id = new_attachment_id;
                c.timeline_attachment_id = new_attachment_id;
                Self::Path(c)
            }
            Self::BoundingBox(b) => {
                let mut c = b.clone();
                c.attachment_id = new_attachment_id;
                c.timeline_attachment_id = new_attachment_id;
                Self::BoundingBox(c)
            }
            Self::Clipping(cl) => {
                let mut c = cl.clone();
                c.attachment_id = new_attachment_id;
                c.timeline_attachment_id = new_attachment_id;
                Self::Clipping(c)
            }
        }
    }
}

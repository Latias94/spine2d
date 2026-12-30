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
    /// Creates a one-frame sequence whose region is looked up by the base path alone.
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

    /// Returns the sequence ID local to its skeleton data.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Returns the number of frames, including the single frame of an unsuffixed attachment.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Returns whether frame names append a number to the base path.
    pub fn has_path_suffix(&self) -> bool {
        self.path_suffix
    }

    /// Returns the number used in the first frame's filename suffix.
    pub fn start(&self) -> i32 {
        self.start
    }

    /// Returns the minimum width of the zero-padded numeric suffix.
    pub fn digits(&self) -> usize {
        self.digits
    }

    /// Returns the zero-based frame used in the setup pose.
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

/// One bone's weighted contribution to a skinned vertex.
#[derive(Clone, Debug)]
pub struct VertexWeight {
    /// Index of the influencing bone in the skeleton data.
    pub bone: usize,
    /// X coordinate of the vertex in the influencing bone's local space.
    pub x: f32,
    /// Y coordinate of the vertex in the influencing bone's local space.
    pub y: f32,
    /// Weight applied to the transformed position when summing influences.
    pub weight: f32,
}

/// Setup geometry for a deformable attachment, with or without bone weights.
#[derive(Clone, Debug)]
pub enum MeshVertices {
    /// One `[x, y]` position per vertex in the slot bone's local space.
    Unweighted(Vec<[f32; 2]>),
    /// One list of bone influences per vertex.
    Weighted(Vec<Vec<VertexWeight>>),
}

impl MeshVertices {
    /// Returns the number of vertices, regardless of the number of bone influences.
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
    /// Setup vertices, with optional bone weights.
    pub vertices: MeshVertices,
    /// One `[u, v]` pair per vertex in region space before atlas remapping.
    pub uvs: Vec<[f32; 2]>,
    /// Index triples addressing vertices in this geometry.
    pub triangles: Vec<u32>,
    /// Number of coordinate components on the hull, twice the hull vertex count.
    pub hull_length: usize,
    /// Optional exported mesh edge data for tooling.
    pub edges: Vec<u32>,
}

/// Textured quad defined by its local transform and unscaled dimensions.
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
    /// Returns the attachment name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the base atlas region path before sequence numbering.
    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    /// Sets the base path used to resolve an atlas region or sequence frame.
    pub fn set_path(&mut self, path: impl Into<String>) {
        self.path = path.into();
    }

    /// Returns the sequence that maps slot frame indices to atlas paths.
    pub fn sequence(&self) -> &SequenceDef {
        &self.sequence
    }

    /// Returns the attachment's RGBA multiplier for rendering.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the RGBA tint mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    /// Returns the quad center's local X coordinate in skeleton units.
    pub fn x(&self) -> f32 {
        self.x
    }

    /// Sets the quad center's local X coordinate in skeleton units.
    pub fn set_x(&mut self, x: f32) {
        self.x = x;
    }

    /// Returns the quad center's local Y coordinate in skeleton units.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// Sets the quad center's local Y coordinate in skeleton units.
    pub fn set_y(&mut self, y: f32) {
        self.y = y;
    }

    /// Returns the horizontal scale multiplier of the quad.
    pub fn scale_x(&self) -> f32 {
        self.scale_x
    }

    /// Sets the horizontal scale multiplier of the quad.
    pub fn set_scale_x(&mut self, scale_x: f32) {
        self.scale_x = scale_x;
    }

    /// Returns the vertical scale multiplier of the quad.
    pub fn scale_y(&self) -> f32 {
        self.scale_y
    }

    /// Sets the vertical scale multiplier of the quad.
    pub fn set_scale_y(&mut self, scale_y: f32) {
        self.scale_y = scale_y;
    }

    /// Returns the quad's rotation relative to its slot bone, in degrees.
    pub fn rotation(&self) -> f32 {
        self.rotation
    }

    /// Sets the quad's rotation relative to its slot bone, in degrees.
    pub fn set_rotation(&mut self, rotation: f32) {
        self.rotation = rotation;
    }

    /// Returns the unscaled quad width in skeleton units.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Sets the unscaled quad width in skeleton units.
    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    /// Returns the unscaled quad height in skeleton units.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Sets the unscaled quad height in skeleton units.
    pub fn set_height(&mut self, height: f32) {
        self.height = height;
    }
}

/// Provenance metadata retained for meshes loaded as linked meshes so `.skel` encoding can
/// re-emit compact `LINKEDMESH` entries with exact `inherit_timelines` semantics.
#[cfg(feature = "binary")]
#[derive(Clone, Debug)]
pub(crate) struct LinkedMeshSource {
    pub(crate) skin_index: usize,
    pub(crate) slot_index: usize,
    pub(crate) placeholder: Arc<str>,
    pub(crate) inherit_timelines: bool,
}

/// Textured triangle mesh, optionally weighted to bones or linked to shared geometry.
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

    /// Returns the attachment name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the base atlas region path before sequence numbering.
    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    /// Sets the base path used to resolve an atlas region or sequence frame.
    pub fn set_path(&mut self, path: impl Into<String>) {
        self.path = path.into();
    }

    /// Returns the sequence that maps slot frame indices to atlas paths.
    pub fn sequence(&self) -> &SequenceDef {
        &self.sequence
    }

    pub(crate) fn timeline_slots(&self) -> &[usize] {
        self.timeline_slots.as_slice()
    }

    /// Returns the setup vertices shared by linked instances of this mesh.
    pub fn vertices(&self) -> &MeshVertices {
        &self.geometry.vertices
    }

    /// Returns UVs before projection into the atlas page.
    pub fn region_uvs(&self) -> &[[f32; 2]] {
        &self.geometry.uvs
    }

    /// Edits region-space UVs, cloning shared mesh geometry on write.
    pub fn region_uvs_mut(&mut self) -> &mut Vec<[f32; 2]> {
        &mut Arc::make_mut(&mut self.geometry).uvs
    }

    /// Returns triangle index triples into [`Self::vertices`].
    pub fn triangles(&self) -> &[u32] {
        &self.geometry.triangles
    }

    /// Edits triangle indices, cloning shared mesh geometry on write.
    pub fn triangles_mut(&mut self) -> &mut Vec<u32> {
        &mut Arc::make_mut(&mut self.geometry).triangles
    }

    /// Returns the hull length as a count of XY components, twice the vertex count.
    pub fn hull_length(&self) -> usize {
        self.geometry.hull_length
    }

    /// Sets the hull length as an XY component count, cloning shared mesh geometry on write.
    pub fn set_hull_length(&mut self, hull_length: usize) {
        Arc::make_mut(&mut self.geometry).hull_length = hull_length;
    }

    /// Returns optional mesh edge data included in the export.
    pub fn edges(&self) -> &[u32] {
        &self.geometry.edges
    }

    /// Edits the exported mesh edges, cloning shared mesh geometry on write.
    pub fn edges_mut(&mut self) -> &mut Vec<u32> {
        &mut Arc::make_mut(&mut self.geometry).edges
    }

    /// Returns the attachment's RGBA multiplier for rendering.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the RGBA tint mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }

    /// Returns the exported mesh width in skeleton units, or zero when omitted.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Sets the exported mesh width in skeleton units.
    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    /// Returns the exported mesh height in skeleton units, or zero when omitted.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Sets the exported mesh height in skeleton units.
    pub fn set_height(&mut self, height: f32) {
        self.height = height;
    }
}

/// Named point and orientation relative to a slot bone, useful for locating effects or objects.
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
    /// Default RGBA display color for a point attachment.
    pub const DEFAULT_COLOR: [f32; 4] = [0.9451, 0.9451, 0.0, 1.0];

    /// Returns the attachment name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the X offset from the slot bone origin in skeleton units.
    pub fn x(&self) -> f32 {
        self.x
    }

    /// Sets the X offset from the slot bone origin in skeleton units.
    pub fn set_x(&mut self, x: f32) {
        self.x = x;
    }

    /// Returns the Y offset from the slot bone origin in skeleton units.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// Sets the Y offset from the slot bone origin in skeleton units.
    pub fn set_y(&mut self, y: f32) {
        self.y = y;
    }

    /// Returns the point's orientation relative to its slot bone, in degrees.
    pub fn rotation(&self) -> f32 {
        self.rotation
    }

    /// Sets the point's orientation relative to its slot bone, in degrees.
    pub fn set_rotation(&mut self, rotation: f32) {
        self.rotation = rotation;
    }

    /// Returns the exported RGBA display color.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the exported RGBA display color mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

/// B茅zier path geometry that a path constraint can follow.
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
    /// Default RGBA display color for a path attachment.
    pub const DEFAULT_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

    /// Returns the attachment name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the path's control vertices, with optional bone weights.
    pub fn vertices(&self) -> &MeshVertices {
        &self.vertices
    }

    /// Returns the exported cumulative curve lengths in skeleton units.
    pub fn lengths(&self) -> &[f32] {
        &self.lengths
    }

    /// Borrows the cumulative curve lengths mutably for editing in curve order.
    pub fn lengths_mut(&mut self) -> &mut Vec<f32> {
        &mut self.lengths
    }

    /// Returns whether the last curve reconnects to the first.
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// Sets whether the path wraps back to its start.
    pub fn set_closed(&mut self, closed: bool) {
        self.closed = closed;
    }

    /// Returns whether sampling uses distances measured along the posed curves.
    pub fn constant_speed(&self) -> bool {
        self.constant_speed
    }

    /// Enables or disables constant-speed sampling along the posed curves.
    pub fn set_constant_speed(&mut self, constant_speed: bool) {
        self.constant_speed = constant_speed;
    }

    /// Returns the exported RGBA display color.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the exported RGBA display color mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

/// Polygon attachment used for bounds and hit testing.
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
    /// Default RGBA display color for a bounding box.
    pub const DEFAULT_COLOR: [f32; 4] = [0.38, 0.94, 0.0, 1.0];

    /// Returns the attachment name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the polygon vertices in perimeter order, with optional bone weights.
    pub fn vertices(&self) -> &MeshVertices {
        &self.vertices
    }

    /// Returns the exported RGBA display color.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the exported RGBA display color mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

/// Polygon mask applied to subsequent renderable slots in draw order.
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
    /// Default RGBA display color for a clipping mask.
    pub const DEFAULT_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

    /// Returns the attachment name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Returns the mask vertices in perimeter order, with optional bone weights.
    pub fn vertices(&self) -> &MeshVertices {
        &self.vertices
    }

    /// Returns the index of the slot after which clipping ends, if specified.
    pub fn end_slot_index(&self) -> Option<usize> {
        self.end_slot
    }

    /// Looks up the clipping end slot in the supplied skeleton data.
    pub fn end_slot<'a>(&self, skeleton_data: &'a SkeletonData) -> Option<&'a SlotData> {
        self.end_slot
            .and_then(|index| skeleton_data.slots.get(index))
    }

    /// Sets the clipping end slot by index, or clears it with `None`.
    pub fn set_end_slot(&mut self, end_slot: Option<&SlotData>) {
        self.end_slot = end_slot.map(SlotData::index);
    }

    /// Returns whether the mask is marked as convex.
    pub fn convex(&self) -> bool {
        self.convex
    }

    /// Sets whether the mask should be treated as convex during clipping.
    pub fn set_convex(&mut self, convex: bool) {
        self.convex = convex;
    }

    /// Returns whether the mask keeps geometry outside its polygon.
    pub fn inverse(&self) -> bool {
        self.inverse
    }

    /// Selects inverse clipping, which removes geometry inside the polygon.
    pub fn set_inverse(&mut self, inverse: bool) {
        self.inverse = inverse;
    }

    /// Returns the exported RGBA display color.
    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// Borrows the exported RGBA display color mutably.
    pub fn color_mut(&mut self) -> &mut [f32; 4] {
        &mut self.color
    }
}

/// Setup data for an object that can be attached to a skeleton slot.
#[derive(Clone, Debug)]
pub enum AttachmentData {
    /// Textured region rendered as a quad.
    Region(RegionAttachmentData),
    /// Textured, deformable triangle mesh.
    Mesh(MeshAttachmentData),
    /// Non-rendering location and orientation marker.
    Point(PointAttachmentData),
    /// Curve geometry for a path constraint.
    Path(PathAttachmentData),
    /// Polygon used for hit testing and collision queries.
    BoundingBox(BoundingBoxAttachmentData),
    /// Mask used to clip rendered geometry.
    Clipping(ClippingAttachmentData),
}

impl AttachmentData {
    /// Returns the attachment name stored in the variant.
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

    /// Returns the sequence definition for region and mesh attachments.
    pub fn sequence(&self) -> Option<&SequenceDef> {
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

    /// Returns the atlas path for textured attachments.
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Region(a) => Some(a.path()),
            Self::Mesh(a) => Some(a.path()),
            Self::Point(_) | Self::Path(_) | Self::BoundingBox(_) | Self::Clipping(_) => None,
        }
    }

    /// Returns setup vertices for attachments that carry vertex geometry.
    pub fn vertices(&self) -> Option<&MeshVertices> {
        match self {
            Self::Mesh(a) => Some(a.vertices()),
            Self::Path(a) => Some(a.vertices()),
            Self::BoundingBox(a) => Some(a.vertices()),
            Self::Clipping(a) => Some(a.vertices()),
            Self::Region(_) | Self::Point(_) => None,
        }
    }

    /// Returns the number of setup vertices, or zero for non-vertex attachments.
    pub fn vertex_count(&self) -> usize {
        self.vertices().map_or(0, MeshVertices::vertex_count)
    }

    pub(crate) fn copy_for_skin(&self, new_attachment_id: u32) -> Self {
        match self {
            Self::Mesh(m) => Self::Mesh(m.new_linked(new_attachment_id)),
            Self::Region(r) => {
                let mut c = r.clone();
                c.attachment_id = new_attachment_id;
                Self::Region(c)
            }
            Self::Point(p) => {
                let mut c = p.clone();
                c.attachment_id = new_attachment_id;
                Self::Point(c)
            }
            Self::Path(p) => {
                let mut c = p.clone();
                c.attachment_id = new_attachment_id;
                Self::Path(c)
            }
            Self::BoundingBox(b) => {
                let mut c = b.clone();
                c.attachment_id = new_attachment_id;
                Self::BoundingBox(c)
            }
            Self::Clipping(cl) => {
                let mut c = cl.clone();
                c.attachment_id = new_attachment_id;
                Self::Clipping(c)
            }
        }
    }
}

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::{
    AttachmentData, BoundingBoxAttachmentData, ClippingAttachmentData, Error, IdAllocator,
    LoadBudget, MeshAttachmentData, MeshGeometry, MeshVertices, PathAttachmentData,
    PointAttachmentData, RegionAttachmentData, SequenceDef, SkeletonData, SkeletonDataId,
    SkinConstraintEntry, SkinConstraintKind, SkinData, VertexWeight,
};

use super::bounded::{
    BoundedCopyVecSeed, BoundedMeshUvsSeed, BoundedStringVecSeed, BudgetedStringSeed,
    GuardedKeySeed, JsonBudget, OptSeed,
};
use super::constraints::ParsedConstraints;
use super::{default_one, default_true, parse_hex_color_rgba};

#[derive(Debug)]
pub(crate) struct SkinDef {
    pub name: String,
    pub color: Option<String>,
    pub attachments: IndexMap<String, IndexMap<String, AttachmentDef>>,
    pub bones: Vec<String>,
    pub ik: Vec<String>,
    pub transform: Vec<String>,
    pub path: Vec<String>,
    pub physics: Vec<String>,
    pub slider: Vec<String>,
}

fn default_sequence_start() -> i32 {
    1
}

#[derive(Debug, Deserialize)]
pub(crate) struct AttachmentSequenceDef {
    pub count: usize,
    #[serde(default = "default_sequence_start")]
    pub start: i32,
    #[serde(default)]
    pub digits: usize,
    #[serde(default)]
    pub setup: i32,
}

#[derive(Debug)]
pub(crate) struct AttachmentDef {
    pub kind: Option<String>,
    pub name: Option<String>,
    pub path: Option<String>,
    pub sequence: Option<AttachmentSequenceDef>,
    pub color: Option<String>,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub width: f32,
    pub height: f32,
    pub uvs: Vec<f32>,
    pub triangles: Vec<u32>,
    pub vertices: Vec<f32>,
    pub vertex_count: Option<usize>,
    pub hull: usize,
    pub edges: Vec<u32>,
    pub source: Option<String>,
    pub parent: Option<String>,
    pub skin: Option<String>,
    pub slot: Option<String>,
    pub timelines: bool,
    pub closed: bool,
    pub constant_speed: bool,
    pub lengths: Vec<f32>,
    pub end: Option<String>,
    pub convex: bool,
    pub inverse: bool,
}

// ---------------------------------------------------------------------------
// Streaming DeserializeSeed for skins & attachments (no #[serde(untagged)])
// ---------------------------------------------------------------------------

struct AttachmentDefSeed<'a> {
    state: &'a mut JsonBudget,
    context: &'a str,
}

impl<'de> DeserializeSeed<'de> for AttachmentDefSeed<'_> {
    type Value = AttachmentDef;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct AttVisitor<'a> {
            state: &'a mut JsonBudget,
            context: &'a str,
        }

        impl<'de> Visitor<'de> for AttVisitor<'_> {
            type Value = AttachmentDef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine attachment JSON object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                self.state
                    .charge_elements::<AttachmentData, A::Error>(1, self.context)?;

                let mut def = AttachmentDef {
                    kind: None,
                    name: None,
                    path: None,
                    sequence: None,
                    color: None,
                    x: 0.0,
                    y: 0.0,
                    rotation: 0.0,
                    scale_x: default_one(),
                    scale_y: default_one(),
                    width: 0.0,
                    height: 0.0,
                    uvs: Vec::new(),
                    triangles: Vec::new(),
                    vertices: Vec::new(),
                    vertex_count: None,
                    hull: 0,
                    edges: Vec::new(),
                    source: None,
                    parent: None,
                    skin: None,
                    slot: None,
                    timelines: default_true(),
                    closed: false,
                    constant_speed: default_true(),
                    lengths: Vec::new(),
                    end: None,
                    convex: false,
                    inverse: false,
                };

                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    match field.as_ref() {
                        "type" => {
                            def.kind = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "name" => {
                            def.name = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "path" => {
                            def.path = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "sequence" => {
                            let seq: Option<AttachmentSequenceDef> = map.next_value()?;
                            if let Some(ref s) = seq {
                                let max_count = self.state.limits().max_sequence_count;
                                let max_digits = self.state.limits().max_sequence_digits;
                                self.state.check_count(
                                    "max_sequence_count",
                                    s.count,
                                    max_count,
                                    self.context,
                                )?;
                                self.state.check_count(
                                    "max_sequence_digits",
                                    s.digits,
                                    max_digits,
                                    self.context,
                                )?;
                            }
                            def.sequence = seq;
                        }
                        "color" => {
                            def.color = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "x" => def.x = map.next_value()?,
                        "y" => def.y = map.next_value()?,
                        "rotation" => def.rotation = map.next_value()?,
                        "scaleX" => def.scale_x = map.next_value()?,
                        "scaleY" => def.scale_y = map.next_value()?,
                        "width" => def.width = map.next_value()?,
                        "height" => def.height = map.next_value()?,
                        "uvs" => {
                            def.uvs = map
                                .next_value_seed(OptSeed(BoundedMeshUvsSeed {
                                    state: self.state,
                                    context: self.context,
                                }))?
                                .unwrap_or_default();
                        }
                        "triangles" => {
                            def.triangles = map
                                .next_value_seed(OptSeed(BoundedCopyVecSeed::<u32>::new(
                                    self.state,
                                    self.context,
                                )))?
                                .unwrap_or_default();
                        }
                        "vertices" => {
                            def.vertices = map
                                .next_value_seed(OptSeed(BoundedCopyVecSeed::<f32>::new(
                                    self.state,
                                    self.context,
                                )))?
                                .unwrap_or_default();
                        }
                        "vertexCount" => {
                            let vc: Option<usize> = map.next_value()?;
                            if let Some(count) = vc {
                                let max_verts = self.state.limits().max_vertices_per_attachment;
                                self.state.check_count(
                                    "max_vertices_per_attachment",
                                    count,
                                    max_verts,
                                    self.context,
                                )?;
                            }
                            def.vertex_count = vc;
                        }
                        "hull" => def.hull = map.next_value()?,
                        "edges" => {
                            def.edges = map
                                .next_value_seed(OptSeed(BoundedCopyVecSeed::<u32>::new(
                                    self.state,
                                    self.context,
                                )))?
                                .unwrap_or_default();
                        }
                        "source" => {
                            def.source = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "parent" => {
                            def.parent = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "skin" => {
                            def.skin = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "slot" => {
                            def.slot = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "timelines" => def.timelines = map.next_value()?,
                        "closed" => def.closed = map.next_value()?,
                        "constantSpeed" => def.constant_speed = map.next_value()?,
                        "lengths" => {
                            def.lengths = map
                                .next_value_seed(OptSeed(BoundedCopyVecSeed::<f32>::new(
                                    self.state,
                                    self.context,
                                )))?
                                .unwrap_or_default();
                        }
                        "end" => {
                            def.end = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: self.context,
                            }))?;
                        }
                        "convex" => def.convex = map.next_value()?,
                        "inverse" => def.inverse = map.next_value()?,
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }

                Ok(def)
            }
        }

        deserializer.deserialize_map(AttVisitor {
            state: self.state,
            context: self.context,
        })
    }
}

struct SlotAttachmentsMapSeed<'a> {
    state: &'a mut JsonBudget,
    skin_attachment_count: &'a mut usize,
    context: &'a str,
}

impl<'de> DeserializeSeed<'de> for SlotAttachmentsMapSeed<'_> {
    type Value = IndexMap<String, AttachmentDef>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct BucketVisitor<'a> {
            state: &'a mut JsonBudget,
            skin_attachment_count: &'a mut usize,
            context: &'a str,
        }

        impl<'de> Visitor<'de> for BucketVisitor<'_> {
            type Value = IndexMap<String, AttachmentDef>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of attachment placeholders to attachment objects")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let max_att = self.state.limits().max_attachments_per_skin;
                let mut out = IndexMap::new();
                while let Some(placeholder) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.context,
                    next_index: *self.skin_attachment_count + 1,
                    count_limit: Some(super::bounded::CountLimit {
                        limit: "max_attachments_per_skin",
                        max: max_att,
                    }),
                })? {
                    *self.skin_attachment_count += 1;
                    let def = map.next_value_seed(AttachmentDefSeed {
                        state: self.state,
                        context: self.context,
                    })?;
                    out.insert(placeholder, def);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(BucketVisitor {
            state: self.state,
            skin_attachment_count: self.skin_attachment_count,
            context: self.context,
        })
    }
}

struct SkinAttachmentsSeed<'a> {
    state: &'a mut JsonBudget,
    context: &'a str,
}

impl<'de> DeserializeSeed<'de> for SkinAttachmentsSeed<'_> {
    type Value = IndexMap<String, IndexMap<String, AttachmentDef>>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct AttachmentsVisitor<'a> {
            state: &'a mut JsonBudget,
            context: &'a str,
        }

        impl<'de> Visitor<'de> for AttachmentsVisitor<'_> {
            type Value = IndexMap<String, IndexMap<String, AttachmentDef>>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of slot names to attachment maps")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut out = IndexMap::new();
                let mut skin_attachment_count = 0usize;
                while let Some(slot_name) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: self.context,
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state.charge_bytes(
                        std::mem::size_of::<IndexMap<String, Arc<AttachmentData>>>(),
                        self.context,
                    )?;
                    let bucket = map.next_value_seed(SlotAttachmentsMapSeed {
                        state: self.state,
                        skin_attachment_count: &mut skin_attachment_count,
                        context: self.context,
                    })?;
                    out.insert(slot_name, bucket);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(AttachmentsVisitor {
            state: self.state,
            context: self.context,
        })
    }
}

struct SkinObjectSeed<'a> {
    state: &'a mut JsonBudget,
    next_index: usize,
}

impl<'de> DeserializeSeed<'de> for SkinObjectSeed<'_> {
    type Value = SkinDef;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        let max_skins = self.state.limits().max_skins;
        self.state
            .check_count("max_skins", self.next_index, max_skins, "json skins")?;
        self.state
            .charge_elements::<SkinData, D::Error>(1, "json skins")?;

        struct SkinVisitor<'a>(&'a mut JsonBudget);

        impl<'de> Visitor<'de> for SkinVisitor<'_> {
            type Value = SkinDef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine skin JSON object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut name: Option<String> = None;
                let mut color: Option<String> = None;
                let mut attachments = IndexMap::new();
                let mut bones = Vec::new();
                let mut ik = Vec::new();
                let mut transform = Vec::new();
                let mut path = Vec::new();
                let mut physics = Vec::new();
                let mut slider = Vec::new();

                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    match field.as_ref() {
                        "name" => {
                            name = Some(map.next_value_seed(BudgetedStringSeed {
                                state: self.0,
                                context: "json skins",
                            })?);
                        }
                        "color" => {
                            color = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.0,
                                context: "json skins",
                            }))?;
                        }
                        "attachments" => {
                            attachments = map
                                .next_value_seed(OptSeed(SkinAttachmentsSeed {
                                    state: self.0,
                                    context: "json skin attachments",
                                }))?
                                .unwrap_or_default();
                        }
                        "bones" => {
                            bones = map
                                .next_value_seed(OptSeed(BoundedStringVecSeed::<usize>::new(
                                    self.0,
                                    "json skin bones",
                                )))?
                                .unwrap_or_default();
                        }
                        "ik" => {
                            ik = map
                                .next_value_seed(OptSeed(BoundedStringVecSeed::<
                                    SkinConstraintEntry,
                                >::new(
                                    self.0, "json skin constraints"
                                )))?
                                .unwrap_or_default();
                        }
                        "transform" => {
                            transform = map
                                .next_value_seed(OptSeed(BoundedStringVecSeed::<
                                    SkinConstraintEntry,
                                >::new(
                                    self.0, "json skin constraints"
                                )))?
                                .unwrap_or_default();
                        }
                        "path" => {
                            path = map
                                .next_value_seed(OptSeed(BoundedStringVecSeed::<
                                    SkinConstraintEntry,
                                >::new(
                                    self.0, "json skin constraints"
                                )))?
                                .unwrap_or_default();
                        }
                        "physics" => {
                            physics = map
                                .next_value_seed(OptSeed(BoundedStringVecSeed::<
                                    SkinConstraintEntry,
                                >::new(
                                    self.0, "json skin constraints"
                                )))?
                                .unwrap_or_default();
                        }
                        "slider" => {
                            slider = map
                                .next_value_seed(OptSeed(BoundedStringVecSeed::<
                                    SkinConstraintEntry,
                                >::new(
                                    self.0, "json skin constraints"
                                )))?
                                .unwrap_or_default();
                        }
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }

                let name = name.ok_or_else(|| de::Error::missing_field("name"))?;
                Ok(SkinDef {
                    name,
                    color,
                    attachments,
                    bones,
                    ik,
                    transform,
                    path,
                    physics,
                    slider,
                })
            }
        }

        deserializer.deserialize_map(SkinVisitor(self.state))
    }
}

/// Streams Spine `skins` in either Spine 4.x array format or legacy map format directly without
/// `#[serde(untagged)]` content buffering.
pub(crate) struct SkinsSeed<'a> {
    pub(crate) state: &'a mut JsonBudget,
}

impl<'de> DeserializeSeed<'de> for SkinsSeed<'_> {
    type Value = Vec<SkinDef>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SkinsVisitor<'a>(&'a mut JsonBudget);

        impl<'de> Visitor<'de> for SkinsVisitor<'_> {
            type Value = Vec<SkinDef>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine skins array or legacy skins map")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = Vec::new();
                while let Some(skin) = seq.next_element_seed(SkinObjectSeed {
                    state: self.0,
                    next_index: out.len() + 1,
                })? {
                    out.push(skin);
                }
                Ok(out)
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let max_skins = self.0.limits().max_skins;
                let mut out: Vec<SkinDef> = Vec::new();
                let mut seen_names: HashMap<String, usize> = HashMap::new();
                let mut skins_seen = 0usize;
                while let Some(name) = map.next_key_seed(GuardedKeySeed {
                    state: self.0,
                    context: "json skins",
                    next_index: skins_seen + 1,
                    count_limit: Some(super::bounded::CountLimit {
                        limit: "max_skins",
                        max: max_skins,
                    }),
                })? {
                    skins_seen += 1;
                    self.0
                        .charge_elements::<SkinData, A::Error>(1, "json skins")?;
                    let attachments = map.next_value_seed(SkinAttachmentsSeed {
                        state: self.0,
                        context: "json skin attachments",
                    })?;
                    let skin = SkinDef {
                        name: name.clone(),
                        color: None,
                        attachments,
                        bones: Vec::new(),
                        ik: Vec::new(),
                        transform: Vec::new(),
                        path: Vec::new(),
                        physics: Vec::new(),
                        slider: Vec::new(),
                    };
                    if let Some(&idx) = seen_names.get(&name) {
                        out[idx] = skin;
                    } else {
                        seen_names.insert(name, out.len());
                        out.push(skin);
                    }
                }
                Ok(out)
            }
        }

        deserializer.deserialize_any(SkinsVisitor(self.state))
    }
}

// ---------------------------------------------------------------------------
// Resolution into SkeletonData skins & attachments
// ---------------------------------------------------------------------------

struct PendingLinkedMesh {
    skin_index: usize,
    slot_index: usize,
    placeholder: String,
    source_skin: Option<String>,
    source_slot_index: usize,
    source_name: String,
    inherit_timelines: bool,
}

pub(crate) struct ParsedSkins {
    pub skins: Vec<SkinData>,
    pub skin_index: HashMap<String, usize>,
    pub default_skin: Option<usize>,
    #[cfg(feature = "binary")]
    pub linked_mesh_sources: HashMap<u32, crate::LinkedMeshSource>,
}

fn parse_sequence(
    seq: Option<AttachmentSequenceDef>,
    id_alloc: &mut IdAllocator,
    budget: &LoadBudget,
    context: &str,
) -> Result<SequenceDef, Error> {
    let seq_id = id_alloc.next_sequence_id();
    let Some(seq) = seq else {
        return Ok(SequenceDef::default_single(seq_id));
    };
    crate::codec::validate_sequence_params(seq.count, seq.digits, budget, context)?;
    Ok(SequenceDef::new(
        seq_id, seq.count, seq.start, seq.digits, seq.setup,
    ))
}

fn parse_vertices(
    raw: &[f32],
    vertex_count: usize,
    scale: f32,
    budget: &mut LoadBudget,
    context: &str,
) -> Result<MeshVertices, Error> {
    budget.check_count(
        "max_vertices_per_attachment",
        vertex_count,
        budget.limits().max_vertices_per_attachment,
        context,
    )?;

    let expected_unweighted = vertex_count
        .checked_mul(2)
        .ok_or_else(|| Error::JsonParse {
            message: format!("{context}: vertex count overflow"),
        })?;

    if raw.len() == expected_unweighted {
        let mut out = Vec::with_capacity(vertex_count);
        for &[x, y] in raw.as_chunks::<2>().0 {
            out.push([x * scale, y * scale]);
        }
        return Ok(MeshVertices::Unweighted(out));
    }

    // `raw` floats were already charged during streaming; charge only the additional per-row Vec
    // header and per-weight struct overhead beyond the 4 raw floats (16 B) per weight.
    budget.charge_elements::<Vec<VertexWeight>>(vertex_count, context)?;
    let weight_delta =
        std::mem::size_of::<VertexWeight>().saturating_sub(4 * std::mem::size_of::<f32>());

    let mut rows: Vec<Vec<VertexWeight>> = Vec::with_capacity(vertex_count);
    let mut i = 0usize;
    let mut total_weights = 0usize;
    while i < raw.len() {
        if rows.len() >= vertex_count {
            return Err(Error::JsonParse {
                message: format!(
                    "{context}: weighted vertex rows exceed declared vertexCount {vertex_count}"
                ),
            });
        }
        let count_f = raw[i];
        i += 1;
        if !count_f.is_finite() || count_f < 0.0 || count_f.fract() != 0.0 {
            return Err(Error::JsonParse {
                message: format!("{context}: invalid weighted vertex bone count {count_f}"),
            });
        }
        let bone_count = count_f as usize;
        let needed = bone_count.checked_mul(4).ok_or_else(|| Error::JsonParse {
            message: format!("{context}: weighted vertex stride overflow"),
        })?;
        if i.checked_add(needed).is_none_or(|end| end > raw.len()) {
            return Err(Error::JsonParse {
                message: format!("{context}: truncated weighted vertex data"),
            });
        }
        total_weights = total_weights.saturating_add(bone_count);
        if weight_delta > 0 {
            budget.charge_bytes(bone_count.saturating_mul(weight_delta), context)?;
        }
        let mut weights = Vec::with_capacity(bone_count);
        for _ in 0..bone_count {
            let bone_f = raw[i];
            let x = raw[i + 1] * scale;
            let y = raw[i + 2] * scale;
            let weight = raw[i + 3];
            i += 4;
            if !bone_f.is_finite() || bone_f < 0.0 || bone_f.fract() != 0.0 {
                return Err(Error::JsonParse {
                    message: format!("{context}: invalid bone index {bone_f} in weighted vertex"),
                });
            }
            weights.push(VertexWeight {
                bone: bone_f as usize,
                x,
                y,
                weight,
            });
        }
        rows.push(weights);
    }

    if rows.len() != vertex_count {
        return Err(Error::JsonParse {
            message: format!(
                "{context}: weighted vertex count {} != expected {vertex_count} (total weights {total_weights})",
                rows.len()
            ),
        });
    }

    Ok(MeshVertices::Weighted(rows))
}

#[expect(
    clippy::too_many_arguments,
    reason = "parses all skins, attachments, constraints, and linked mesh resolution in one pass"
)]
pub(crate) fn parse_skins_and_attachments(
    skins_def: Option<Vec<SkinDef>>,
    data_id: SkeletonDataId,
    _slot_count: usize,
    bone_index: &HashMap<String, usize>,
    slot_index: &HashMap<String, usize>,
    constraints: &ParsedConstraints,
    scale: f32,
    id_alloc: &mut IdAllocator,
    budget: &mut LoadBudget,
) -> Result<ParsedSkins, Error> {
    let skin_defs = skins_def.unwrap_or_default();

    let mut skins: Vec<SkinData> = Vec::with_capacity(skin_defs.len());
    let mut skin_index_map: HashMap<String, usize> = HashMap::with_capacity(skin_defs.len());
    let mut default_skin: Option<usize> = None;
    let mut pending_linked: Vec<PendingLinkedMesh> = Vec::new();

    for skin_def in skin_defs {
        let skin_idx = skins.len();
        let skin_name_arc: Arc<str> = Arc::from(skin_def.name.as_str());
        if skin_def.name == SkeletonData::DEFAULT_SKIN_NAME && default_skin.is_none() {
            default_skin = Some(skin_idx);
        }
        skin_index_map
            .entry(skin_def.name.clone())
            .or_insert(skin_idx);

        let mut skin = SkinData::for_skeleton(Arc::clone(&skin_name_arc), data_id);
        if let Some(color_str) = skin_def.color.as_deref() {
            skin.color =
                parse_hex_color_rgba(color_str, &format!("skin '{}' color", skin_def.name))?;
        }

        // Skin bones.
        skin.bones.reserve(skin_def.bones.len());
        for bone_name in skin_def.bones {
            let idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown bone '{bone_name}' in skin '{}'", skin_def.name),
            })?;
            skin.bones.push(idx);
        }

        // Skin constraints in exact SkeletonJson.cpp order: ik, transform, path, physics, slider.
        let skin_constraint_total = skin_def.ik.len()
            + skin_def.transform.len()
            + skin_def.path.len()
            + skin_def.physics.len()
            + skin_def.slider.len();
        skin.constraints.reserve(skin_constraint_total);
        for name in skin_def.ik {
            let idx = *constraints
                .ik_index
                .get(&name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!("unknown IK constraint '{name}' in skin '{}'", skin_def.name),
                })?;
            skin.constraints
                .push(SkinConstraintEntry::new(SkinConstraintKind::Ik, idx));
        }
        for name in skin_def.transform {
            let idx = *constraints
                .transform_index
                .get(&name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!(
                        "unknown transform constraint '{name}' in skin '{}'",
                        skin_def.name
                    ),
                })?;
            skin.constraints
                .push(SkinConstraintEntry::new(SkinConstraintKind::Transform, idx));
        }
        for name in skin_def.path {
            let idx = *constraints
                .path_index
                .get(&name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!(
                        "unknown path constraint '{name}' in skin '{}'",
                        skin_def.name
                    ),
                })?;
            skin.constraints
                .push(SkinConstraintEntry::new(SkinConstraintKind::Path, idx));
        }
        for name in skin_def.physics {
            let idx = *constraints
                .physics_index
                .get(&name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!(
                        "unknown physics constraint '{name}' in skin '{}'",
                        skin_def.name
                    ),
                })?;
            skin.constraints
                .push(SkinConstraintEntry::new(SkinConstraintKind::Physics, idx));
        }
        for name in skin_def.slider {
            let idx = *constraints
                .slider_index
                .get(&name)
                .ok_or_else(|| Error::JsonParse {
                    message: format!(
                        "unknown slider constraint '{name}' in skin '{}'",
                        skin_def.name
                    ),
                })?;
            skin.constraints
                .push(SkinConstraintEntry::new(SkinConstraintKind::Slider, idx));
        }

        for (slot_name, slot_attachments) in skin_def.attachments {
            let slot_idx = *slot_index.get(&slot_name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown slot '{slot_name}' in skin '{}'", skin_def.name),
            })?;

            for (placeholder, def) in slot_attachments {
                let ctx = format!(
                    "skin '{}', slot '{slot_name}', attachment '{placeholder}'",
                    skin_def.name
                );
                let att_name = def.name.unwrap_or_else(|| placeholder.clone());
                let kind = def.kind.as_deref().unwrap_or("region");
                let att_id = id_alloc.next_attachment_id();

                let attachment = match kind {
                    "region" => {
                        let path = def.path.unwrap_or_else(|| att_name.clone());
                        let sequence = parse_sequence(def.sequence, id_alloc, budget, &ctx)?;
                        let color = def
                            .color
                            .as_deref()
                            .map(|c| parse_hex_color_rgba(c, &ctx))
                            .transpose()?
                            .unwrap_or([1.0, 1.0, 1.0, 1.0]);
                        AttachmentData::Region(RegionAttachmentData {
                            attachment_id: att_id,
                            timeline_attachment_id: att_id,
                            name: att_name,
                            path,
                            sequence,
                            color,
                            timeline_slots: Vec::new(),
                            x: def.x * scale,
                            y: def.y * scale,
                            rotation: def.rotation,
                            scale_x: def.scale_x,
                            scale_y: def.scale_y,
                            width: def.width * scale,
                            height: def.height * scale,
                        })
                    }
                    "boundingbox" => {
                        let vertex_count = def.vertex_count.unwrap_or(0);
                        let vertices =
                            parse_vertices(&def.vertices, vertex_count, scale, budget, &ctx)?;
                        let color = def
                            .color
                            .as_deref()
                            .map(|c| parse_hex_color_rgba(c, &ctx))
                            .transpose()?
                            .unwrap_or(BoundingBoxAttachmentData::DEFAULT_COLOR);
                        AttachmentData::BoundingBox(BoundingBoxAttachmentData {
                            attachment_id: att_id,
                            timeline_attachment_id: att_id,
                            vertex_id: id_alloc.next_vertex_id(),
                            name: att_name,
                            color,
                            vertices,
                            timeline_slots: Vec::new(),
                        })
                    }
                    "mesh" | "linkedmesh" => {
                        let path = def.path.unwrap_or_else(|| att_name.clone());
                        let sequence = parse_sequence(def.sequence, id_alloc, budget, &ctx)?;
                        let color = def
                            .color
                            .as_deref()
                            .map(|c| parse_hex_color_rgba(c, &ctx))
                            .transpose()?
                            .unwrap_or([1.0, 1.0, 1.0, 1.0]);

                        // Spine 4.3 unifies `"mesh"` and `"linkedmesh"` via `"source"`, while
                        // also honoring legacy `"parent"` on `"linkedmesh"`.
                        let linked_source = def.source.or_else(|| {
                            if kind == "linkedmesh" {
                                def.parent
                            } else {
                                None
                            }
                        });

                        if let Some(source_name) = linked_source {
                            let source_slot_index = match def.slot.as_deref() {
                                None => slot_idx,
                                Some(s) => *slot_index.get(s).ok_or_else(|| Error::JsonParse {
                                    message: format!("{ctx}: source mesh slot '{s}' not found"),
                                })?,
                            };
                            let source_skin = def.skin.filter(|s| !s.is_empty());
                            pending_linked.push(PendingLinkedMesh {
                                skin_index: skin_idx,
                                slot_index: slot_idx,
                                placeholder: placeholder.clone(),
                                source_skin,
                                source_slot_index,
                                source_name,
                                inherit_timelines: def.timelines,
                            });
                            AttachmentData::Mesh(MeshAttachmentData {
                                attachment_id: att_id,
                                timeline_attachment_id: att_id,
                                vertex_id: id_alloc.next_vertex_id(),
                                name: att_name,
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
                                width: def.width * scale,
                                height: def.height * scale,
                            })
                        } else {
                            if !def.uvs.len().is_multiple_of(2) {
                                return Err(Error::JsonParse {
                                    message: format!(
                                        "{ctx}: mesh uvs length {} is odd",
                                        def.uvs.len()
                                    ),
                                });
                            }
                            let vertex_count = def.uvs.len() / 2;
                            let vertices =
                                parse_vertices(&def.vertices, vertex_count, scale, budget, &ctx)?;
                            let mut uvs = Vec::with_capacity(vertex_count);
                            for &[u, v] in def.uvs.as_chunks::<2>().0 {
                                uvs.push([u, v]);
                            }

                            AttachmentData::Mesh(MeshAttachmentData {
                                attachment_id: att_id,
                                timeline_attachment_id: att_id,
                                vertex_id: id_alloc.next_vertex_id(),
                                name: att_name,
                                path,
                                timeline_slots: Vec::new(),
                                sequence,
                                color,
                                geometry: Arc::new(MeshGeometry {
                                    vertices,
                                    uvs,
                                    triangles: def.triangles,
                                    hull_length: def.hull << 1,
                                    edges: def.edges,
                                }),
                                width: def.width * scale,
                                height: def.height * scale,
                            })
                        }
                    }
                    "path" => {
                        let vertex_count = def.vertex_count.unwrap_or(0);
                        let vertices =
                            parse_vertices(&def.vertices, vertex_count, scale, budget, &ctx)?;
                        let lengths = def.lengths.into_iter().map(|v| v * scale).collect();
                        let color = def
                            .color
                            .as_deref()
                            .map(|c| parse_hex_color_rgba(c, &ctx))
                            .transpose()?
                            .unwrap_or(PathAttachmentData::DEFAULT_COLOR);
                        AttachmentData::Path(PathAttachmentData {
                            attachment_id: att_id,
                            timeline_attachment_id: att_id,
                            vertex_id: id_alloc.next_vertex_id(),
                            name: att_name,
                            color,
                            vertices,
                            lengths,
                            closed: def.closed,
                            constant_speed: def.constant_speed,
                            timeline_slots: Vec::new(),
                        })
                    }
                    "point" => {
                        let color = def
                            .color
                            .as_deref()
                            .map(|c| parse_hex_color_rgba(c, &ctx))
                            .transpose()?
                            .unwrap_or(PointAttachmentData::DEFAULT_COLOR);
                        AttachmentData::Point(PointAttachmentData {
                            attachment_id: att_id,
                            timeline_attachment_id: att_id,
                            name: att_name,
                            x: def.x * scale,
                            y: def.y * scale,
                            rotation: def.rotation,
                            color,
                            timeline_slots: Vec::new(),
                        })
                    }
                    "clipping" => {
                        let end_slot = match def.end.as_deref() {
                            None => None,
                            Some(end_name) => {
                                Some(*slot_index.get(end_name).ok_or_else(|| Error::JsonParse {
                                    message: format!(
                                        "{ctx}: clipping end slot '{end_name}' not found"
                                    ),
                                })?)
                            }
                        };
                        let vertex_count = def.vertex_count.unwrap_or(0);
                        let vertices =
                            parse_vertices(&def.vertices, vertex_count, scale, budget, &ctx)?;
                        let color = def
                            .color
                            .as_deref()
                            .map(|c| parse_hex_color_rgba(c, &ctx))
                            .transpose()?
                            .unwrap_or(ClippingAttachmentData::DEFAULT_COLOR);
                        AttachmentData::Clipping(ClippingAttachmentData {
                            attachment_id: att_id,
                            timeline_attachment_id: att_id,
                            vertex_id: id_alloc.next_vertex_id(),
                            name: att_name,
                            color,
                            vertices,
                            end_slot,
                            convex: def.convex,
                            inverse: def.inverse,
                            timeline_slots: Vec::new(),
                        })
                    }
                    other => {
                        return Err(Error::JsonParse {
                            message: format!("{ctx}: unsupported attachment type '{other}'"),
                        });
                    }
                };

                skin.set_attachment(slot_idx, placeholder, Arc::new(attachment));
            }
        }

        skins.push(skin);
    }

    // Resolve linked meshes with explicit cycle & depth detection (never relying on empty geometry).
    #[cfg(feature = "binary")]
    let mut linked_mesh_sources = HashMap::new();
    resolve_linked_meshes(
        &mut skins,
        &skin_index_map,
        default_skin,
        &pending_linked,
        budget.limits().max_linked_mesh_depth,
        #[cfg(feature = "binary")]
        &mut linked_mesh_sources,
    )?;

    Ok(ParsedSkins {
        skins,
        skin_index: skin_index_map,
        default_skin,
        #[cfg(feature = "binary")]
        linked_mesh_sources,
    })
}

fn find_attachment_key_in_skin<'a>(
    skin: &'a SkinData,
    slot_index: usize,
    source: &str,
) -> Option<&'a str> {
    let slot_map = skin.attachments.get(&slot_index)?;
    if let Some((key, _)) = slot_map.get_key_value(source) {
        return Some(key.as_str());
    }
    slot_map
        .iter()
        .find(|(_, att)| att.name() == source)
        .map(|(key, _)| key.as_str())
}

fn resolve_source_target(
    skins: &[SkinData],
    skin_index_map: &HashMap<String, usize>,
    default_skin: Option<usize>,
    source_slot_index: usize,
    explicit_skin: Option<&str>,
    source: &str,
) -> Result<(usize, String), Error> {
    if let Some(skin_name) = explicit_skin {
        let &skin_idx = skin_index_map
            .get(skin_name)
            .ok_or_else(|| Error::JsonParse {
                message: format!("linked mesh source skin '{skin_name}' not found"),
            })?;
        let key = find_attachment_key_in_skin(&skins[skin_idx], source_slot_index, source)
            .unwrap_or(source);
        return Ok((skin_idx, key.to_owned()));
    }

    if let Some(def_idx) = default_skin
        && let Some(key) = find_attachment_key_in_skin(&skins[def_idx], source_slot_index, source)
    {
        return Ok((def_idx, key.to_owned()));
    }

    // Support Spine 4.3 `"source": "<skin>/<placeholder>"` path form (longest skin prefix first).
    let mut prefix_matches: Vec<(usize, &str, &str)> = skins
        .iter()
        .enumerate()
        .filter_map(|(idx, skin)| {
            let skin_name = skin.name();
            source
                .strip_prefix(skin_name)
                .and_then(|rest| rest.strip_prefix('/'))
                .map(|att_name| (idx, skin_name, att_name))
        })
        .collect();
    prefix_matches.sort_unstable_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.1.cmp(b.1)));
    for (skin_idx, _, att_name) in prefix_matches {
        if let Some(key) =
            find_attachment_key_in_skin(&skins[skin_idx], source_slot_index, att_name)
        {
            return Ok((skin_idx, key.to_owned()));
        }
    }

    // Fallback: match attachment internal `name` across skins in slot.
    for (skin_idx, skin) in skins.iter().enumerate() {
        if let Some(key) = find_attachment_key_in_skin(skin, source_slot_index, source) {
            return Ok((skin_idx, key.to_owned()));
        }
    }

    match default_skin {
        Some(def_idx) => Ok((def_idx, source.to_owned())),
        None => Err(Error::JsonParse {
            message: format!(
                "linked mesh source '{source}' not found and skeleton has no default skin"
            ),
        }),
    }
}

fn resolve_linked_meshes(
    skins: &mut [SkinData],
    skin_index_map: &HashMap<String, usize>,
    default_skin: Option<usize>,
    pending: &[PendingLinkedMesh],
    max_depth: usize,
    #[cfg(feature = "binary")] linked_sources: &mut HashMap<u32, crate::LinkedMeshSource>,
) -> Result<(), Error> {
    crate::codec::resolve_linked_meshes(
        skins,
        pending,
        max_depth,
        crate::codec::LinkedMeshFormat {
            label: "",
            make_parse_err: |message| Error::JsonParse { message },
        },
        #[cfg(feature = "binary")]
        linked_sources,
        |p| crate::codec::PendingLinkedMeshItem {
            skin_index: p.skin_index,
            slot_index: p.slot_index,
            placeholder: p.placeholder.clone(),
            source_slot_index: p.source_slot_index,
            inherit_timelines: p.inherit_timelines,
        },
        |skins, p| {
            resolve_source_target(
                skins,
                skin_index_map,
                default_skin,
                p.source_slot_index,
                p.source_skin.as_deref(),
                p.source_name.as_str(),
            )
        },
    )
}

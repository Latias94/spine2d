use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;
use serde::Deserialize;

use crate::{
    AttachmentData, BoundingBoxAttachmentData, ClippingAttachmentData, Error, IdAllocator,
    LoadBudget, MeshAttachmentData, MeshGeometry, MeshVertices, PathAttachmentData,
    PointAttachmentData, RegionAttachmentData, SequenceDef, SkeletonData, SkeletonDataId,
    SkinConstraintEntry, SkinConstraintKind, SkinData, VertexWeight,
};

use super::constraints::ParsedConstraints;
use super::{default_one, default_true, parse_hex_color_rgba};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum SkinsDef {
    Map(IndexMap<String, IndexMap<String, IndexMap<String, AttachmentDef>>>),
    Array(Vec<SkinDef>),
}

#[derive(Debug, Deserialize)]
pub(crate) struct SkinDef {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub attachments: IndexMap<String, IndexMap<String, AttachmentDef>>,
    #[serde(default)]
    pub bones: Vec<String>,
    #[serde(default)]
    pub ik: Vec<String>,
    #[serde(default)]
    pub transform: Vec<String>,
    #[serde(default)]
    pub path: Vec<String>,
    #[serde(default)]
    pub physics: Vec<String>,
    #[serde(default)]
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

#[derive(Debug, Deserialize)]
pub(crate) struct AttachmentDef {
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub sequence: Option<AttachmentSequenceDef>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "default_one", rename = "scaleX")]
    pub scale_x: f32,
    #[serde(default = "default_one", rename = "scaleY")]
    pub scale_y: f32,
    #[serde(default)]
    pub width: f32,
    #[serde(default)]
    pub height: f32,
    #[serde(default)]
    pub uvs: Vec<f32>,
    #[serde(default)]
    pub triangles: Vec<u32>,
    #[serde(default)]
    pub vertices: Vec<f32>,
    #[serde(default, rename = "vertexCount")]
    pub vertex_count: Option<usize>,
    #[serde(default)]
    pub hull: usize,
    #[serde(default)]
    pub edges: Vec<u32>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub skin: Option<String>,
    #[serde(default)]
    pub slot: Option<String>,
    #[serde(default = "default_true", alias = "deform")]
    pub timelines: bool,
    #[serde(default)]
    pub closed: bool,
    #[serde(default = "default_true", rename = "constantSpeed")]
    pub constant_speed: bool,
    #[serde(default)]
    pub lengths: Vec<f32>,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub convex: bool,
    #[serde(default)]
    pub inverse: bool,
}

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
    if seq.count == 0 {
        return Err(Error::Validation {
            message: format!("{context}: sequence count must be >= 1"),
        });
    }
    budget.check_count(
        "max_sequence_count",
        seq.count,
        budget.limits().max_sequence_count,
        context,
    )?;
    budget.check_count(
        "max_sequence_digits",
        seq.digits,
        budget.limits().max_sequence_digits,
        context,
    )?;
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
        budget.charge_elements::<[f32; 2]>(vertex_count, context)?;
        let mut out = Vec::with_capacity(vertex_count);
        for &[x, y] in raw.as_chunks::<2>().0 {
            out.push([x * scale, y * scale]);
        }
        return Ok(MeshVertices::Unweighted(out));
    }

    budget.charge_elements::<Vec<VertexWeight>>(vertex_count, context)?;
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
        budget.charge_elements::<VertexWeight>(bone_count, context)?;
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
    skins_def: Option<SkinsDef>,
    data_id: SkeletonDataId,
    _slot_count: usize,
    bone_index: &HashMap<String, usize>,
    slot_index: &HashMap<String, usize>,
    constraints: &ParsedConstraints,
    scale: f32,
    id_alloc: &mut IdAllocator,
    budget: &mut LoadBudget,
) -> Result<ParsedSkins, Error> {
    let skin_defs: Vec<SkinDef> = match skins_def {
        None => Vec::new(),
        Some(SkinsDef::Array(arr)) => arr,
        Some(SkinsDef::Map(map)) => map
            .into_iter()
            .map(|(name, attachments)| SkinDef {
                name,
                color: None,
                attachments,
                bones: Vec::new(),
                ik: Vec::new(),
                transform: Vec::new(),
                path: Vec::new(),
                physics: Vec::new(),
                slider: Vec::new(),
            })
            .collect(),
    };

    budget.check_count(
        "max_skins",
        skin_defs.len(),
        budget.limits().max_skins,
        "json skins",
    )?;
    budget.charge_elements::<SkinData>(skin_defs.len(), "json skins")?;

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
        for bone_name in skin_def.bones {
            let idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown bone '{bone_name}' in skin '{}'", skin_def.name),
            })?;
            skin.bones.push(idx);
        }

        // Skin constraints in exact SkeletonJson.cpp order: ik, transform, path, physics, slider.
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

        let mut attachment_count = 0usize;
        for (slot_name, slot_attachments) in skin_def.attachments {
            let slot_idx = *slot_index.get(&slot_name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown slot '{slot_name}' in skin '{}'", skin_def.name),
            })?;
            if !slot_attachments.is_empty() && !skin.attachments.contains_key(&slot_idx) {
                budget.charge_bytes(
                    std::mem::size_of::<IndexMap<String, Arc<AttachmentData>>>(),
                    &format!("skin '{}' slot bucket", skin_def.name),
                )?;
            }

            for (placeholder, def) in slot_attachments {
                attachment_count += 1;
                budget.check_count(
                    "max_attachments_per_skin",
                    attachment_count,
                    budget.limits().max_attachments_per_skin,
                    &format!("skin '{}'", skin_def.name),
                )?;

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
                            budget.charge_elements::<[f32; 2]>(vertex_count, &ctx)?;
                            let mut uvs = Vec::with_capacity(vertex_count);
                            for &[u, v] in def.uvs.as_chunks::<2>().0 {
                                uvs.push([u, v]);
                            }
                            budget.charge_elements::<u32>(def.triangles.len(), &ctx)?;
                            budget.charge_elements::<u32>(def.edges.len(), &ctx)?;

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
                        budget.charge_elements::<f32>(def.lengths.len(), &ctx)?;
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
    resolve_linked_meshes(
        &mut skins,
        &skin_index_map,
        default_skin,
        &pending_linked,
        budget.limits().max_linked_mesh_depth,
    )?;

    Ok(ParsedSkins {
        skins,
        skin_index: skin_index_map,
        default_skin,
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
) -> Result<(), Error> {
    if pending.is_empty() {
        return Ok(());
    }

    let mut pending_lookup: HashMap<(usize, usize, &str), usize> =
        HashMap::with_capacity(pending.len());
    for (i, p) in pending.iter().enumerate() {
        pending_lookup.insert((p.skin_index, p.slot_index, p.placeholder.as_str()), i);
    }

    let mut resolved_depth = vec![0usize; pending.len()];
    let mut chain = Vec::new();

    for start in 0..pending.len() {
        if resolved_depth[start] > 0 {
            continue;
        }
        chain.clear();
        let mut cur = start;
        let mut base_depth = 0usize;
        loop {
            if chain.contains(&cur) {
                return Err(Error::Validation {
                    message: format!(
                        "linked mesh cycle detected involving '{}'",
                        pending[cur].placeholder
                    ),
                });
            }
            chain.push(cur);
            if chain.len() > max_depth {
                return Err(Error::LimitExceeded {
                    limit: "max_linked_mesh_depth",
                    actual: chain.len(),
                    max: max_depth,
                    context: format!("linked mesh '{}'", pending[cur].placeholder),
                });
            }
            let p = &pending[cur];
            let (src_skin_idx, src_key) = resolve_source_target(
                skins,
                skin_index_map,
                default_skin,
                p.source_slot_index,
                p.source_skin.as_deref(),
                p.source_name.as_str(),
            )?;
            if let Some(&next) =
                pending_lookup.get(&(src_skin_idx, p.source_slot_index, src_key.as_str()))
            {
                if resolved_depth[next] == 0 {
                    cur = next;
                    continue;
                }
                base_depth = resolved_depth[next];
                let total_depth = chain.len() + base_depth;
                if total_depth > max_depth {
                    return Err(Error::LimitExceeded {
                        limit: "max_linked_mesh_depth",
                        actual: total_depth,
                        max: max_depth,
                        context: format!("linked mesh '{}'", pending[start].placeholder),
                    });
                }
            }
            break;
        }

        // Unwind from root-most linked mesh toward leaf so each link inherits resolved geometry
        // while keeping direct source object ID as timeline_attachment_id (SkeletonJson.cpp:569).
        for (step, &p_idx) in chain.iter().rev().enumerate() {
            let p = &pending[p_idx];
            let (src_skin_idx, src_key) = resolve_source_target(
                skins,
                skin_index_map,
                default_skin,
                p.source_slot_index,
                p.source_skin.as_deref(),
                p.source_name.as_str(),
            )?;

            let (geometry, width, height, src_object_id) = {
                let src_att = skins[src_skin_idx]
                    .attachment(p.source_slot_index, &src_key)
                    .ok_or_else(|| Error::JsonParse {
                        message: format!(
                            "linked mesh '{}' source '{}' not found in skin '{}' slot {}",
                            p.placeholder,
                            p.source_name,
                            skins[src_skin_idx].name(),
                            p.source_slot_index
                        ),
                    })?;
                let AttachmentData::Mesh(src_mesh) = src_att else {
                    return Err(Error::JsonParse {
                        message: format!(
                            "linked mesh '{}' source '{}' is not a mesh attachment",
                            p.placeholder, p.source_name
                        ),
                    });
                };
                (
                    Arc::clone(&src_mesh.geometry),
                    src_mesh.width,
                    src_mesh.height,
                    src_mesh.attachment_id,
                )
            };

            // Named deviation U5 (spine-libgdx f83b75ea9) & SkeletonJson.cpp:572-582:
            // record cross-slot linked mesh slots on the timeline source mesh.
            if p.inherit_timelines
                && p.slot_index != p.source_slot_index
                && let Some(slot_map) = skins[src_skin_idx]
                    .attachments
                    .get_mut(&p.source_slot_index)
                && let Some(src_arc) = slot_map.get_mut(&src_key)
                && let AttachmentData::Mesh(src_mesh) = Arc::make_mut(src_arc)
                && !src_mesh.timeline_slots.contains(&p.slot_index)
            {
                src_mesh.timeline_slots.push(p.slot_index);
            }

            if let Some(slot_map) = skins[p.skin_index].attachments.get_mut(&p.slot_index)
                && let Some(dst_arc) = slot_map.get_mut(&p.placeholder)
                && let AttachmentData::Mesh(dst_mesh) = Arc::make_mut(dst_arc)
            {
                dst_mesh.geometry = geometry;
                dst_mesh.width = width;
                dst_mesh.height = height;
                if p.inherit_timelines {
                    dst_mesh.timeline_attachment_id = src_object_id;
                } else {
                    dst_mesh.timeline_attachment_id = dst_mesh.attachment_id;
                }
            }

            resolved_depth[p_idx] = base_depth + step + 1;
        }
    }

    Ok(())
}

use std::collections::HashMap;

use indexmap::IndexMap;

use crate::{
    Animation, AttachmentData, BlendMode, BoneTimeline, Curve, DeformTimeline,
    DrawOrderFolderTimeline, DrawOrderTimeline, Error, EventTimeline, FloatFrame,
    IkConstraintTimeline, Inherit, MeshAttachmentData, MeshVertices, PathConstraintTimeline,
    PhysicsConstraintTimeline, PositionMode, RotateMode, ScaleYMode, SequenceDef, SequenceMode,
    SequenceTimeline, SkeletonData, SkinConstraintKind, SkinData, SpacingMode, Timeline,
    TransformConstraintTimeline, TransformProperty, export_version,
};

use super::writer::{
    BinaryOutput, CurveGroupKind, StringTable, classify_curve_group, color_to_rgb888,
    color_to_rgba8888, encode_header_hash, float_to_u8, linear_as_bezier,
};

const CONSTRAINT_IK: u8 = 0;
const CONSTRAINT_PATH: u8 = 1;
const CONSTRAINT_TRANSFORM: u8 = 2;
const CONSTRAINT_PHYSICS: u8 = 3;
const CONSTRAINT_SLIDER: u8 = 4;

const ATTACHMENT_REGION: u8 = 0;
const ATTACHMENT_BOUNDINGBOX: u8 = 1;
const ATTACHMENT_MESH: u8 = 2;
const ATTACHMENT_LINKEDMESH: u8 = 3;
const ATTACHMENT_PATH: u8 = 4;
const ATTACHMENT_POINT: u8 = 5;
const ATTACHMENT_CLIPPING: u8 = 6;

const SLOT_ATTACHMENT: u8 = 0;
const SLOT_RGBA: u8 = 1;
const SLOT_RGB: u8 = 2;
const SLOT_RGBA2: u8 = 3;
const SLOT_RGB2: u8 = 4;
const SLOT_ALPHA: u8 = 5;

const BONE_ROTATE: u8 = 0;
const BONE_TRANSLATE: u8 = 1;
const BONE_TRANSLATEX: u8 = 2;
const BONE_TRANSLATEY: u8 = 3;
const BONE_SCALE: u8 = 4;
const BONE_SCALEX: u8 = 5;
const BONE_SCALEY: u8 = 6;
const BONE_SHEAR: u8 = 7;
const BONE_SHEARX: u8 = 8;
const BONE_SHEARY: u8 = 9;
const BONE_INHERIT: u8 = 10;

const PATH_POSITION: u8 = 0;
const PATH_SPACING: u8 = 1;
const PATH_MIX: u8 = 2;

const PHYSICS_INERTIA: u8 = 0;
const PHYSICS_STRENGTH: u8 = 1;
const PHYSICS_DAMPING: u8 = 2;
const PHYSICS_MASS: u8 = 4;
const PHYSICS_WIND: u8 = 5;
const PHYSICS_GRAVITY: u8 = 6;
const PHYSICS_MIX: u8 = 7;
const PHYSICS_RESET: u8 = 8;

const SLIDER_TIME: u8 = 0;
const SLIDER_MIX: u8 = 1;

const ATTACHMENT_DEFORM: u8 = 0;
const ATTACHMENT_SEQUENCE: u8 = 1;

const DEFAULT_EXPORT_VERSION: &str = "4.3.00";
const MAX_SEQUENCE_INDEX: i32 = 134_217_727;
const MIN_SEQUENCE_INDEX: i32 = -134_217_728;

/// Options controlling Spine 4.3 binary `.skel` encoding via
/// [`SkeletonData::to_skel_bytes_with_options`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SkelEncodeOptions {
    /// Controls whether nonessential editor metadata (colors, icons, mesh edges/dimensions, fps,
    /// image/audio paths) is written into the `.skel` stream.
    ///
    /// - `None` (default): preserves the source skeleton's `nonessential` flag (`true` for JSON
    ///   exports and nonessential `.skel` exports, `false` for compact `.skel` exports).
    /// - `Some(false)`: emits the smallest runtime-only `.skel` payload.
    /// - `Some(true)`: includes all editor metadata.
    pub nonessential: Option<bool>,
    /// Spatial scale divisor applied to exported coordinates (must be finite and `> 0.0`).
    ///
    /// Defaults to `1.0`, encoding coordinates at the skeleton's current scale. If the skeleton
    /// was loaded with scale `s`, encoding with `scale: s` reverses that scale factor so reloading
    /// at scale `s` recovers the same world coordinates.
    pub scale: f32,
}

impl Default for SkelEncodeOptions {
    fn default() -> Self {
        Self {
            nonessential: None,
            scale: 1.0,
        }
    }
}

impl SkelEncodeOptions {
    /// Preset for compact runtime-only `.skel` output (`nonessential = Some(false)`, `scale = 1.0`).
    pub const fn compact() -> Self {
        Self {
            nonessential: Some(false),
            scale: 1.0,
        }
    }

    /// Overrides whether nonessential editor metadata is written.
    pub const fn with_nonessential(mut self, nonessential: bool) -> Self {
        self.nonessential = Some(nonessential);
        self
    }

    /// Sets the spatial scale divisor applied to exported coordinates.
    pub const fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }
}

fn encode_err(msg: impl Into<String>) -> Error {
    Error::BinaryEncode {
        message: msg.into(),
    }
}

fn scale_f32(value: f32, inv_scale: f32, context: &str) -> Result<f32, Error> {
    let scaled = value * inv_scale;
    if !scaled.is_finite() {
        return Err(encode_err(format!(
            "{context}: value {value} overflows f32 after dividing by scale"
        )));
    }
    Ok(scaled)
}

fn encode_inherit(inherit: Inherit) -> u8 {
    match inherit {
        Inherit::Normal => 0,
        Inherit::OnlyTranslation => 1,
        Inherit::NoRotationOrReflection => 2,
        Inherit::NoScale => 3,
        Inherit::NoScaleOrReflection => 4,
    }
}

fn encode_blend_mode(blend: BlendMode) -> u32 {
    match blend {
        BlendMode::Normal => 0,
        BlendMode::Additive => 1,
        BlendMode::Multiply => 2,
        BlendMode::Screen => 3,
    }
}

fn encode_scale_y_mode(mode: ScaleYMode) -> u8 {
    match mode {
        ScaleYMode::None => 0,
        ScaleYMode::Uniform => 1,
        ScaleYMode::Volume => 2,
    }
}

fn encode_spacing_mode(mode: SpacingMode) -> u8 {
    match mode {
        SpacingMode::Length => 0,
        SpacingMode::Fixed => 1,
        SpacingMode::Percent => 2,
        SpacingMode::Proportional => 3,
    }
}

fn encode_rotate_mode(mode: RotateMode) -> u8 {
    match mode {
        RotateMode::Tangent => 0,
        RotateMode::Chain => 1,
        RotateMode::ChainScale => 2,
    }
}

fn encode_transform_property(prop: TransformProperty) -> u8 {
    match prop {
        TransformProperty::Rotate => 0,
        TransformProperty::X => 1,
        TransformProperty::Y => 2,
        TransformProperty::ScaleX => 3,
        TransformProperty::ScaleY => 4,
        TransformProperty::ShearY => 5,
    }
}

fn encode_sequence_mode(mode: SequenceMode) -> i32 {
    match mode {
        SequenceMode::Hold => 0,
        SequenceMode::Once => 1,
        SequenceMode::Loop => 2,
        SequenceMode::PingPong => 3,
        SequenceMode::OnceReverse => 4,
        SequenceMode::LoopReverse => 5,
        SequenceMode::PingPongReverse => 6,
    }
}

struct SkinWirePlan {
    default_skin_old_idx: Option<usize>,
    default_has_attachments: bool,
    named_skin_old_indices: Vec<usize>,
    old_to_wire: Vec<Option<usize>>,
    name_to_wire: HashMap<String, usize>,
    wire_order_pos: HashMap<u32, usize>,
}

impl SkinWirePlan {
    fn build(data: &SkeletonData) -> Result<Self, Error> {
        let default_skin_old_idx = data.default_skin;
        let default_has_attachments = if let Some(def_idx) = default_skin_old_idx {
            let skin = &data.skins[def_idx];
            if skin.name() != SkeletonData::DEFAULT_SKIN_NAME {
                return Err(encode_err(format!(
                    "default skin '{}' must be named '{}' in Spine 4.3 .skel",
                    skin.name(),
                    SkeletonData::DEFAULT_SKIN_NAME
                )));
            }
            if !skin.bones.is_empty() || !skin.constraints.is_empty() {
                return Err(encode_err(format!(
                    "default skin '{}' cannot carry skin bones or constraints in Spine 4.3 .skel",
                    skin.name()
                )));
            }
            skin.attachments.values().any(|bucket| !bucket.is_empty())
        } else {
            false
        };

        let mut old_to_wire = vec![None; data.skins.len()];
        let mut name_to_wire = HashMap::with_capacity(data.skins.len());
        let mut named_skin_old_indices = Vec::new();
        let mut next_wire = 0usize;

        if let Some(def_idx) = default_skin_old_idx
            && default_has_attachments
        {
            old_to_wire[def_idx] = Some(0);
            name_to_wire.insert(data.skins[def_idx].name().to_owned(), 0);
            next_wire = 1;
        }

        for (old_idx, skin) in data.skins.iter().enumerate() {
            if Some(old_idx) == default_skin_old_idx {
                continue;
            }
            old_to_wire[old_idx] = Some(next_wire);
            name_to_wire
                .entry(skin.name().to_owned())
                .or_insert(next_wire);
            named_skin_old_indices.push(old_idx);
            next_wire += 1;
        }

        let mut wire_order_pos = HashMap::new();
        let mut ordinal = 0usize;
        let mut record_skin = |skin: &SkinData| {
            let mut slot_indices: Vec<usize> = skin.attachments.keys().copied().collect();
            slot_indices.sort_unstable();
            for slot_idx in slot_indices {
                if let Some(bucket) = skin.attachments.get(&slot_idx) {
                    for att in bucket.values() {
                        if let AttachmentData::Mesh(m) = att.as_ref() {
                            wire_order_pos.insert(m.attachment_id, ordinal);
                            ordinal += 1;
                        }
                    }
                }
            }
        };
        if let Some(def_idx) = default_skin_old_idx
            && default_has_attachments
        {
            record_skin(&data.skins[def_idx]);
        }
        for &old_idx in &named_skin_old_indices {
            record_skin(&data.skins[old_idx]);
        }

        Ok(Self {
            default_skin_old_idx,
            default_has_attachments,
            named_skin_old_indices,
            old_to_wire,
            name_to_wire,
            wire_order_pos,
        })
    }

    fn resolve_linked_target<'a>(
        &self,
        data: &'a SkeletonData,
        mesh: &'a MeshAttachmentData,
    ) -> Result<Option<(usize, usize, &'a str, bool)>, Error> {
        let Some(first_src) = data.linked_mesh_sources.get(&mesh.attachment_id) else {
            return Ok(None);
        };
        let mut cur_src = first_src;
        let inherit = first_src.inherit_timelines;
        let max_hops = data.linked_mesh_sources.len().saturating_add(1);
        for _ in 0..max_hops {
            let Some(wire_skin_idx) = self.old_to_wire.get(cur_src.skin_index).copied().flatten()
            else {
                return Ok(None);
            };
            let Some(AttachmentData::Mesh(target_mesh)) = data.skins[cur_src.skin_index]
                .attachment(cur_src.slot_index, cur_src.placeholder.as_ref())
            else {
                return Ok(None);
            };
            if let Some(parent_src) = data.linked_mesh_sources.get(&target_mesh.attachment_id) {
                if !inherit {
                    // When not inheriting timelines, flatten chained linked meshes to their root
                    // non-linked mesh so official single-pass Spine .skel decoders always observe
                    // populated geometry regardless of skin emission order.
                    cur_src = parent_src;
                    continue;
                }
                // Official `SkeletonBinary.cpp` binds `timelineAttachment` to the direct source
                // and resolves linked meshes in single-pass wire order. If the direct source is
                // itself a linked mesh emitted AFTER `mesh`, official decoders copy empty geometry.
                let self_pos = self.wire_order_pos.get(&mesh.attachment_id).copied();
                let target_pos = self.wire_order_pos.get(&target_mesh.attachment_id).copied();
                if let (Some(sp), Some(tp)) = (self_pos, target_pos)
                    && tp > sp
                {
                    return Err(encode_err(format!(
                        "linked mesh '{}' inherits timelines from linked mesh '{}' that appears later in .skel wire order",
                        mesh.name, target_mesh.name
                    )));
                }
            }
            return Ok(Some((
                wire_skin_idx,
                cur_src.slot_index,
                cur_src.placeholder.as_ref(),
                inherit,
            )));
        }
        Err(encode_err(format!(
            "linked mesh '{}' has cyclic linked_mesh_sources metadata",
            mesh.name
        )))
    }
}

fn intern_skin_strings<'a>(
    strings: &mut StringTable<'a>,
    data: &'a SkeletonData,
    skin: &'a SkinData,
    skin_plan: &SkinWirePlan,
) -> Result<(), Error> {
    for bucket in skin.attachments.values() {
        for (placeholder, att) in bucket {
            strings.intern(placeholder.as_str());
            let name = att.name();
            if name != placeholder.as_str() {
                strings.intern(name);
            }
            match att.as_ref() {
                AttachmentData::Region(r) => {
                    if r.path != r.name {
                        strings.intern(r.path.as_str());
                    }
                }
                AttachmentData::Mesh(m) => {
                    if m.path != m.name {
                        strings.intern(m.path.as_str());
                    }
                    if let Some((_, _, src_placeholder, _)) =
                        skin_plan.resolve_linked_target(data, m)?
                    {
                        strings.intern(src_placeholder);
                    }
                }
                AttachmentData::Point(_)
                | AttachmentData::Path(_)
                | AttachmentData::BoundingBox(_)
                | AttachmentData::Clipping(_) => {}
            }
        }
    }
    Ok(())
}

pub(crate) fn encode_binary_skeleton(
    data: &SkeletonData,
    options: SkelEncodeOptions,
) -> Result<Vec<u8>, Error> {
    if !options.scale.is_finite() || options.scale <= 0.0 {
        return Err(Error::InvalidValue {
            message: format!(
                "skeleton encode scale {} must be finite and > 0",
                options.scale
            ),
        });
    }
    let inv_scale = 1.0 / options.scale;
    if !inv_scale.is_finite() {
        return Err(Error::InvalidValue {
            message: format!(
                "skeleton encode scale {} inverse is non-finite",
                options.scale
            ),
        });
    }

    data.validate()?;

    let version = data
        .spine_version
        .as_deref()
        .unwrap_or(DEFAULT_EXPORT_VERSION);
    export_version::validate_spine_version(version, |value| Error::BinarySpineVersion { value })?;
    let nonessential = options.nonessential.unwrap_or(data.nonessential);

    // Wire bone hierarchy constraint: bone 0 is the sole root and every bone i > 0 has parent < i.
    if let Some(first) = data.bones.first()
        && first.parent.is_some()
    {
        return Err(encode_err(format!(
            "bone 0 ('{}') must be a root bone with no parent for .skel encoding",
            first.name
        )));
    }
    for (i, bone) in data.bones.iter().enumerate().skip(1) {
        match bone.parent {
            Some(parent) if parent < i => {}
            Some(parent) => {
                return Err(encode_err(format!(
                    "bone {i} ('{}') references non-preceding parent {parent}; .skel requires parent < index",
                    bone.name
                )));
            }
            None => {
                return Err(encode_err(format!(
                    "bone {i} ('{}') has no parent; .skel only supports a single root bone at index 0",
                    bone.name
                )));
            }
        }
    }

    // Build unified constraint ordering & index lookup.
    let unified_constraints = data.ordered_constraint_entries();
    let mut unified_map: HashMap<(SkinConstraintKind, usize), usize> =
        HashMap::with_capacity(unified_constraints.len());
    for (wire_idx, &entry) in unified_constraints.iter().enumerate() {
        unified_map.insert((entry.kind, entry.index), wire_idx);
    }

    let skin_plan = SkinWirePlan::build(data)?;

    // Build interned string table covering all 7 `readStringRef` sites.
    let mut strings = StringTable::new();
    for slot in &data.slots {
        if let Some(att) = slot.attachment_name() {
            strings.intern(att);
        }
    }
    if let Some(def_idx) = skin_plan.default_skin_old_idx
        && skin_plan.default_has_attachments
    {
        intern_skin_strings(&mut strings, data, &data.skins[def_idx], &skin_plan)?;
    }
    for &old_idx in &skin_plan.named_skin_old_indices {
        intern_skin_strings(&mut strings, data, &data.skins[old_idx], &skin_plan)?;
    }
    for anim in &data.animations {
        for tl in anim.timelines() {
            match tl {
                Timeline::SlotAttachment(t) if !t.frames.is_empty() => {
                    for f in &t.frames {
                        if let Some(name) = f.name.as_deref() {
                            strings.intern(name);
                        }
                    }
                }
                Timeline::Deform(t) if !t.frames.is_empty() => {
                    strings.intern(t.attachment.as_ref());
                }
                Timeline::Sequence(t) if !t.frames.is_empty() => {
                    strings.intern(t.attachment.as_ref());
                }
                _ => {}
            }
        }
    }

    let mut out = BinaryOutput::with_capacity(4096);

    // 1. Header.
    out.write_i64_be(encode_header_hash(&data.hash));
    out.write_string(Some(version), "header.version")?;
    out.write_f32_be(data.x);
    out.write_f32_be(data.y);
    out.write_f32_be(data.width);
    out.write_f32_be(data.height);
    out.write_f32_be(scale_f32(
        data.reference_scale,
        inv_scale,
        "header.referenceScale",
    )?);
    out.write_bool(nonessential);
    if nonessential {
        out.write_f32_be(data.fps);
        out.write_optional_string(&data.images_path, "header.imagesPath")?;
        out.write_optional_string(&data.audio_path, "header.audioPath")?;
    }

    // 2. String table.
    out.write_count(strings.len(), "strings")?;
    for s in strings.iter() {
        out.write_string(Some(s), "strings.entry")?;
    }

    // 3. Bones.
    out.write_count(data.bones.len(), "bones")?;
    for (i, bone) in data.bones.iter().enumerate() {
        let ctx = format!("bone '{}'", bone.name);
        out.write_string(Some(&bone.name), &ctx)?;
        if i > 0 {
            out.write_count(bone.parent.expect("validated parent"), &ctx)?;
        }
        out.write_f32_be(bone.rotation);
        out.write_f32_be(scale_f32(bone.x, inv_scale, &ctx)?);
        out.write_f32_be(scale_f32(bone.y, inv_scale, &ctx)?);
        out.write_f32_be(bone.scale_x);
        out.write_f32_be(bone.scale_y);
        out.write_f32_be(bone.shear_x);
        out.write_f32_be(bone.shear_y);
        out.write_u8(encode_inherit(bone.inherit));
        out.write_f32_be(scale_f32(bone.length, inv_scale, &ctx)?);
        out.write_bool(bone.skin_required);
        if nonessential {
            out.write_u32_be(color_to_rgba8888(bone.color));
            out.write_optional_string(&bone.icon, &ctx)?;
            out.write_f32_be(bone.icon_size);
            out.write_f32_be(bone.icon_rotation);
            out.write_bool(bone.visible);
        }
    }

    // 4. Slots.
    out.write_count(data.slots.len(), "slots")?;
    for slot in &data.slots {
        let ctx = format!("slot '{}'", slot.name);
        out.write_string(Some(&slot.name), &ctx)?;
        out.write_count(slot.bone, &ctx)?;
        out.write_u32_be(color_to_rgba8888(slot.setup_pose.color));
        if slot.setup_pose.has_dark {
            out.write_i32_be(color_to_rgb888(slot.setup_pose.dark_color) as i32);
        } else {
            out.write_i32_be(-1);
        }
        out.write_string_ref(slot.attachment_name(), &strings, &ctx)?;
        out.write_varint_u32(encode_blend_mode(slot.blend));
        if nonessential {
            out.write_bool(slot.visible);
        }
    }

    // 5. Constraints in unified order.
    out.write_count(unified_constraints.len(), "constraints")?;
    let mut slider_anim_indices: Vec<usize> = Vec::with_capacity(data.slider_constraints.len());
    for &entry in unified_constraints.iter() {
        match entry.kind {
            SkinConstraintKind::Ik => {
                let ik = &data.ik_constraints[entry.index];
                let ctx = format!("ik constraint '{}'", ik.name);
                out.write_string(Some(&ik.name), &ctx)?;
                out.write_u8(CONSTRAINT_IK);
                out.write_count(ik.bones.len(), &ctx)?;
                for &b in &ik.bones {
                    out.write_count(b, &ctx)?;
                }
                out.write_count(ik.target, &ctx)?;
                let mut flags = 0u8;
                if ik.skin_required {
                    flags |= 1;
                }
                if ik.scale_y_mode != ScaleYMode::None {
                    flags |= 2;
                }
                if ik.bend_direction < 0 {
                    flags |= 4;
                }
                if ik.compress {
                    flags |= 8;
                }
                if ik.stretch {
                    flags |= 16;
                }
                let write_mix_f32 = if ik.mix == 0.0 {
                    false
                } else if ik.mix == 1.0 {
                    flags |= 32;
                    false
                } else {
                    flags |= 32 | 64;
                    true
                };
                if ik.softness != 0.0 {
                    flags |= 128;
                }
                out.write_u8(flags);
                if (flags & 2) != 0 {
                    out.write_u8(encode_scale_y_mode(ik.scale_y_mode));
                }
                if write_mix_f32 {
                    out.write_f32_be(ik.mix);
                }
                if (flags & 128) != 0 {
                    out.write_f32_be(scale_f32(ik.softness, inv_scale, &ctx)?);
                }
            }
            SkinConstraintKind::Transform => {
                let tc = &data.transform_constraints[entry.index];
                let ctx = format!("transform constraint '{}'", tc.name);
                if tc.properties.len() > 7 {
                    return Err(encode_err(format!(
                        "{ctx}: properties count {} exceeds 3-bit wire maximum 7",
                        tc.properties.len()
                    )));
                }
                out.write_string(Some(&tc.name), &ctx)?;
                out.write_u8(CONSTRAINT_TRANSFORM);
                out.write_count(tc.bones.len(), &ctx)?;
                for &b in &tc.bones {
                    out.write_count(b, &ctx)?;
                }
                out.write_count(tc.source, &ctx)?;
                let mut flags = (tc.properties.len() as u8) << 5;
                if tc.skin_required {
                    flags |= 1;
                }
                if tc.local_source {
                    flags |= 2;
                }
                if tc.local_target {
                    flags |= 4;
                }
                if tc.additive {
                    flags |= 8;
                }
                if tc.clamp {
                    flags |= 16;
                }
                out.write_u8(flags);
                for fp in &tc.properties {
                    if fp.to.len() > i8::MAX as usize {
                        return Err(encode_err(format!(
                            "{ctx}: transform property to_count {} exceeds signed byte limit (127)",
                            fp.to.len()
                        )));
                    }
                    let from_scale =
                        crate::codec::transform_property_scale(fp.property, options.scale);
                    out.write_u8(encode_transform_property(fp.property));
                    out.write_f32_be(scale_f32(fp.offset, 1.0 / from_scale, &ctx)?);
                    out.write_u8(fp.to.len() as u8);
                    for tp in &fp.to {
                        let to_scale =
                            crate::codec::transform_property_scale(tp.property, options.scale);
                        out.write_u8(encode_transform_property(tp.property));
                        out.write_f32_be(scale_f32(tp.offset, 1.0 / to_scale, &ctx)?);
                        out.write_f32_be(scale_f32(tp.max, 1.0 / to_scale, &ctx)?);
                        out.write_f32_be(scale_f32(tp.scale, from_scale / to_scale, &ctx)?);
                    }
                }
                let off_scales = [1.0, inv_scale, inv_scale, 1.0, 1.0, 1.0];
                let mut off_flags = 0u8;
                for (bit, &val) in tc.offsets.iter().enumerate() {
                    if val != 0.0 {
                        off_flags |= 1 << bit;
                    }
                }
                out.write_u8(off_flags);
                for (bit, (&val, s)) in tc.offsets.iter().zip(off_scales).enumerate() {
                    if (off_flags & (1 << bit)) != 0 {
                        out.write_f32_be(scale_f32(val, s, &ctx)?);
                    }
                }
                let mixes = [
                    tc.mix_rotate,
                    tc.mix_x,
                    tc.mix_y,
                    tc.mix_scale_x,
                    tc.mix_scale_y,
                    tc.mix_shear_y,
                ];
                let mut mix_flags = 0u8;
                for (bit, &val) in mixes.iter().enumerate() {
                    if val != 0.0 {
                        mix_flags |= 1 << bit;
                    }
                }
                out.write_u8(mix_flags);
                for (bit, &val) in mixes.iter().enumerate() {
                    if (mix_flags & (1 << bit)) != 0 {
                        out.write_f32_be(val);
                    }
                }
            }
            SkinConstraintKind::Path => {
                let pc = &data.path_constraints[entry.index];
                let ctx = format!("path constraint '{}'", pc.name);
                out.write_string(Some(&pc.name), &ctx)?;
                out.write_u8(CONSTRAINT_PATH);
                out.write_count(pc.bones.len(), &ctx)?;
                for &b in &pc.bones {
                    out.write_count(b, &ctx)?;
                }
                out.write_count(pc.target, &ctx)?;
                let mut flags = 0u8;
                if pc.skin_required {
                    flags |= 1;
                }
                if pc.position_mode == PositionMode::Percent {
                    flags |= 2;
                }
                flags |= encode_spacing_mode(pc.spacing_mode) << 2;
                flags |= encode_rotate_mode(pc.rotate_mode) << 4;
                if pc.offset_rotation != 0.0 {
                    flags |= 128;
                }
                out.write_u8(flags);
                if (flags & 128) != 0 {
                    out.write_f32_be(pc.offset_rotation);
                }
                let pos = if pc.position_mode == PositionMode::Fixed {
                    scale_f32(pc.position, inv_scale, &ctx)?
                } else {
                    pc.position
                };
                out.write_f32_be(pos);
                let spacing = if matches!(pc.spacing_mode, SpacingMode::Length | SpacingMode::Fixed)
                {
                    scale_f32(pc.spacing, inv_scale, &ctx)?
                } else {
                    pc.spacing
                };
                out.write_f32_be(spacing);
                out.write_f32_be(pc.mix_rotate);
                out.write_f32_be(pc.mix_x);
                out.write_f32_be(pc.mix_y);
            }
            SkinConstraintKind::Physics => {
                let ph = &data.physics_constraints[entry.index];
                let ctx = format!("physics constraint '{}'", ph.name);
                let fps_f = (1.0 / ph.step).round();
                if !fps_f.is_finite() || !(1.0..=255.0).contains(&fps_f) {
                    return Err(encode_err(format!(
                        "{ctx}: step {} maps to fps {fps_f}, outside Spine .skel u8 range 1..=255",
                        ph.step
                    )));
                }
                let fps_u8 = fps_f as u8;

                // Reverse `binary/skeleton.rs:535-545`:
                // raw < -2.0 => (-2.0 - raw, Volume)
                // raw < 0.0  => (-1.0 - raw, Uniform)
                // else       => (raw, None)
                let scale_x_wire: Option<f32> = match ph.scale_y_mode {
                    ScaleYMode::None => {
                        if ph.scale_x == 0.0 {
                            None
                        } else if ph.scale_x > 0.0 {
                            Some(ph.scale_x)
                        } else {
                            return Err(encode_err(format!(
                                "{ctx}: negative scale_x {} cannot be encoded with ScaleYMode::None",
                                ph.scale_x
                            )));
                        }
                    }
                    ScaleYMode::Uniform => {
                        let raw = -1.0 - ph.scale_x;
                        if ph.scale_x > -1.0 && ph.scale_x <= 1.0 && (-2.0..0.0).contains(&raw) {
                            Some(raw)
                        } else {
                            return Err(encode_err(format!(
                                "{ctx}: scale_x {} with ScaleYMode::Uniform cannot be represented distinctly in .skel",
                                ph.scale_x
                            )));
                        }
                    }
                    ScaleYMode::Volume => {
                        if ph.scale_x == 0.0 {
                            None
                        } else if ph.scale_x > 0.0 {
                            let raw = -2.0 - ph.scale_x;
                            if raw < -2.0 {
                                Some(raw)
                            } else {
                                return Err(encode_err(format!(
                                    "{ctx}: tiny positive scale_x {} with ScaleYMode::Volume underflows -2.0 - scale_x in f32",
                                    ph.scale_x
                                )));
                            }
                        } else {
                            return Err(encode_err(format!(
                                "{ctx}: negative scale_x {} cannot be encoded with ScaleYMode::Volume",
                                ph.scale_x
                            )));
                        }
                    }
                };

                let limit_unscaled = scale_f32(ph.limit, inv_scale, &ctx)?;
                let write_limit = limit_unscaled != 5000.0;
                let write_mass_inverse = ph.mass_inverse != 1.0;

                out.write_string(Some(&ph.name), &ctx)?;
                out.write_u8(CONSTRAINT_PHYSICS);
                out.write_count(ph.bone, &ctx)?;
                let mut flags = 0u8;
                if ph.skin_required {
                    flags |= 1;
                }
                if ph.x != 0.0 {
                    flags |= 2;
                }
                if ph.y != 0.0 {
                    flags |= 4;
                }
                if ph.rotate != 0.0 {
                    flags |= 8;
                }
                if scale_x_wire.is_some() {
                    flags |= 16;
                }
                if ph.shear_x != 0.0 {
                    flags |= 32;
                }
                if write_limit {
                    flags |= 64;
                }
                if write_mass_inverse {
                    flags |= 128;
                }
                out.write_u8(flags);
                if (flags & 2) != 0 {
                    out.write_f32_be(ph.x);
                }
                if (flags & 4) != 0 {
                    out.write_f32_be(ph.y);
                }
                if (flags & 8) != 0 {
                    out.write_f32_be(ph.rotate);
                }
                if let Some(raw_sx) = scale_x_wire {
                    out.write_f32_be(raw_sx);
                }
                if (flags & 32) != 0 {
                    out.write_f32_be(ph.shear_x);
                }
                if write_limit {
                    out.write_f32_be(limit_unscaled);
                }
                out.write_u8(fps_u8);
                out.write_f32_be(ph.inertia);
                out.write_f32_be(ph.strength);
                out.write_f32_be(ph.damping);
                if write_mass_inverse {
                    out.write_f32_be(ph.mass_inverse);
                }
                out.write_f32_be(ph.wind);
                out.write_f32_be(ph.gravity);
                let mut flags2 = 0u8;
                if ph.inertia_global {
                    flags2 |= 1;
                }
                if ph.strength_global {
                    flags2 |= 2;
                }
                if ph.damping_global {
                    flags2 |= 4;
                }
                if ph.mass_global {
                    flags2 |= 8;
                }
                if ph.wind_global {
                    flags2 |= 16;
                }
                if ph.gravity_global {
                    flags2 |= 32;
                }
                if ph.mix_global {
                    flags2 |= 64;
                }
                let write_mix = ph.mix != 1.0;
                if write_mix {
                    flags2 |= 128;
                }
                out.write_u8(flags2);
                if write_mix {
                    out.write_f32_be(ph.mix);
                }
            }
            SkinConstraintKind::Slider => {
                let sl = &data.slider_constraints[entry.index];
                let ctx = format!("slider constraint '{}'", sl.name);
                let anim_idx = sl
                    .animation
                    .filter(|&idx| idx < data.animations.len())
                    .or_else(|| {
                        sl.animation_name
                            .as_deref()
                            .and_then(|name| data.find_animation_index(name))
                    })
                    .ok_or_else(|| {
                        encode_err(format!(
                            "{ctx}: slider constraint must reference a valid animation for .skel encoding"
                        ))
                    })?;
                slider_anim_indices.push(anim_idx);

                let has_bone = sl.bone.is_some();
                if has_bone && sl.property.is_none() {
                    return Err(encode_err(format!(
                        "{ctx}: bone-driven slider constraint must specify a valid TransformProperty"
                    )));
                }

                out.write_string(Some(&sl.name), &ctx)?;
                out.write_u8(CONSTRAINT_SLIDER);
                let mut flags = 0u8;
                if sl.skin_required {
                    flags |= 1;
                }
                if sl.looped {
                    flags |= 2;
                }
                if sl.additive {
                    flags |= 4;
                }
                let time_or_max = if has_bone {
                    if nonessential && sl.max != 0.0 {
                        flags |= 8;
                        Some(sl.max)
                    } else {
                        None
                    }
                } else if sl.setup_time != 0.0 {
                    flags |= 8;
                    Some(sl.setup_time)
                } else {
                    None
                };
                let write_mix_f32 = if sl.setup_mix == 0.0 {
                    false
                } else if sl.setup_mix == 1.0 {
                    flags |= 16;
                    false
                } else {
                    flags |= 16 | 32;
                    true
                };
                if has_bone {
                    flags |= 64;
                    if sl.local {
                        flags |= 128;
                    }
                }
                out.write_u8(flags);
                if let Some(val) = time_or_max {
                    out.write_f32_be(val);
                }
                if write_mix_f32 {
                    out.write_f32_be(sl.setup_mix);
                }
                if let Some(bone_idx) = sl.bone {
                    let prop = sl.property.expect("validated above");
                    let prop_scale = crate::codec::transform_property_scale(prop, options.scale);
                    out.write_count(bone_idx, &ctx)?;
                    out.write_f32_be(scale_f32(sl.property_offset, 1.0 / prop_scale, &ctx)?);
                    out.write_u8(encode_transform_property(prop));
                    out.write_f32_be(sl.offset);
                    out.write_f32_be(scale_f32(sl.scale, prop_scale, &ctx)?);
                }
            }
        }
    }

    // 6. Default skin & Named skins.
    if let Some(def_idx) = skin_plan.default_skin_old_idx
        && skin_plan.default_has_attachments
    {
        write_skin_slots(
            &mut out,
            data,
            &data.skins[def_idx],
            &skin_plan,
            &strings,
            nonessential,
            inv_scale,
        )?;
    } else {
        out.write_count(0, "defaultSkin.slots")?;
    }

    out.write_count(skin_plan.named_skin_old_indices.len(), "skins")?;
    for &old_idx in &skin_plan.named_skin_old_indices {
        let skin = &data.skins[old_idx];
        let ctx = format!("skin '{}'", skin.name());
        out.write_string(Some(skin.name()), &ctx)?;
        if nonessential {
            out.write_u32_be(color_to_rgba8888(skin.color));
        }
        out.write_count(skin.bones.len(), &ctx)?;
        for &b in &skin.bones {
            out.write_count(b, &ctx)?;
        }
        out.write_count(skin.constraints.len(), &ctx)?;
        for &c in &skin.constraints {
            let wire_idx = *unified_map.get(&(c.kind, c.index)).ok_or_else(|| {
                encode_err(format!("{ctx}: missing unified index for constraint {c:?}"))
            })?;
            out.write_count(wire_idx, &ctx)?;
        }
        write_skin_slots(
            &mut out,
            data,
            skin,
            &skin_plan,
            &strings,
            nonessential,
            inv_scale,
        )?;
    }

    // 8. Events.
    out.write_count(data.events.len(), "events")?;
    for ev in &data.events {
        let ctx = format!("event '{}'", ev.name());
        let pose = ev.setup_pose();
        out.write_string(Some(ev.name()), &ctx)?;
        out.write_varint_i32_zigzag(pose.int_value());
        out.write_f32_be(pose.float_value());
        out.write_optional_string(pose.string(), &ctx)?;
        out.write_optional_string(ev.audio_path(), &ctx)?;
        if !ev.audio_path().is_empty() {
            out.write_f32_be(pose.volume());
            out.write_f32_be(pose.balance());
        }
    }

    // 9. Animations.
    let mut event_index_by_name: HashMap<&str, usize> = HashMap::with_capacity(data.events.len());
    for (i, ev) in data.events.iter().enumerate() {
        event_index_by_name.entry(ev.name()).or_insert(i);
    }

    out.write_count(data.animations.len(), "animations")?;
    for anim in &data.animations {
        write_animation(
            &mut out,
            data,
            anim,
            &strings,
            &unified_map,
            &skin_plan,
            &event_index_by_name,
            nonessential,
            inv_scale,
        )?;
    }

    // 10. Slider animation bindings (in unified constraint order).
    for anim_idx in slider_anim_indices {
        out.write_count(anim_idx, "slider.animation")?;
    }

    Ok(out.into_vec())
}

fn write_skin_slots(
    out: &mut BinaryOutput,
    data: &SkeletonData,
    skin: &SkinData,
    skin_plan: &SkinWirePlan,
    strings: &StringTable<'_>,
    nonessential: bool,
    inv_scale: f32,
) -> Result<(), Error> {
    let non_empty_buckets: Vec<(usize, &IndexMap<String, std::sync::Arc<AttachmentData>>)> = skin
        .attachments
        .iter()
        .filter(|(_, bucket)| !bucket.is_empty())
        .map(|(&slot_idx, bucket)| (slot_idx, bucket))
        .collect();
    out.write_count(non_empty_buckets.len(), "skin.slots")?;
    for (slot_idx, bucket) in non_empty_buckets {
        out.write_count(slot_idx, "skin.slotIndex")?;
        out.write_count(bucket.len(), "skin.slotAttachments")?;
        for (placeholder, att) in bucket {
            let ctx = format!(
                "skin '{}', slot {slot_idx}, attachment '{placeholder}'",
                skin.name()
            );
            out.write_string_ref(Some(placeholder.as_str()), strings, &ctx)?;
            write_attachment(
                out,
                data,
                slot_idx,
                placeholder.as_str(),
                att.as_ref(),
                skin_plan,
                strings,
                nonessential,
                inv_scale,
                &ctx,
            )?;
        }
    }
    Ok(())
}

fn write_sequence(out: &mut BinaryOutput, seq: &SequenceDef, context: &str) -> Result<(), Error> {
    if !seq.has_path_suffix() {
        return Ok(());
    }
    out.write_count(seq.count(), context)?;
    out.write_varint_u32(seq.start() as u32);
    out.write_count(seq.digits(), context)?;
    out.write_varint_u32(seq.setup_index() as u32);
    Ok(())
}

fn write_vertices(
    out: &mut BinaryOutput,
    verts: &MeshVertices,
    inv_scale: f32,
    context: &str,
) -> Result<(), Error> {
    out.write_count(verts.vertex_count(), context)?;
    match verts {
        MeshVertices::Unweighted(pts) => {
            for &[x, y] in pts {
                out.write_f32_be(scale_f32(x, inv_scale, context)?);
                out.write_f32_be(scale_f32(y, inv_scale, context)?);
            }
        }
        MeshVertices::Weighted(rows) => {
            let mut bones_array_len = 0usize;
            for weights in rows {
                bones_array_len = bones_array_len
                    .checked_add(1)
                    .and_then(|v| v.checked_add(weights.len()))
                    .ok_or_else(|| {
                        encode_err(format!("{context}: weighted vertex array overflow"))
                    })?;
            }
            out.write_count(bones_array_len, context)?;
            for weights in rows {
                out.write_count(weights.len(), context)?;
                for w in weights {
                    out.write_count(w.bone, context)?;
                    out.write_f32_be(scale_f32(w.x, inv_scale, context)?);
                    out.write_f32_be(scale_f32(w.y, inv_scale, context)?);
                    out.write_f32_be(w.weight);
                }
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "writes one Spine 4.3 binary attachment entry matching read_attachment"
)]
fn write_attachment(
    out: &mut BinaryOutput,
    data: &SkeletonData,
    slot_idx: usize,
    placeholder: &str,
    att: &AttachmentData,
    skin_plan: &SkinWirePlan,
    strings: &StringTable<'_>,
    nonessential: bool,
    inv_scale: f32,
    ctx: &str,
) -> Result<(), Error> {
    let name = att.name();
    let has_custom_name = name != placeholder;

    match att {
        AttachmentData::Region(r) => {
            let mut flags = ATTACHMENT_REGION;
            if has_custom_name {
                flags |= 8;
            }
            if r.path != r.name {
                flags |= 16;
            }
            let has_color = color_to_rgba8888(r.color) != 0xffff_ffff;
            if has_color {
                flags |= 32;
            }
            if r.sequence.has_path_suffix() {
                flags |= 64;
            }
            if r.rotation != 0.0 {
                flags |= 128;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            if (flags & 16) != 0 {
                out.write_string_ref(Some(r.path.as_str()), strings, ctx)?;
            }
            if has_color {
                out.write_u32_be(color_to_rgba8888(r.color));
            }
            write_sequence(out, &r.sequence, ctx)?;
            if (flags & 128) != 0 {
                out.write_f32_be(r.rotation);
            }
            out.write_f32_be(scale_f32(r.x, inv_scale, ctx)?);
            out.write_f32_be(scale_f32(r.y, inv_scale, ctx)?);
            out.write_f32_be(r.scale_x);
            out.write_f32_be(r.scale_y);
            out.write_f32_be(scale_f32(r.width, inv_scale, ctx)?);
            out.write_f32_be(scale_f32(r.height, inv_scale, ctx)?);
        }
        AttachmentData::BoundingBox(b) => {
            let weighted = matches!(b.vertices, MeshVertices::Weighted(_));
            let mut flags = ATTACHMENT_BOUNDINGBOX;
            if has_custom_name {
                flags |= 8;
            }
            if weighted {
                flags |= 16;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            write_vertices(out, &b.vertices, inv_scale, ctx)?;
            if nonessential {
                out.write_u32_be(color_to_rgba8888(b.color));
            }
        }
        AttachmentData::Mesh(m) => {
            if let Some((src_wire_skin, src_slot_idx, src_placeholder, inherit_timelines)) =
                skin_plan.resolve_linked_target(data, m)?
            {
                let mut flags = ATTACHMENT_LINKEDMESH;
                if has_custom_name {
                    flags |= 8;
                }
                if m.path != m.name {
                    flags |= 16;
                }
                let has_color = color_to_rgba8888(m.color) != 0xffff_ffff;
                if has_color {
                    flags |= 32;
                }
                if m.sequence.has_path_suffix() {
                    flags |= 64;
                }
                if inherit_timelines {
                    flags |= 128;
                }
                out.write_u8(flags);
                if has_custom_name {
                    out.write_string_ref(Some(name), strings, ctx)?;
                }
                if (flags & 16) != 0 {
                    out.write_string_ref(Some(m.path.as_str()), strings, ctx)?;
                }
                if has_color {
                    out.write_u32_be(color_to_rgba8888(m.color));
                }
                write_sequence(out, &m.sequence, ctx)?;
                out.write_count(src_slot_idx, ctx)?;
                out.write_count(src_wire_skin, ctx)?;
                out.write_string_ref(Some(src_placeholder), strings, ctx)?;
                if nonessential {
                    out.write_f32_be(scale_f32(m.width, inv_scale, ctx)?);
                    out.write_f32_be(scale_f32(m.height, inv_scale, ctx)?);
                }
            } else {
                let geom = m.geometry.as_ref();
                let vcount = geom.vertices.vertex_count();
                let world_len = vcount * 2;
                let tri_count = geom.triangles.len() / 3;
                let hull_wire = if geom.hull_length == 0 && tri_count > 0 {
                    world_len
                        .checked_sub(2)
                        .and_then(|v| v.checked_sub(tri_count))
                        .ok_or_else(|| {
                            encode_err(format!(
                                "{ctx}: mesh triangle count {tri_count} cannot be represented with vertex count {vcount} in .skel"
                            ))
                        })?
                } else {
                    geom.hull_length >> 1
                };
                if hull_wire > vcount {
                    return Err(encode_err(format!(
                        "{ctx}: mesh hull_length {} exceeds vertex count {vcount} in .skel",
                        hull_wire << 1
                    )));
                }
                let expected_tris = world_len
                    .checked_sub(hull_wire)
                    .and_then(|v| v.checked_sub(2))
                    .and_then(|v| v.checked_mul(3));
                if expected_tris != Some(geom.triangles.len()) {
                    return Err(encode_err(format!(
                        "{ctx}: mesh triangles len {} does not satisfy Spine .skel Euler formula (2*V - hull - 2)*3 (V={vcount}, hull={hull_wire})",
                        geom.triangles.len()
                    )));
                }
                for &idx in &geom.triangles {
                    if idx > u32::from(u16::MAX) {
                        return Err(encode_err(format!(
                            "{ctx}: mesh triangle index {idx} exceeds u16::MAX required by official Spine .skel runtimes"
                        )));
                    }
                }
                if nonessential {
                    for &edge in &geom.edges {
                        if edge > u32::from(u16::MAX) {
                            return Err(encode_err(format!(
                                "{ctx}: mesh edge index {edge} exceeds u16::MAX required by official Spine .skel runtimes"
                            )));
                        }
                    }
                }

                let weighted = matches!(geom.vertices, MeshVertices::Weighted(_));
                let mut flags = ATTACHMENT_MESH;
                if has_custom_name {
                    flags |= 8;
                }
                if m.path != m.name {
                    flags |= 16;
                }
                let has_color = color_to_rgba8888(m.color) != 0xffff_ffff;
                if has_color {
                    flags |= 32;
                }
                if m.sequence.has_path_suffix() {
                    flags |= 64;
                }
                if weighted {
                    flags |= 128;
                }
                out.write_u8(flags);
                if has_custom_name {
                    out.write_string_ref(Some(name), strings, ctx)?;
                }
                if (flags & 16) != 0 {
                    out.write_string_ref(Some(m.path.as_str()), strings, ctx)?;
                }
                if has_color {
                    out.write_u32_be(color_to_rgba8888(m.color));
                }
                write_sequence(out, &m.sequence, ctx)?;
                out.write_count(hull_wire, ctx)?;
                write_vertices(out, &geom.vertices, inv_scale, ctx)?;
                for &[u, v] in &geom.uvs {
                    out.write_f32_be(u);
                    out.write_f32_be(v);
                }
                for &idx in &geom.triangles {
                    out.write_varint_u32(idx);
                }
                out.write_count(m.timeline_slots.len(), ctx)?;
                for &tslot in &m.timeline_slots {
                    out.write_count(tslot, ctx)?;
                }
                if nonessential {
                    out.write_count(geom.edges.len(), ctx)?;
                    for &edge in &geom.edges {
                        out.write_varint_u32(edge);
                    }
                    out.write_f32_be(scale_f32(m.width, inv_scale, ctx)?);
                    out.write_f32_be(scale_f32(m.height, inv_scale, ctx)?);
                }
            }
        }
        AttachmentData::Path(p) => {
            let expected_lengths = p.vertices.vertex_count() / 3;
            if p.lengths.len() != expected_lengths {
                return Err(encode_err(format!(
                    "{ctx}: path lengths count {} != expected vertex_count / 3 ({expected_lengths})",
                    p.lengths.len()
                )));
            }
            let weighted = matches!(p.vertices, MeshVertices::Weighted(_));
            let mut flags = ATTACHMENT_PATH;
            if has_custom_name {
                flags |= 8;
            }
            if p.closed {
                flags |= 16;
            }
            if p.constant_speed {
                flags |= 32;
            }
            if weighted {
                flags |= 64;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            write_vertices(out, &p.vertices, inv_scale, ctx)?;
            for &len in &p.lengths {
                out.write_f32_be(scale_f32(len, inv_scale, ctx)?);
            }
            if nonessential {
                out.write_u32_be(color_to_rgba8888(p.color));
            }
        }
        AttachmentData::Point(p) => {
            let mut flags = ATTACHMENT_POINT;
            if has_custom_name {
                flags |= 8;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            out.write_f32_be(p.rotation);
            out.write_f32_be(scale_f32(p.x, inv_scale, ctx)?);
            out.write_f32_be(scale_f32(p.y, inv_scale, ctx)?);
            if nonessential {
                out.write_u32_be(color_to_rgba8888(p.color));
            }
        }
        AttachmentData::Clipping(c) => {
            let weighted = matches!(c.vertices, MeshVertices::Weighted(_));
            let mut flags = ATTACHMENT_CLIPPING;
            if has_custom_name {
                flags |= 8;
            }
            if weighted {
                flags |= 16;
            }
            if c.convex {
                flags |= 32;
            }
            if c.inverse {
                flags |= 64;
            }
            out.write_u8(flags);
            if has_custom_name {
                out.write_string_ref(Some(name), strings, ctx)?;
            }
            // Wire format has no null sentinel for endSlot; ending on own slot is semantically
            // equivalent to `None` (matches official Spine exports such as coin-pro.skel).
            out.write_count(c.end_slot.unwrap_or(slot_idx), ctx)?;
            write_vertices(out, &c.vertices, inv_scale, ctx)?;
            if nonessential {
                out.write_u32_be(color_to_rgba8888(c.color));
            }
        }
    }
    Ok(())
}

fn count_beziers_1(curves: impl Iterator<Item = Curve>) -> usize {
    curves.filter(|c| matches!(c, Curve::Bezier { .. })).count()
}

fn count_beziers_n<const N: usize>(
    curves: impl Iterator<Item = [Curve; N]>,
    context: &str,
) -> Result<usize, Error> {
    let mut total = 0usize;
    for group in curves {
        if classify_curve_group(&group, context)? == CurveGroupKind::Bezier {
            total += N;
        }
    }
    Ok(total)
}

fn write_float_curve_timeline(
    out: &mut BinaryOutput,
    frames: &[FloatFrame],
    inv_scale: f32,
    ctx: &str,
) -> Result<(), Error> {
    out.write_count(frames.len(), ctx)?;
    let bezier_count = count_beziers_1(frames[..frames.len() - 1].iter().map(|f| f.curve));
    out.write_count(bezier_count, ctx)?;
    out.write_f32_be(frames[0].time);
    out.write_f32_be(scale_f32(frames[0].value, inv_scale, ctx)?);
    for pair in frames.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        out.write_f32_be(next.time);
        out.write_f32_be(scale_f32(next.value, inv_scale, ctx)?);
        out.write_curve_1(prev.curve, inv_scale, ctx)?;
    }
    Ok(())
}

fn write_vec2_curve_timeline(
    out: &mut BinaryOutput,
    frames: &[crate::Vec2Frame],
    inv_scale: f32,
    ctx: &str,
) -> Result<(), Error> {
    out.write_count(frames.len(), ctx)?;
    let bezier_count = count_beziers_n(frames[..frames.len() - 1].iter().map(|f| f.curve), ctx)?;
    out.write_count(bezier_count, ctx)?;
    out.write_f32_be(frames[0].time);
    out.write_f32_be(scale_f32(frames[0].x, inv_scale, ctx)?);
    out.write_f32_be(scale_f32(frames[0].y, inv_scale, ctx)?);
    for pair in frames.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        out.write_f32_be(next.time);
        out.write_f32_be(scale_f32(next.x, inv_scale, ctx)?);
        out.write_f32_be(scale_f32(next.y, inv_scale, ctx)?);
        out.write_curve_n(
            prev.curve,
            (prev.time, [prev.x, prev.y]),
            (next.time, [next.x, next.y]),
            [inv_scale, inv_scale],
            ctx,
        )?;
    }
    Ok(())
}

fn write_draw_order_offsets(
    out: &mut BinaryOutput,
    perm: Option<&[usize]>,
    ctx: &str,
) -> Result<(), Error> {
    let Some(perm) = perm else {
        out.write_count(0, ctx)?;
        return Ok(());
    };
    let deltas = crate::codec::encode_draw_order_offsets(perm);
    out.write_count(deltas.len(), ctx)?;
    for (setup_idx, offset) in deltas {
        out.write_count(setup_idx, ctx)?;
        out.write_varint_i32_signed_offset(offset);
    }
    Ok(())
}

enum AttachmentTimelineRef<'a> {
    Deform(&'a DeformTimeline),
    Sequence(&'a SequenceTimeline),
}

#[expect(
    clippy::too_many_arguments,
    reason = "writes all 11 Spine 4.3 animation timeline sections in strict wire order"
)]
fn write_animation(
    out: &mut BinaryOutput,
    data: &SkeletonData,
    anim: &Animation,
    strings: &StringTable<'_>,
    unified_map: &HashMap<(SkinConstraintKind, usize), usize>,
    skin_plan: &SkinWirePlan,
    event_index_by_name: &HashMap<&str, usize>,
    nonessential: bool,
    inv_scale: f32,
) -> Result<(), Error> {
    let anim_ctx = format!("animation '{}'", anim.name());
    out.write_string(Some(anim.name()), &anim_ctx)?;

    // Partition timelines into the 11 wire sections, skipping empty-frame timelines.
    let mut slot_groups: IndexMap<usize, Vec<&Timeline>> = IndexMap::new();
    let mut bone_groups: IndexMap<usize, Vec<&BoneTimeline>> = IndexMap::new();
    for &b in anim.bones() {
        bone_groups.entry(b).or_default();
    }
    let mut ik_timelines: Vec<&IkConstraintTimeline> = Vec::new();
    let mut transform_timelines: Vec<&TransformConstraintTimeline> = Vec::new();
    let mut path_groups: IndexMap<usize, Vec<&PathConstraintTimeline>> = IndexMap::new();
    let mut physics_groups: IndexMap<i32, Vec<&Timeline>> = IndexMap::new();
    let mut slider_groups: IndexMap<usize, Vec<&Timeline>> = IndexMap::new();
    let mut attachment_groups: IndexMap<usize, IndexMap<usize, Vec<AttachmentTimelineRef<'_>>>> =
        IndexMap::new();
    let mut draw_order_tl: Option<&DrawOrderTimeline> = None;
    let mut folder_timelines: Vec<&DrawOrderFolderTimeline> = Vec::new();
    let mut event_tl: Option<&EventTimeline> = None;
    let mut emitted_timelines = 0usize;

    for tl in anim.timelines() {
        match tl {
            Timeline::SlotAttachment(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotColor(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotRgb(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotRgba2(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotRgb2(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::SlotAlpha(t) if !t.frames.is_empty() => {
                slot_groups.entry(t.slot_index).or_default().push(tl);
                emitted_timelines += 1;
            }
            Timeline::Bone(bt) => {
                let len = match bt {
                    BoneTimeline::Rotate(t) => t.frames.len(),
                    BoneTimeline::Translate(t) => t.frames.len(),
                    BoneTimeline::TranslateX(t) => t.frames.len(),
                    BoneTimeline::TranslateY(t) => t.frames.len(),
                    BoneTimeline::Scale(t) => t.frames.len(),
                    BoneTimeline::ScaleX(t) => t.frames.len(),
                    BoneTimeline::ScaleY(t) => t.frames.len(),
                    BoneTimeline::Shear(t) => t.frames.len(),
                    BoneTimeline::ShearX(t) => t.frames.len(),
                    BoneTimeline::ShearY(t) => t.frames.len(),
                    BoneTimeline::Inherit(t) => t.frames.len(),
                };
                if len > 0 {
                    bone_groups.entry(bt.bone_index()).or_default().push(bt);
                    emitted_timelines += 1;
                }
            }
            Timeline::IkConstraint(t) if !t.frames.is_empty() => {
                ik_timelines.push(t);
                emitted_timelines += 1;
            }
            Timeline::TransformConstraint(t) if !t.frames.is_empty() => {
                transform_timelines.push(t);
                emitted_timelines += 1;
            }
            Timeline::PathConstraint(pt) => {
                let (ci, len) = match pt {
                    PathConstraintTimeline::Position(t) => (t.constraint_index, t.frames.len()),
                    PathConstraintTimeline::Spacing(t) => (t.constraint_index, t.frames.len()),
                    PathConstraintTimeline::Mix(t) => (t.constraint_index, t.frames.len()),
                };
                if len > 0 {
                    path_groups.entry(ci).or_default().push(pt);
                    emitted_timelines += 1;
                }
            }
            Timeline::PhysicsConstraint(pt) => {
                let (ci, len) = match pt {
                    PhysicsConstraintTimeline::Inertia(t)
                    | PhysicsConstraintTimeline::Strength(t)
                    | PhysicsConstraintTimeline::Damping(t)
                    | PhysicsConstraintTimeline::Mass(t)
                    | PhysicsConstraintTimeline::Wind(t)
                    | PhysicsConstraintTimeline::Gravity(t)
                    | PhysicsConstraintTimeline::Mix(t) => (t.constraint_index, t.frames.len()),
                };
                if len > 0 {
                    physics_groups.entry(ci).or_default().push(tl);
                    emitted_timelines += 1;
                }
            }
            Timeline::PhysicsReset(t) if !t.frames.is_empty() => {
                physics_groups
                    .entry(t.constraint_index)
                    .or_default()
                    .push(tl);
                emitted_timelines += 1;
            }
            Timeline::SliderTime(t) if !t.frames.is_empty() => {
                slider_groups
                    .entry(t.constraint_index)
                    .or_default()
                    .push(tl);
                emitted_timelines += 1;
            }
            Timeline::SliderMix(t) if !t.frames.is_empty() => {
                slider_groups
                    .entry(t.constraint_index)
                    .or_default()
                    .push(tl);
                emitted_timelines += 1;
            }
            Timeline::Deform(t) if !t.frames.is_empty() => {
                let wire_skin = *skin_plan.name_to_wire.get(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: deform timeline references unknown/omitted skin '{}'",
                        t.skin
                    ))
                })?;
                let old_skin_idx = data.find_skin_index(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: deform timeline references unknown skin '{}'",
                        t.skin
                    ))
                })?;
                let target_att = data.skins[old_skin_idx]
                    .attachment(t.slot_index, t.attachment.as_ref())
                    .ok_or_else(|| {
                        encode_err(format!(
                            "{anim_ctx}: deform timeline references missing attachment '{}' in skin '{}' slot {}",
                            t.attachment, t.skin, t.slot_index
                        ))
                    })?;
                if !matches!(
                    target_att,
                    AttachmentData::Mesh(_)
                        | AttachmentData::BoundingBox(_)
                        | AttachmentData::Path(_)
                        | AttachmentData::Clipping(_)
                ) {
                    return Err(encode_err(format!(
                        "{anim_ctx}: deform timeline target '{}' in skin '{}' slot {} is not a vertex attachment",
                        t.attachment, t.skin, t.slot_index
                    )));
                }
                attachment_groups
                    .entry(wire_skin)
                    .or_default()
                    .entry(t.slot_index)
                    .or_default()
                    .push(AttachmentTimelineRef::Deform(t));
                emitted_timelines += 1;
            }
            Timeline::Sequence(t) if !t.frames.is_empty() => {
                let wire_skin = *skin_plan.name_to_wire.get(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: sequence timeline references unknown/omitted skin '{}'",
                        t.skin
                    ))
                })?;
                let old_skin_idx = data.find_skin_index(t.skin.as_ref()).ok_or_else(|| {
                    encode_err(format!(
                        "{anim_ctx}: sequence timeline references unknown skin '{}'",
                        t.skin
                    ))
                })?;
                let target_att = data.skins[old_skin_idx]
                    .attachment(t.slot_index, t.attachment.as_ref())
                    .ok_or_else(|| {
                        encode_err(format!(
                            "{anim_ctx}: sequence timeline references missing attachment '{}' in skin '{}' slot {}",
                            t.attachment, t.skin, t.slot_index
                        ))
                    })?;
                if !matches!(
                    target_att,
                    AttachmentData::Region(_) | AttachmentData::Mesh(_)
                ) {
                    return Err(encode_err(format!(
                        "{anim_ctx}: sequence timeline target '{}' in skin '{}' slot {} does not support sequences",
                        t.attachment, t.skin, t.slot_index
                    )));
                }
                attachment_groups
                    .entry(wire_skin)
                    .or_default()
                    .entry(t.slot_index)
                    .or_default()
                    .push(AttachmentTimelineRef::Sequence(t));
                emitted_timelines += 1;
            }
            Timeline::DrawOrder(t) if !t.frames.is_empty() => {
                if draw_order_tl.is_some() {
                    return Err(encode_err(format!(
                        "{anim_ctx}: Spine .skel supports at most one DrawOrder timeline per animation"
                    )));
                }
                draw_order_tl = Some(t);
                emitted_timelines += 1;
            }
            Timeline::DrawOrderFolder(t) if !t.frames.is_empty() => {
                folder_timelines.push(t);
                emitted_timelines += 1;
            }
            Timeline::Event(t) if !t.events().is_empty() => {
                if event_tl.is_some() {
                    return Err(encode_err(format!(
                        "{anim_ctx}: Spine .skel supports at most one Event timeline per animation"
                    )));
                }
                event_tl = Some(t);
                emitted_timelines += 1;
            }
            _ => {}
        }
    }

    out.write_count(emitted_timelines, &anim_ctx)?;

    // 1. Slot timelines.
    out.write_count(slot_groups.len(), &anim_ctx)?;
    for (slot_index, tls) in slot_groups {
        out.write_count(slot_index, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for tl in tls {
            match tl {
                Timeline::SlotAttachment(t) => {
                    out.write_u8(SLOT_ATTACHMENT);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    for f in &t.frames {
                        out.write_f32_be(f.time);
                        out.write_string_ref(f.name.as_deref(), strings, &anim_ctx)?;
                    }
                }
                Timeline::SlotColor(t) => {
                    out.write_u8(SLOT_RGBA);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_u32_be(color_to_rgba8888(t.frames[0].color));
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_u32_be(color_to_rgba8888(next.color));
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, prev.color),
                            (next.time, next.color),
                            [1.0; 4],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotRgb(t) => {
                    out.write_u8(SLOT_RGB);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    for c in t.frames[0].color {
                        out.write_u8(float_to_u8(c));
                    }
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        for c in next.color {
                            out.write_u8(float_to_u8(c));
                        }
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, prev.color),
                            (next.time, next.color),
                            [1.0; 3],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotRgba2(t) => {
                    out.write_u8(SLOT_RGBA2);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_u32_be(color_to_rgba8888(t.frames[0].light));
                    for c in t.frames[0].dark {
                        out.write_u8(float_to_u8(c));
                    }
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_u32_be(color_to_rgba8888(next.light));
                        for c in next.dark {
                            out.write_u8(float_to_u8(c));
                        }
                        let v1 = [
                            prev.light[0],
                            prev.light[1],
                            prev.light[2],
                            prev.light[3],
                            prev.dark[0],
                            prev.dark[1],
                            prev.dark[2],
                        ];
                        let v2 = [
                            next.light[0],
                            next.light[1],
                            next.light[2],
                            next.light[3],
                            next.dark[0],
                            next.dark[1],
                            next.dark[2],
                        ];
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, v1),
                            (next.time, v2),
                            [1.0; 7],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotRgb2(t) => {
                    out.write_u8(SLOT_RGB2);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    for c in t.frames[0].light {
                        out.write_u8(float_to_u8(c));
                    }
                    for c in t.frames[0].dark {
                        out.write_u8(float_to_u8(c));
                    }
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        for c in next.light {
                            out.write_u8(float_to_u8(c));
                        }
                        for c in next.dark {
                            out.write_u8(float_to_u8(c));
                        }
                        let v1 = [
                            prev.light[0],
                            prev.light[1],
                            prev.light[2],
                            prev.dark[0],
                            prev.dark[1],
                            prev.dark[2],
                        ];
                        let v2 = [
                            next.light[0],
                            next.light[1],
                            next.light[2],
                            next.dark[0],
                            next.dark[1],
                            next.dark[2],
                        ];
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, v1),
                            (next.time, v2),
                            [1.0; 6],
                            &anim_ctx,
                        )?;
                    }
                }
                Timeline::SlotAlpha(t) => {
                    out.write_u8(SLOT_ALPHA);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc =
                        count_beziers_1(t.frames[..t.frames.len() - 1].iter().map(|f| f.curve));
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_u8(float_to_u8(t.frames[0].alpha));
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_u8(float_to_u8(next.alpha));
                        out.write_curve_1(prev.curve, 1.0, &anim_ctx)?;
                    }
                }
                _ => unreachable!("non-slot timeline in slot_groups"),
            }
        }
    }

    // 2. Bone timelines (preserves `affected_bones` order including 0-timeline bone groups).
    out.write_count(bone_groups.len(), &anim_ctx)?;
    for (bone_index, tls) in bone_groups {
        out.write_count(bone_index, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for bt in tls {
            match bt {
                BoneTimeline::Inherit(t) => {
                    out.write_u8(BONE_INHERIT);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    for f in &t.frames {
                        out.write_f32_be(f.time);
                        out.write_u8(encode_inherit(f.inherit));
                    }
                }
                BoneTimeline::Rotate(t) => {
                    out.write_u8(BONE_ROTATE);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc =
                        count_beziers_1(t.frames[..t.frames.len() - 1].iter().map(|f| f.curve));
                    out.write_count(bc, &anim_ctx)?;
                    out.write_f32_be(t.frames[0].time);
                    out.write_f32_be(t.frames[0].angle);
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_f32_be(next.angle);
                        out.write_curve_1(prev.curve, 1.0, &anim_ctx)?;
                    }
                }
                BoneTimeline::Translate(t) => {
                    out.write_u8(BONE_TRANSLATE);
                    write_vec2_curve_timeline(out, &t.frames, inv_scale, &anim_ctx)?;
                }
                BoneTimeline::TranslateX(t) => {
                    out.write_u8(BONE_TRANSLATEX);
                    write_float_curve_timeline(out, &t.frames, inv_scale, &anim_ctx)?;
                }
                BoneTimeline::TranslateY(t) => {
                    out.write_u8(BONE_TRANSLATEY);
                    write_float_curve_timeline(out, &t.frames, inv_scale, &anim_ctx)?;
                }
                BoneTimeline::Scale(t) => {
                    out.write_u8(BONE_SCALE);
                    write_vec2_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ScaleX(t) => {
                    out.write_u8(BONE_SCALEX);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ScaleY(t) => {
                    out.write_u8(BONE_SCALEY);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::Shear(t) => {
                    out.write_u8(BONE_SHEAR);
                    write_vec2_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ShearX(t) => {
                    out.write_u8(BONE_SHEARX);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                BoneTimeline::ShearY(t) => {
                    out.write_u8(BONE_SHEARY);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
            }
        }
    }

    // 3. IK constraint timelines.
    out.write_count(ik_timelines.len(), &anim_ctx)?;
    for t in ik_timelines {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Ik, t.constraint_index))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing IK unified index")))?;
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(t.frames.len(), &anim_ctx)?;
        let bc = count_beziers_n(
            t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
            &anim_ctx,
        )?;
        out.write_count(bc, &anim_ctx)?;
        for (idx, f) in t.frames.iter().enumerate() {
            let prev_kind = if idx == 0 {
                CurveGroupKind::Linear
            } else {
                classify_curve_group(&t.frames[idx - 1].curve, &anim_ctx)?
            };
            let mut flags = 0u8;
            let write_mix_f32 = if f.mix == 0.0 {
                false
            } else if f.mix == 1.0 {
                flags |= 1;
                false
            } else {
                flags |= 1 | 2;
                true
            };
            if f.softness != 0.0 {
                flags |= 4;
            }
            // Note: IK timeline bit 8 means `bend_direction >= 0` (opposite of setup IK bit 4!).
            if f.bend_direction >= 0 {
                flags |= 8;
            }
            if f.compress {
                flags |= 16;
            }
            if f.stretch {
                flags |= 32;
            }
            match prev_kind {
                CurveGroupKind::Linear => {}
                CurveGroupKind::Stepped => flags |= 64,
                CurveGroupKind::Bezier => flags |= 128,
            }
            out.write_u8(flags);
            out.write_f32_be(f.time);
            if write_mix_f32 {
                out.write_f32_be(f.mix);
            }
            if (flags & 4) != 0 {
                out.write_f32_be(scale_f32(f.softness, inv_scale, &anim_ctx)?);
            }
            if prev_kind == CurveGroupKind::Bezier {
                let prev = &t.frames[idx - 1];
                let (cx1, cy1, cx2, cy2) = match prev.curve[0] {
                    Curve::Bezier { cx1, cy1, cx2, cy2 } => (cx1, cy1, cx2, cy2),
                    Curve::Linear => linear_as_bezier(prev.time, prev.mix, f.time, f.mix),
                    Curve::Stepped => unreachable!(),
                };
                out.write_bezier(cx1, cy1, cx2, cy2, 1.0, &anim_ctx)?;
                let (cx1, cy1, cx2, cy2) = match prev.curve[1] {
                    Curve::Bezier { cx1, cy1, cx2, cy2 } => (cx1, cy1, cx2, cy2),
                    Curve::Linear => linear_as_bezier(prev.time, prev.softness, f.time, f.softness),
                    Curve::Stepped => unreachable!(),
                };
                out.write_bezier(cx1, cy1, cx2, cy2, inv_scale, &anim_ctx)?;
            }
        }
    }

    // 4. Transform constraint timelines.
    out.write_count(transform_timelines.len(), &anim_ctx)?;
    for t in transform_timelines {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Transform, t.constraint_index))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Transform unified index")))?;
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(t.frames.len(), &anim_ctx)?;
        let bc = count_beziers_n(
            t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
            &anim_ctx,
        )?;
        out.write_count(bc, &anim_ctx)?;
        let f0 = &t.frames[0];
        out.write_f32_be(f0.time);
        out.write_f32_be(f0.mix_rotate);
        out.write_f32_be(f0.mix_x);
        out.write_f32_be(f0.mix_y);
        out.write_f32_be(f0.mix_scale_x);
        out.write_f32_be(f0.mix_scale_y);
        out.write_f32_be(f0.mix_shear_y);
        for pair in t.frames.windows(2) {
            let (prev, next) = (&pair[0], &pair[1]);
            out.write_f32_be(next.time);
            out.write_f32_be(next.mix_rotate);
            out.write_f32_be(next.mix_x);
            out.write_f32_be(next.mix_y);
            out.write_f32_be(next.mix_scale_x);
            out.write_f32_be(next.mix_scale_y);
            out.write_f32_be(next.mix_shear_y);
            let v1 = [
                prev.mix_rotate,
                prev.mix_x,
                prev.mix_y,
                prev.mix_scale_x,
                prev.mix_scale_y,
                prev.mix_shear_y,
            ];
            let v2 = [
                next.mix_rotate,
                next.mix_x,
                next.mix_y,
                next.mix_scale_x,
                next.mix_scale_y,
                next.mix_shear_y,
            ];
            out.write_curve_n(
                prev.curve,
                (prev.time, v1),
                (next.time, v2),
                [1.0; 6],
                &anim_ctx,
            )?;
        }
    }

    // 5. Path constraint timelines.
    out.write_count(path_groups.len(), &anim_ctx)?;
    for (ci, tls) in path_groups {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Path, ci))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Path unified index")))?;
        let path_data = &data.path_constraints[ci];
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for pt in tls {
            match pt {
                PathConstraintTimeline::Position(t) => {
                    out.write_u8(PATH_POSITION);
                    let s = if path_data.position_mode == PositionMode::Fixed {
                        inv_scale
                    } else {
                        1.0
                    };
                    write_float_curve_timeline(out, &t.frames, s, &anim_ctx)?;
                }
                PathConstraintTimeline::Spacing(t) => {
                    out.write_u8(PATH_SPACING);
                    let s = if matches!(
                        path_data.spacing_mode,
                        SpacingMode::Length | SpacingMode::Fixed
                    ) {
                        inv_scale
                    } else {
                        1.0
                    };
                    write_float_curve_timeline(out, &t.frames, s, &anim_ctx)?;
                }
                PathConstraintTimeline::Mix(t) => {
                    out.write_u8(PATH_MIX);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    let bc = count_beziers_n(
                        t.frames[..t.frames.len() - 1].iter().map(|f| f.curve),
                        &anim_ctx,
                    )?;
                    out.write_count(bc, &anim_ctx)?;
                    let f0 = &t.frames[0];
                    out.write_f32_be(f0.time);
                    out.write_f32_be(f0.mix_rotate);
                    out.write_f32_be(f0.mix_x);
                    out.write_f32_be(f0.mix_y);
                    for pair in t.frames.windows(2) {
                        let (prev, next) = (&pair[0], &pair[1]);
                        out.write_f32_be(next.time);
                        out.write_f32_be(next.mix_rotate);
                        out.write_f32_be(next.mix_x);
                        out.write_f32_be(next.mix_y);
                        out.write_curve_n(
                            prev.curve,
                            (prev.time, [prev.mix_rotate, prev.mix_x, prev.mix_y]),
                            (next.time, [next.mix_rotate, next.mix_x, next.mix_y]),
                            [1.0; 3],
                            &anim_ctx,
                        )?;
                    }
                }
            }
        }
    }

    // 6. Physics constraint timelines.
    out.write_count(physics_groups.len(), &anim_ctx)?;
    for (ci, tls) in physics_groups {
        let raw_plus_one = if ci < 0 {
            0usize
        } else {
            let wire_idx = *unified_map
                .get(&(SkinConstraintKind::Physics, ci as usize))
                .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Physics unified index")))?;
            wire_idx + 1
        };
        out.write_count(raw_plus_one, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for tl in tls {
            match tl {
                Timeline::PhysicsReset(t) => {
                    out.write_u8(PHYSICS_RESET);
                    out.write_count(t.frames.len(), &anim_ctx)?;
                    for &time in &t.frames {
                        out.write_f32_be(time);
                    }
                }
                Timeline::PhysicsConstraint(pt) => {
                    let (tag, frames) = match pt {
                        PhysicsConstraintTimeline::Inertia(t) => (PHYSICS_INERTIA, &t.frames),
                        PhysicsConstraintTimeline::Strength(t) => (PHYSICS_STRENGTH, &t.frames),
                        PhysicsConstraintTimeline::Damping(t) => (PHYSICS_DAMPING, &t.frames),
                        PhysicsConstraintTimeline::Mass(t) => (PHYSICS_MASS, &t.frames),
                        PhysicsConstraintTimeline::Wind(t) => (PHYSICS_WIND, &t.frames),
                        PhysicsConstraintTimeline::Gravity(t) => (PHYSICS_GRAVITY, &t.frames),
                        PhysicsConstraintTimeline::Mix(t) => (PHYSICS_MIX, &t.frames),
                    };
                    out.write_u8(tag);
                    write_float_curve_timeline(out, frames, 1.0, &anim_ctx)?;
                }
                _ => unreachable!("non-physics timeline in physics_groups"),
            }
        }
    }

    // 7. Slider timelines.
    out.write_count(slider_groups.len(), &anim_ctx)?;
    for (ci, tls) in slider_groups {
        let wire_idx = *unified_map
            .get(&(SkinConstraintKind::Slider, ci))
            .ok_or_else(|| encode_err(format!("{anim_ctx}: missing Slider unified index")))?;
        out.write_count(wire_idx, &anim_ctx)?;
        out.write_count(tls.len(), &anim_ctx)?;
        for tl in tls {
            match tl {
                Timeline::SliderTime(t) => {
                    out.write_u8(SLIDER_TIME);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                Timeline::SliderMix(t) => {
                    out.write_u8(SLIDER_MIX);
                    write_float_curve_timeline(out, &t.frames, 1.0, &anim_ctx)?;
                }
                _ => unreachable!("non-slider timeline in slider_groups"),
            }
        }
    }

    // 8. Attachment timelines (deform & sequence).
    out.write_count(attachment_groups.len(), &anim_ctx)?;
    for (wire_skin_idx, slots_map) in attachment_groups {
        out.write_count(wire_skin_idx, &anim_ctx)?;
        out.write_count(slots_map.len(), &anim_ctx)?;
        for (slot_index, att_tls) in slots_map {
            out.write_count(slot_index, &anim_ctx)?;
            out.write_count(att_tls.len(), &anim_ctx)?;
            for att_tl in att_tls {
                match att_tl {
                    AttachmentTimelineRef::Deform(t) => {
                        out.write_string_ref(Some(t.attachment.as_ref()), strings, &anim_ctx)?;
                        out.write_u8(ATTACHMENT_DEFORM);
                        out.write_count(t.frames.len(), &anim_ctx)?;
                        let bc =
                            count_beziers_1(t.frames[..t.frames.len() - 1].iter().map(|f| f.curve));
                        out.write_count(bc, &anim_ctx)?;

                        let mut delta_buf = Vec::with_capacity(t.vertex_count);
                        out.write_f32_be(t.frames[0].time);
                        for (idx, f) in t.frames.iter().enumerate() {
                            delta_buf.clear();
                            if let Some(setup) = t.setup_vertices.as_deref() {
                                for (&v, &s) in f.vertices.iter().zip(setup.iter()) {
                                    delta_buf.push(scale_f32(v - s, inv_scale, &anim_ctx)?);
                                }
                            } else {
                                for &v in &f.vertices {
                                    delta_buf.push(scale_f32(v, inv_scale, &anim_ctx)?);
                                }
                            }
                            let mut start = 0usize;
                            let mut end = delta_buf.len();
                            while end > start && delta_buf[end - 1] == 0.0 {
                                end -= 1;
                            }
                            while start < end && delta_buf[start] == 0.0 {
                                start += 1;
                            }
                            if start == end {
                                out.write_count(0, &anim_ctx)?;
                            } else {
                                out.write_count(end - start, &anim_ctx)?;
                                out.write_count(start, &anim_ctx)?;
                                for &v in &delta_buf[start..end] {
                                    out.write_f32_be(v);
                                }
                            }
                            if idx + 1 < t.frames.len() {
                                out.write_f32_be(t.frames[idx + 1].time);
                                out.write_curve_1(f.curve, 1.0, &anim_ctx)?;
                            }
                        }
                    }
                    AttachmentTimelineRef::Sequence(t) => {
                        out.write_string_ref(Some(t.attachment.as_ref()), strings, &anim_ctx)?;
                        out.write_u8(ATTACHMENT_SEQUENCE);
                        out.write_count(t.frames.len(), &anim_ctx)?;
                        for f in &t.frames {
                            if f.index < MIN_SEQUENCE_INDEX || f.index > MAX_SEQUENCE_INDEX {
                                return Err(encode_err(format!(
                                    "{anim_ctx}: sequence frame index {} outside signed 28-bit range",
                                    f.index
                                )));
                            }
                            let mode_bits = encode_sequence_mode(f.mode) & 0xf;
                            let mode_and_index = (f.index << 4) | mode_bits;
                            out.write_f32_be(f.time);
                            out.write_i32_be(mode_and_index);
                            out.write_f32_be(f.delay);
                        }
                    }
                }
            }
        }
    }

    // 9. Draw order timeline.
    if let Some(t) = draw_order_tl {
        out.write_count(t.frames.len(), &anim_ctx)?;
        for f in &t.frames {
            out.write_f32_be(f.time);
            write_draw_order_offsets(out, f.draw_order_to_setup_index.as_deref(), &anim_ctx)?;
        }
    } else {
        out.write_count(0, &anim_ctx)?;
    }

    // 10. Draw order folder timelines.
    out.write_count(folder_timelines.len(), &anim_ctx)?;
    for t in folder_timelines {
        out.write_count(t.slots.len(), &anim_ctx)?;
        for &slot_idx in &t.slots {
            out.write_count(slot_idx, &anim_ctx)?;
        }
        out.write_count(t.frames.len(), &anim_ctx)?;
        for f in &t.frames {
            out.write_f32_be(f.time);
            write_draw_order_offsets(out, f.folder_draw_order.as_deref(), &anim_ctx)?;
        }
    }

    // 11. Event timeline.
    if let Some(t) = event_tl {
        out.write_count(t.events().len(), &anim_ctx)?;
        for ev in t.events() {
            let ev_data = ev.data();
            let ev_idx = *event_index_by_name.get(ev_data.name()).ok_or_else(|| {
                encode_err(format!(
                    "{anim_ctx}: event timeline references unknown event '{}'",
                    ev_data.name()
                ))
            })?;
            let setup_data = &data.events[ev_idx];
            out.write_f32_be(ev.time());
            out.write_count(ev_idx, &anim_ctx)?;
            out.write_varint_i32_zigzag(ev.int_value());
            out.write_f32_be(ev.float_value());
            // Wire decoder inherits `setup_data.string()` on `None` (`0x00`) and overrides on
            // `Some(s)` (including `Some("")` -> `0x01`).
            if ev.string() == setup_data.setup_pose().string() {
                out.write_string(None, &anim_ctx)?;
            } else {
                out.write_string(Some(ev.string()), &anim_ctx)?;
            }
            if !setup_data.audio_path().is_empty() {
                out.write_f32_be(ev.volume());
                out.write_f32_be(ev.balance());
            }
        }
    } else {
        out.write_count(0, &anim_ctx)?;
    }

    if nonessential {
        out.write_u32_be(color_to_rgba8888(anim.color()));
    }

    Ok(())
}

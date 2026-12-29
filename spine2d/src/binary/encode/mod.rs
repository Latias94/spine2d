mod animations;
mod attachments;
mod constraints;

use std::collections::HashMap;

use crate::{
    AttachmentData, BlendMode, Error, Inherit, MeshAttachmentData, RotateMode, ScaleYMode,
    SequenceMode, SkeletonData, SkinConstraintKind, SkinData, SpacingMode, Timeline,
    TransformProperty, export_version,
};

use super::writer::{
    BinaryOutput, StringTable, color_to_rgb888, color_to_rgba8888, encode_header_hash,
};

const DEFAULT_EXPORT_VERSION: &str = "4.3.00";

pub(super) struct EncodeCtx<'a> {
    pub(super) data: &'a SkeletonData,
    pub(super) skin_plan: &'a SkinWirePlan,
    pub(super) strings: &'a StringTable<'a>,
    pub(super) unified_map: &'a HashMap<(SkinConstraintKind, usize), usize>,
    pub(super) event_index_by_name: &'a HashMap<&'a str, usize>,
    pub(super) nonessential: bool,
    pub(super) scale: f32,
    pub(super) inv_scale: f32,
}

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

pub(super) fn encode_err(msg: impl Into<String>) -> Error {
    Error::BinaryEncode {
        message: msg.into(),
    }
}

pub(super) fn scale_f32(value: f32, inv_scale: f32, context: &str) -> Result<f32, Error> {
    let scaled = value * inv_scale;
    if !scaled.is_finite() {
        return Err(encode_err(format!(
            "{context}: value {value} overflows f32 after dividing by scale"
        )));
    }
    Ok(scaled)
}

pub(super) fn encode_inherit(inherit: Inherit) -> u8 {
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

pub(super) fn encode_scale_y_mode(mode: ScaleYMode) -> u8 {
    match mode {
        ScaleYMode::None => 0,
        ScaleYMode::Uniform => 1,
        ScaleYMode::Volume => 2,
    }
}

pub(super) fn encode_spacing_mode(mode: SpacingMode) -> u8 {
    match mode {
        SpacingMode::Length => 0,
        SpacingMode::Fixed => 1,
        SpacingMode::Percent => 2,
        SpacingMode::Proportional => 3,
    }
}

pub(super) fn encode_rotate_mode(mode: RotateMode) -> u8 {
    match mode {
        RotateMode::Tangent => 0,
        RotateMode::Chain => 1,
        RotateMode::ChainScale => 2,
    }
}

pub(super) fn encode_transform_property(prop: TransformProperty) -> u8 {
    match prop {
        TransformProperty::Rotate => 0,
        TransformProperty::X => 1,
        TransformProperty::Y => 2,
        TransformProperty::ScaleX => 3,
        TransformProperty::ScaleY => 4,
        TransformProperty::ShearY => 5,
    }
}

pub(super) fn encode_sequence_mode(mode: SequenceMode) -> i32 {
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

pub(super) struct SkinWirePlan {
    default_skin_old_idx: Option<usize>,
    default_has_attachments: bool,
    named_skin_old_indices: Vec<usize>,
    old_to_wire: Vec<Option<usize>>,
    pub(super) name_to_wire: HashMap<String, usize>,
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

    pub(super) fn resolve_linked_target<'a>(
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

    let mut event_index_by_name: HashMap<&str, usize> = HashMap::with_capacity(data.events.len());
    for (i, ev) in data.events.iter().enumerate() {
        event_index_by_name.entry(ev.name()).or_insert(i);
    }

    let enc = EncodeCtx {
        data,
        skin_plan: &skin_plan,
        strings: &strings,
        unified_map: &unified_map,
        event_index_by_name: &event_index_by_name,
        nonessential,
        scale: options.scale,
        inv_scale,
    };

    // 5. Constraints in unified order.
    let slider_anim_indices =
        constraints::write_constraints(&mut out, &enc, unified_constraints.as_ref())?;

    // 6. Default skin & Named skins.
    if let Some(def_idx) = skin_plan.default_skin_old_idx
        && skin_plan.default_has_attachments
    {
        attachments::write_skin_slots(&mut out, &enc, &data.skins[def_idx])?;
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
        attachments::write_skin_slots(&mut out, &enc, skin)?;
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
    out.write_count(data.animations.len(), "animations")?;
    for anim in &data.animations {
        animations::write_animation(&mut out, &enc, anim)?;
    }

    // 10. Slider animation bindings (in unified constraint order).
    for anim_idx in slider_anim_indices {
        out.write_count(anim_idx, "slider.animation")?;
    }

    Ok(out.into_vec())
}

use std::collections::HashSet;
use std::sync::Arc;

use crate::Error;

use super::{
    AttachmentData, BoneTimeline, Curve, FloatFrame, MeshVertices, PathConstraintTimeline,
    PhysicsConstraintTimeline, RotateFrame, SkeletonData, SkinConstraintKind, Timeline, Vec2Frame,
};

fn val_err(msg: impl Into<String>) -> Error {
    Error::Validation {
        message: msg.into(),
    }
}

fn check_finite(val: f32, field: &str, context: &str) -> Result<(), Error> {
    if !val.is_finite() {
        return Err(val_err(format!("{context}: non-finite {field}: {val}")));
    }
    Ok(())
}

fn check_finite_slice(vals: &[f32], field: &str, context: &str) -> Result<(), Error> {
    for (i, &val) in vals.iter().enumerate() {
        if !val.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite {field}[{i}]: {val}"
            )));
        }
    }
    Ok(())
}

fn validate_curve(curve: Curve, frame_idx: usize, context: &str) -> Result<(), Error> {
    if let Curve::Bezier { cx1, cy1, cx2, cy2 } = curve
        && (!cx1.is_finite() || !cy1.is_finite() || !cx2.is_finite() || !cy2.is_finite())
    {
        return Err(val_err(format!(
            "{context}: non-finite Bezier control point at frame {frame_idx}"
        )));
    }
    Ok(())
}

fn validate_curves<const N: usize>(
    curves: [Curve; N],
    frame_idx: usize,
    context: &str,
) -> Result<(), Error> {
    for curve in curves {
        validate_curve(curve, frame_idx, context)?;
    }
    Ok(())
}

fn validate_float_frames(frames: &[FloatFrame], context: &str) -> Result<(), Error> {
    for (idx, f) in frames.iter().enumerate() {
        if !f.time.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite timestamp {} at frame {idx}",
                f.time
            )));
        }
        if !f.value.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite value {} at frame {idx}",
                f.value
            )));
        }
        validate_curve(f.curve, idx, context)?;
    }
    Ok(())
}

fn validate_rotate_frames(frames: &[RotateFrame], context: &str) -> Result<(), Error> {
    for (idx, f) in frames.iter().enumerate() {
        if !f.time.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite timestamp {} at frame {idx}",
                f.time
            )));
        }
        if !f.angle.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite angle {} at frame {idx}",
                f.angle
            )));
        }
        validate_curve(f.curve, idx, context)?;
    }
    Ok(())
}

fn validate_vec2_frames(frames: &[Vec2Frame], context: &str) -> Result<(), Error> {
    for (idx, f) in frames.iter().enumerate() {
        if !f.time.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite timestamp {} at frame {idx}",
                f.time
            )));
        }
        if !f.x.is_finite() || !f.y.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite vector ({}, {}) at frame {idx}",
                f.x, f.y
            )));
        }
        validate_curves(f.curve, idx, context)?;
    }
    Ok(())
}

fn validate_frame_times(times: impl IntoIterator<Item = f32>, context: &str) -> Result<(), Error> {
    for (idx, t) in times.into_iter().enumerate() {
        if !t.is_finite() {
            return Err(val_err(format!(
                "{context}: non-finite timestamp {t} at frame {idx}"
            )));
        }
    }
    Ok(())
}

fn validate_permutation(indices: &[usize], len: usize, context: &str) -> Result<(), Error> {
    if indices.len() != len {
        return Err(val_err(format!(
            "{context}: permutation length {} != expected {len}",
            indices.len()
        )));
    }
    let mut seen = vec![false; len];
    for &idx in indices {
        if idx >= len {
            return Err(val_err(format!(
                "{context}: index {idx} out of bounds (len: {len})"
            )));
        }
        if seen[idx] {
            return Err(val_err(format!(
                "{context}: duplicate index {idx} breaks permutation invariant"
            )));
        }
        seen[idx] = true;
    }
    Ok(())
}

fn validate_mesh_vertices(
    verts: &MeshVertices,
    bone_count: usize,
    context: &str,
) -> Result<(), Error> {
    match verts {
        MeshVertices::Unweighted(pts) => {
            for (i, &[x, y]) in pts.iter().enumerate() {
                if !x.is_finite() || !y.is_finite() {
                    return Err(val_err(format!(
                        "{context}: non-finite vertex coordinate at vertex {i}"
                    )));
                }
            }
        }
        MeshVertices::Weighted(rows) => {
            for (v_idx, weights) in rows.iter().enumerate() {
                for (w_idx, w) in weights.iter().enumerate() {
                    if w.bone >= bone_count {
                        return Err(val_err(format!(
                            "{context}: weighted vertex {v_idx} weight {w_idx} references out-of-bounds bone {} (bones: {bone_count})",
                            w.bone
                        )));
                    }
                    if !w.x.is_finite() || !w.y.is_finite() || !w.weight.is_finite() {
                        return Err(val_err(format!(
                            "{context}: non-finite weight data at vertex {v_idx} weight {w_idx}"
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

impl SkeletonData {
    /// Validates structural, topological, and numeric invariants of this [`SkeletonData`].
    ///
    /// Invoked automatically by JSON and binary loaders before returning an `Arc<SkeletonData>`,
    /// and available publicly for manually constructed skeletons. Guards against:
    /// - bone parent cycles (which would otherwise overflow the stack during topological sorting),
    /// - out-of-bounds cross-table indices across slots, skins, attachments, constraints, and timelines,
    /// - invalid physics `step <= 0.0` or non-finite values (which would otherwise infinite-loop),
    /// - invalid mesh triangle indices or non-finite weights.
    pub fn validate(&self) -> Result<(), Error> {
        let bone_count = self.bones.len();
        let slot_count = self.slots.len();

        // 0. Header metadata finiteness.
        for (field, val) in [
            ("x", self.x),
            ("y", self.y),
            ("width", self.width),
            ("height", self.height),
            ("reference_scale", self.reference_scale),
            ("fps", self.fps),
        ] {
            check_finite(val, field, "skeleton header")?;
        }

        // 1. Bones: index consistency, finite setup pose, parent bounds, and iterative 3-color DAG acyclicity check.
        for (i, bone) in self.bones.iter().enumerate() {
            if bone.index != i {
                return Err(val_err(format!(
                    "bone '{}' index mismatch: expected {i}, got {}",
                    bone.name, bone.index
                )));
            }
            if !bone.length.is_finite() {
                return Err(val_err(format!(
                    "bone '{}' has non-finite length {}",
                    bone.name, bone.length
                )));
            }
            for (field, val) in [
                ("x", bone.x),
                ("y", bone.y),
                ("rotation", bone.rotation),
                ("scale_x", bone.scale_x),
                ("scale_y", bone.scale_y),
                ("shear_x", bone.shear_x),
                ("shear_y", bone.shear_y),
                ("icon_size", bone.icon_size),
                ("icon_rotation", bone.icon_rotation),
            ] {
                if !val.is_finite() {
                    return Err(val_err(format!(
                        "bone '{}' has non-finite setup {field}: {val}",
                        bone.name
                    )));
                }
            }
            check_finite_slice(&bone.color, "color", &format!("bone '{}'", bone.name))?;
            if let Some(parent) = bone.parent
                && parent >= bone_count
            {
                return Err(val_err(format!(
                    "bone '{}' references out-of-bounds parent {parent} (bones: {bone_count})",
                    bone.name
                )));
            }
        }

        // 0 = unvisited, 1 = visiting (on current chain), 2 = verified acyclic.
        let mut color = vec![0u8; bone_count];
        let mut chain = Vec::new();
        for start in 0..bone_count {
            if color[start] != 0 {
                continue;
            }
            chain.clear();
            let mut cur = Some(start);
            while let Some(idx) = cur {
                match color[idx] {
                    0 => {
                        color[idx] = 1;
                        chain.push(idx);
                        cur = self.bones[idx].parent;
                    }
                    1 => {
                        return Err(val_err(format!(
                            "cycle detected in bone parent hierarchy involving bone '{}' (index {idx})",
                            self.bones[idx].name
                        )));
                    }
                    _ => break,
                }
            }
            for &idx in &chain {
                color[idx] = 2;
            }
        }

        // 2. Slots: index consistency and bone bounds.
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.index != i {
                return Err(val_err(format!(
                    "slot '{}' index mismatch: expected {i}, got {}",
                    slot.name, slot.index
                )));
            }
            if slot.bone >= bone_count {
                return Err(val_err(format!(
                    "slot '{}' references out-of-bounds bone {} (bones: {bone_count})",
                    slot.name, slot.bone
                )));
            }
            let slot_ctx = format!("slot '{}'", slot.name);
            check_finite_slice(&slot.setup_pose.color, "color", &slot_ctx)?;
            check_finite_slice(&slot.setup_pose.dark_color, "dark_color", &slot_ctx)?;
        }

        // 3. Skins & Attachments.
        if let Some(def) = self.default_skin
            && def >= self.skins.len()
        {
            return Err(val_err(format!(
                "default_skin index {def} out of bounds (skins: {})",
                self.skins.len()
            )));
        }

        let mut validated_geometries: HashSet<usize> = HashSet::new();
        for skin in &self.skins {
            let skin_ctx = format!("skin '{}'", skin.name);
            check_finite_slice(&skin.color, "color", &skin_ctx)?;
            for &b in &skin.bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "skin '{}' references out-of-bounds bone {b} (bones: {bone_count})",
                        skin.name
                    )));
                }
            }
            for &c in &skin.constraints {
                let max = match c.kind {
                    SkinConstraintKind::Ik => self.ik_constraints.len(),
                    SkinConstraintKind::Transform => self.transform_constraints.len(),
                    SkinConstraintKind::Path => self.path_constraints.len(),
                    SkinConstraintKind::Physics => self.physics_constraints.len(),
                    SkinConstraintKind::Slider => self.slider_constraints.len(),
                };
                if c.index >= max {
                    return Err(val_err(format!(
                        "skin '{}' references out-of-bounds {:?} constraint {} (count: {max})",
                        skin.name, c.kind, c.index
                    )));
                }
            }
            for (&slot_idx, bucket) in &skin.attachments {
                if slot_idx >= slot_count {
                    return Err(val_err(format!(
                        "skin '{}' has attachment bucket for slot {slot_idx} beyond slot count {slot_count}",
                        skin.name
                    )));
                }
                for (placeholder, att) in bucket {
                    let ctx = format!(
                        "skin '{}', slot {slot_idx}, attachment '{placeholder}'",
                        skin.name
                    );
                    match att.as_ref() {
                        AttachmentData::Region(r) => {
                            if r.sequence.count == 0 {
                                return Err(val_err(format!("{ctx}: sequence count must be >= 1")));
                            }
                            for (field, val) in [
                                ("x", r.x),
                                ("y", r.y),
                                ("rotation", r.rotation),
                                ("scale_x", r.scale_x),
                                ("scale_y", r.scale_y),
                                ("width", r.width),
                                ("height", r.height),
                            ] {
                                if !val.is_finite() {
                                    return Err(val_err(format!(
                                        "{ctx}: non-finite region {field}: {val}"
                                    )));
                                }
                            }
                            check_finite_slice(&r.color, "color", &ctx)?;
                        }
                        AttachmentData::Mesh(m) => {
                            if m.sequence.count == 0 {
                                return Err(val_err(format!("{ctx}: sequence count must be >= 1")));
                            }
                            check_finite(m.width, "width", &ctx)?;
                            check_finite(m.height, "height", &ctx)?;
                            check_finite_slice(&m.color, "color", &ctx)?;
                            let geom_ptr = Arc::as_ptr(&m.geometry) as usize;
                            if validated_geometries.insert(geom_ptr) {
                                validate_mesh_vertices(&m.geometry.vertices, bone_count, &ctx)?;
                                let vcount = m.geometry.vertices.vertex_count();
                                if m.geometry.uvs.len() != vcount {
                                    return Err(val_err(format!(
                                        "{ctx}: uvs length {} != vertex count {vcount}",
                                        m.geometry.uvs.len()
                                    )));
                                }
                                for (ui, &[u, v]) in m.geometry.uvs.iter().enumerate() {
                                    if !u.is_finite() || !v.is_finite() {
                                        return Err(val_err(format!(
                                            "{ctx}: non-finite UV at vertex {ui} ([{u}, {v}])"
                                        )));
                                    }
                                }
                                if !m.geometry.hull_length.is_multiple_of(2)
                                    || m.geometry.hull_length > vcount * 2
                                {
                                    return Err(val_err(format!(
                                        "{ctx}: invalid hull_length {} for vertex count {vcount}",
                                        m.geometry.hull_length
                                    )));
                                }
                                if !m.geometry.triangles.len().is_multiple_of(3) {
                                    return Err(val_err(format!(
                                        "{ctx}: triangles length {} is not a multiple of 3",
                                        m.geometry.triangles.len()
                                    )));
                                }
                                for (ti, &idx) in m.geometry.triangles.iter().enumerate() {
                                    if (idx as usize) >= vcount {
                                        return Err(val_err(format!(
                                            "{ctx}: triangle index {ti} value {idx} >= vertex count {vcount}"
                                        )));
                                    }
                                }
                                for (ei, &edge) in m.geometry.edges.iter().enumerate() {
                                    if (edge as usize) >= vcount * 2 {
                                        return Err(val_err(format!(
                                            "{ctx}: edge index {ei} value {edge} >= world vertex count {}",
                                            vcount * 2
                                        )));
                                    }
                                }
                            }
                            for &tslot in &m.timeline_slots {
                                if tslot >= slot_count {
                                    return Err(val_err(format!(
                                        "{ctx}: timeline slot {tslot} out of bounds (slots: {slot_count})"
                                    )));
                                }
                            }
                        }
                        AttachmentData::Path(p) => {
                            validate_mesh_vertices(&p.vertices, bone_count, &ctx)?;
                            check_finite_slice(&p.lengths, "lengths", &ctx)?;
                            check_finite_slice(&p.color, "color", &ctx)?;
                        }
                        AttachmentData::BoundingBox(b) => {
                            validate_mesh_vertices(&b.vertices, bone_count, &ctx)?;
                            check_finite_slice(&b.color, "color", &ctx)?;
                        }
                        AttachmentData::Clipping(c) => {
                            validate_mesh_vertices(&c.vertices, bone_count, &ctx)?;
                            check_finite_slice(&c.color, "color", &ctx)?;
                            if let Some(end_slot) = c.end_slot
                                && end_slot >= slot_count
                            {
                                return Err(val_err(format!(
                                    "{ctx}: clipping end_slot {end_slot} out of bounds (slots: {slot_count})"
                                )));
                            }
                        }
                        AttachmentData::Point(p) => {
                            check_finite(p.x, "x", &ctx)?;
                            check_finite(p.y, "y", &ctx)?;
                            check_finite(p.rotation, "rotation", &ctx)?;
                            check_finite_slice(&p.color, "color", &ctx)?;
                        }
                    }
                }
            }
        }

        // 4. Constraints.
        for ik in &self.ik_constraints {
            let ctx = format!("IK constraint '{}'", ik.name);
            if ik.target >= bone_count {
                return Err(val_err(format!(
                    "{ctx} target bone {} out of bounds (bones: {bone_count})",
                    ik.target
                )));
            }
            for &b in &ik.bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "{ctx} bone {b} out of bounds (bones: {bone_count})"
                    )));
                }
            }
            check_finite(ik.mix, "mix", &ctx)?;
            check_finite(ik.softness, "softness", &ctx)?;
        }

        for tc in &self.transform_constraints {
            let ctx = format!("Transform constraint '{}'", tc.name);
            if tc.source >= bone_count {
                return Err(val_err(format!(
                    "{ctx} source bone {} out of bounds (bones: {bone_count})",
                    tc.source
                )));
            }
            for &b in &tc.bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "{ctx} bone {b} out of bounds (bones: {bone_count})"
                    )));
                }
            }
            check_finite_slice(&tc.offsets, "offsets", &ctx)?;
            for (field, val) in [
                ("mix_rotate", tc.mix_rotate),
                ("mix_x", tc.mix_x),
                ("mix_y", tc.mix_y),
                ("mix_scale_x", tc.mix_scale_x),
                ("mix_scale_y", tc.mix_scale_y),
                ("mix_shear_y", tc.mix_shear_y),
            ] {
                check_finite(val, field, &ctx)?;
            }
            for fp in &tc.properties {
                check_finite(fp.offset, "property.offset", &ctx)?;
                for tp in &fp.to {
                    check_finite(tp.offset, "property.to.offset", &ctx)?;
                    check_finite(tp.max, "property.to.max", &ctx)?;
                    check_finite(tp.scale, "property.to.scale", &ctx)?;
                }
            }
        }

        for pc in &self.path_constraints {
            let ctx = format!("Path constraint '{}'", pc.name);
            if pc.target >= slot_count {
                return Err(val_err(format!(
                    "{ctx} target slot {} out of bounds (slots: {slot_count})",
                    pc.target
                )));
            }
            for &b in &pc.bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "{ctx} bone {b} out of bounds (bones: {bone_count})"
                    )));
                }
            }
            for (field, val) in [
                ("offset_rotation", pc.offset_rotation),
                ("position", pc.position),
                ("spacing", pc.spacing),
                ("mix_rotate", pc.mix_rotate),
                ("mix_x", pc.mix_x),
                ("mix_y", pc.mix_y),
            ] {
                check_finite(val, field, &ctx)?;
            }
        }

        for ph in &self.physics_constraints {
            let ctx = format!("Physics constraint '{}'", ph.name);
            if ph.bone >= bone_count {
                return Err(val_err(format!(
                    "{ctx} bone {} out of bounds (bones: {bone_count})",
                    ph.bone
                )));
            }
            if !ph.step.is_finite() || ph.step < 1e-6 || ph.step > 1e6 {
                return Err(val_err(format!(
                    "{ctx} has invalid step {} (must be finite in [1e-6, 1e6])",
                    ph.step
                )));
            }
            if !ph.limit.is_finite() || ph.limit < 0.0 {
                return Err(val_err(format!(
                    "{ctx} has invalid limit {} (must be finite and >= 0)",
                    ph.limit
                )));
            }
            for (field, val) in [
                ("x", ph.x),
                ("y", ph.y),
                ("rotate", ph.rotate),
                ("scale_x", ph.scale_x),
                ("shear_x", ph.shear_x),
                ("inertia", ph.inertia),
                ("strength", ph.strength),
                ("damping", ph.damping),
                ("mass_inverse", ph.mass_inverse),
                ("wind", ph.wind),
                ("gravity", ph.gravity),
                ("mix", ph.mix),
            ] {
                check_finite(val, field, &ctx)?;
            }
        }

        for sl in &self.slider_constraints {
            let ctx = format!("Slider constraint '{}'", sl.name);
            if let Some(b) = sl.bone
                && b >= bone_count
            {
                return Err(val_err(format!(
                    "{ctx} bone {b} out of bounds (bones: {bone_count})"
                )));
            }
            if let Some(anim_idx) = sl.animation
                && anim_idx >= self.animations.len()
            {
                return Err(val_err(format!(
                    "{ctx} animation {anim_idx} out of bounds (animations: {})",
                    self.animations.len()
                )));
            }
            for (field, val) in [
                ("setup_time", sl.setup_time),
                ("setup_mix", sl.setup_mix),
                ("property_offset", sl.property_offset),
                ("offset", sl.offset),
                ("max", sl.max),
                ("scale", sl.scale),
            ] {
                check_finite(val, field, &ctx)?;
            }
        }

        // 4b. Events.
        for ev in &self.events {
            let ctx = format!("event '{}'", ev.name());
            let pose = ev.setup_pose();
            check_finite(pose.float_value(), "float", &ctx)?;
            check_finite(pose.volume(), "volume", &ctx)?;
            check_finite(pose.balance(), "balance", &ctx)?;
        }

        // 5. Animations & Timelines.
        for anim in &self.animations {
            if !anim.duration.is_finite() || anim.duration < 0.0 {
                return Err(val_err(format!(
                    "animation '{}' has invalid duration {}",
                    anim.name, anim.duration
                )));
            }
            let anim_color_ctx = format!("animation '{}'", anim.name);
            check_finite_slice(&anim.color, "color", &anim_color_ctx)?;
            for &b in &anim.affected_bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "animation '{}' affected bone {b} out of bounds (bones: {bone_count})",
                        anim.name
                    )));
                }
            }
            for tl in &anim.timelines {
                match tl {
                    Timeline::Event(t) => {
                        let ctx = format!("animation '{}' event timeline", anim.name);
                        validate_frame_times(t.events().iter().map(|e| e.time()), &ctx)?;
                        for (ei, e) in t.events().iter().enumerate() {
                            check_finite(e.float_value(), &format!("event[{ei}].float"), &ctx)?;
                            check_finite(e.volume(), &format!("event[{ei}].volume"), &ctx)?;
                            check_finite(e.balance(), &format!("event[{ei}].balance"), &ctx)?;
                        }
                    }
                    Timeline::SlotAttachment(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' attachment timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        validate_frame_times(
                            t.frames.iter().map(|f| f.time),
                            &format!("animation '{}' attachment timeline", anim.name),
                        )?;
                    }
                    Timeline::Deform(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' deform timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        let ctx = format!("animation '{}' deform timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        if let Some(setup) = t.setup_vertices.as_deref() {
                            if setup.len() != t.vertex_count {
                                return Err(val_err(format!(
                                    "animation '{}' deform setup_vertices length {} != {}",
                                    anim.name,
                                    setup.len(),
                                    t.vertex_count
                                )));
                            }
                            check_finite_slice(setup, "setup_vertices", &ctx)?;
                        }
                        for (fi, f) in t.frames.iter().enumerate() {
                            if f.vertices.len() != t.vertex_count {
                                return Err(val_err(format!(
                                    "animation '{}' deform frame {fi} vertex length {} != {}",
                                    anim.name,
                                    f.vertices.len(),
                                    t.vertex_count
                                )));
                            }
                            check_finite_slice(
                                &f.vertices,
                                &format!("frame[{fi}].vertices"),
                                &ctx,
                            )?;
                            validate_curve(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::Sequence(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' sequence timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        let ctx = format!("animation '{}' sequence timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            check_finite(f.delay, &format!("frame[{fi}].delay"), &ctx)?;
                        }
                    }
                    Timeline::Bone(b) => {
                        let bi = b.bone_index();
                        if bi >= bone_count {
                            return Err(val_err(format!(
                                "animation '{}' bone timeline bone {bi} out of bounds",
                                anim.name
                            )));
                        }
                        let ctx = format!("animation '{}' bone {bi} timeline", anim.name);
                        match b {
                            BoneTimeline::Rotate(t) => validate_rotate_frames(&t.frames, &ctx)?,
                            BoneTimeline::Translate(t) => validate_vec2_frames(&t.frames, &ctx)?,
                            BoneTimeline::TranslateX(t) => validate_float_frames(&t.frames, &ctx)?,
                            BoneTimeline::TranslateY(t) => validate_float_frames(&t.frames, &ctx)?,
                            BoneTimeline::Scale(t) => validate_vec2_frames(&t.frames, &ctx)?,
                            BoneTimeline::ScaleX(t) => validate_float_frames(&t.frames, &ctx)?,
                            BoneTimeline::ScaleY(t) => validate_float_frames(&t.frames, &ctx)?,
                            BoneTimeline::Shear(t) => validate_vec2_frames(&t.frames, &ctx)?,
                            BoneTimeline::ShearX(t) => validate_float_frames(&t.frames, &ctx)?,
                            BoneTimeline::ShearY(t) => validate_float_frames(&t.frames, &ctx)?,
                            BoneTimeline::Inherit(t) => {
                                validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?
                            }
                        }
                    }
                    Timeline::SlotColor(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' color timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        let ctx = format!("animation '{}' color timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            check_finite_slice(&f.color, &format!("frame[{fi}].color"), &ctx)?;
                            validate_curves(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::SlotRgb(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' rgb timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        let ctx = format!("animation '{}' rgb timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            check_finite_slice(&f.color, &format!("frame[{fi}].color"), &ctx)?;
                            validate_curves(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::SlotAlpha(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' alpha timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        let ctx = format!("animation '{}' alpha timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            check_finite(f.alpha, &format!("frame[{fi}].alpha"), &ctx)?;
                            validate_curve(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::SlotRgba2(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' rgba2 timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        let ctx = format!("animation '{}' rgba2 timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            check_finite_slice(&f.light, &format!("frame[{fi}].light"), &ctx)?;
                            check_finite_slice(&f.dark, &format!("frame[{fi}].dark"), &ctx)?;
                            validate_curves(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::SlotRgb2(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' rgb2 timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                        let ctx = format!("animation '{}' rgb2 timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            check_finite_slice(&f.light, &format!("frame[{fi}].light"), &ctx)?;
                            check_finite_slice(&f.dark, &format!("frame[{fi}].dark"), &ctx)?;
                            validate_curves(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::IkConstraint(t) => {
                        if t.constraint_index >= self.ik_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' IK timeline constraint {} out of bounds",
                                anim.name, t.constraint_index
                            )));
                        }
                        let ctx = format!("animation '{}' IK timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            check_finite(f.mix, &format!("frame[{fi}].mix"), &ctx)?;
                            check_finite(f.softness, &format!("frame[{fi}].softness"), &ctx)?;
                            validate_curves(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::TransformConstraint(t) => {
                        if t.constraint_index >= self.transform_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' transform timeline constraint {} out of bounds",
                                anim.name, t.constraint_index
                            )));
                        }
                        let ctx = format!("animation '{}' transform timeline", anim.name);
                        validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            for (field, val) in [
                                ("mix_rotate", f.mix_rotate),
                                ("mix_x", f.mix_x),
                                ("mix_y", f.mix_y),
                                ("mix_scale_x", f.mix_scale_x),
                                ("mix_scale_y", f.mix_scale_y),
                                ("mix_shear_y", f.mix_shear_y),
                            ] {
                                check_finite(val, &format!("frame[{fi}].{field}"), &ctx)?;
                            }
                            validate_curves(f.curve, fi, &ctx)?;
                        }
                    }
                    Timeline::PathConstraint(p) => {
                        let ctx = format!("animation '{}' path timeline", anim.name);
                        let ci = match p {
                            PathConstraintTimeline::Position(t) => {
                                validate_float_frames(&t.frames, &ctx)?;
                                t.constraint_index
                            }
                            PathConstraintTimeline::Spacing(t) => {
                                validate_float_frames(&t.frames, &ctx)?;
                                t.constraint_index
                            }
                            PathConstraintTimeline::Mix(t) => {
                                validate_frame_times(t.frames.iter().map(|f| f.time), &ctx)?;
                                for (fi, f) in t.frames.iter().enumerate() {
                                    check_finite(
                                        f.mix_rotate,
                                        &format!("frame[{fi}].mix_rotate"),
                                        &ctx,
                                    )?;
                                    check_finite(f.mix_x, &format!("frame[{fi}].mix_x"), &ctx)?;
                                    check_finite(f.mix_y, &format!("frame[{fi}].mix_y"), &ctx)?;
                                    validate_curves(f.curve, fi, &ctx)?;
                                }
                                t.constraint_index
                            }
                        };
                        if ci >= self.path_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' path timeline constraint {ci} out of bounds",
                                anim.name
                            )));
                        }
                    }
                    Timeline::PhysicsConstraint(p) => {
                        let ctx = format!("animation '{}' physics timeline", anim.name);
                        let ci = match p {
                            PhysicsConstraintTimeline::Inertia(t)
                            | PhysicsConstraintTimeline::Strength(t)
                            | PhysicsConstraintTimeline::Damping(t)
                            | PhysicsConstraintTimeline::Mass(t)
                            | PhysicsConstraintTimeline::Wind(t)
                            | PhysicsConstraintTimeline::Gravity(t)
                            | PhysicsConstraintTimeline::Mix(t) => {
                                validate_float_frames(&t.frames, &ctx)?;
                                t.constraint_index
                            }
                        };
                        if ci < -1 || (ci >= 0 && (ci as usize) >= self.physics_constraints.len()) {
                            return Err(val_err(format!(
                                "animation '{}' physics timeline constraint {ci} out of bounds",
                                anim.name
                            )));
                        }
                    }
                    Timeline::PhysicsReset(t) => {
                        let ci = t.constraint_index;
                        if ci < -1 || (ci >= 0 && (ci as usize) >= self.physics_constraints.len()) {
                            return Err(val_err(format!(
                                "animation '{}' physics reset timeline constraint {ci} out of bounds",
                                anim.name
                            )));
                        }
                        validate_frame_times(
                            t.frames.iter().copied(),
                            &format!("animation '{}' physics reset timeline", anim.name),
                        )?;
                    }
                    Timeline::SliderTime(t) | Timeline::SliderMix(t) => {
                        if t.constraint_index >= self.slider_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' slider timeline constraint {} out of bounds",
                                anim.name, t.constraint_index
                            )));
                        }
                        validate_float_frames(
                            &t.frames,
                            &format!("animation '{}' slider timeline", anim.name),
                        )?;
                    }
                    Timeline::DrawOrder(t) => {
                        validate_frame_times(
                            t.frames.iter().map(|f| f.time),
                            &format!("animation '{}' drawOrder timeline", anim.name),
                        )?;
                        for (fi, f) in t.frames.iter().enumerate() {
                            if let Some(order) = &f.draw_order_to_setup_index {
                                validate_permutation(
                                    order,
                                    slot_count,
                                    &format!("animation '{}' drawOrder frame {fi}", anim.name),
                                )?;
                            }
                        }
                    }
                    Timeline::DrawOrderFolder(t) => {
                        validate_frame_times(
                            t.frames.iter().map(|f| f.time),
                            &format!("animation '{}' drawOrder folder timeline", anim.name),
                        )?;
                        let mut seen_slots = vec![false; slot_count];
                        for &s in &t.slots {
                            if s >= slot_count {
                                return Err(val_err(format!(
                                    "animation '{}' drawOrder folder slot {s} out of bounds",
                                    anim.name
                                )));
                            }
                            if seen_slots[s] {
                                return Err(val_err(format!(
                                    "animation '{}' drawOrder folder contains duplicate slot {s}",
                                    anim.name
                                )));
                            }
                            seen_slots[s] = true;
                        }
                        for (fi, f) in t.frames.iter().enumerate() {
                            if let Some(order) = &f.folder_draw_order {
                                validate_permutation(
                                    order,
                                    t.slots.len(),
                                    &format!(
                                        "animation '{}' drawOrder folder frame {fi}",
                                        anim.name
                                    ),
                                )?;
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

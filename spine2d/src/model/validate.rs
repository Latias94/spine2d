use crate::Error;

use super::{
    AttachmentData, BoneTimeline, MeshVertices, PathConstraintTimeline, PhysicsConstraintTimeline,
    SkeletonData, SkinConstraintKind, Timeline,
};

fn val_err(msg: impl Into<String>) -> Error {
    Error::Validation {
        message: msg.into(),
    }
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

        // 1. Bones: index consistency, parent bounds, and iterative 3-color DAG acyclicity check.
        for (i, bone) in self.bones.iter().enumerate() {
            if bone.index != i {
                return Err(val_err(format!(
                    "bone '{}' index mismatch: expected {i}, got {}",
                    bone.name, bone.index
                )));
            }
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

        for skin in &self.skins {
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
            if skin.attachments.len() > slot_count {
                return Err(val_err(format!(
                    "skin '{}' has attachment bucket for slot {} beyond slot count {slot_count}",
                    skin.name,
                    skin.attachments.len() - 1
                )));
            }
            for (slot_idx, bucket) in skin.attachments.iter().enumerate() {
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
                        }
                        AttachmentData::Mesh(m) => {
                            if m.sequence.count == 0 {
                                return Err(val_err(format!("{ctx}: sequence count must be >= 1")));
                            }
                            validate_mesh_vertices(&m.geometry.vertices, bone_count, &ctx)?;
                            let vcount = m.geometry.vertices.vertex_count();
                            if m.geometry.uvs.len() != vcount {
                                return Err(val_err(format!(
                                    "{ctx}: uvs length {} != vertex count {vcount}",
                                    m.geometry.uvs.len()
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
                        }
                        AttachmentData::BoundingBox(b) => {
                            validate_mesh_vertices(&b.vertices, bone_count, &ctx)?;
                        }
                        AttachmentData::Clipping(c) => {
                            validate_mesh_vertices(&c.vertices, bone_count, &ctx)?;
                            if let Some(end_slot) = c.end_slot
                                && end_slot >= slot_count
                            {
                                return Err(val_err(format!(
                                    "{ctx}: clipping end_slot {end_slot} out of bounds (slots: {slot_count})"
                                )));
                            }
                        }
                        AttachmentData::Point(_) => {}
                    }
                }
            }
        }

        // 4. Constraints.
        for ik in &self.ik_constraints {
            if ik.target >= bone_count {
                return Err(val_err(format!(
                    "IK constraint '{}' target bone {} out of bounds (bones: {bone_count})",
                    ik.name, ik.target
                )));
            }
            for &b in &ik.bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "IK constraint '{}' bone {b} out of bounds (bones: {bone_count})",
                        ik.name
                    )));
                }
            }
        }

        for tc in &self.transform_constraints {
            if tc.source >= bone_count {
                return Err(val_err(format!(
                    "Transform constraint '{}' source bone {} out of bounds (bones: {bone_count})",
                    tc.name, tc.source
                )));
            }
            for &b in &tc.bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "Transform constraint '{}' bone {b} out of bounds (bones: {bone_count})",
                        tc.name
                    )));
                }
            }
        }

        for pc in &self.path_constraints {
            if pc.target >= slot_count {
                return Err(val_err(format!(
                    "Path constraint '{}' target slot {} out of bounds (slots: {slot_count})",
                    pc.name, pc.target
                )));
            }
            for &b in &pc.bones {
                if b >= bone_count {
                    return Err(val_err(format!(
                        "Path constraint '{}' bone {b} out of bounds (bones: {bone_count})",
                        pc.name
                    )));
                }
            }
        }

        for ph in &self.physics_constraints {
            if ph.bone >= bone_count {
                return Err(val_err(format!(
                    "Physics constraint '{}' bone {} out of bounds (bones: {bone_count})",
                    ph.name, ph.bone
                )));
            }
            if !ph.step.is_finite() || ph.step <= 0.0 {
                return Err(val_err(format!(
                    "Physics constraint '{}' has invalid step {} (must be finite and > 0)",
                    ph.name, ph.step
                )));
            }
            if !ph.limit.is_finite() || ph.limit < 0.0 {
                return Err(val_err(format!(
                    "Physics constraint '{}' has invalid limit {} (must be finite and >= 0)",
                    ph.name, ph.limit
                )));
            }
        }

        for sl in &self.slider_constraints {
            if let Some(b) = sl.bone
                && b >= bone_count
            {
                return Err(val_err(format!(
                    "Slider constraint '{}' bone {b} out of bounds (bones: {bone_count})",
                    sl.name
                )));
            }
            if let Some(anim_idx) = sl.animation
                && anim_idx >= self.animations.len()
            {
                return Err(val_err(format!(
                    "Slider constraint '{}' animation {anim_idx} out of bounds (animations: {})",
                    sl.name,
                    self.animations.len()
                )));
            }
        }

        // 5. Animations & Timelines.
        for anim in &self.animations {
            if !anim.duration.is_finite() || anim.duration < 0.0 {
                return Err(val_err(format!(
                    "animation '{}' has invalid duration {}",
                    anim.name, anim.duration
                )));
            }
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
                    Timeline::Event(_) => {}
                    Timeline::SlotAttachment(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' attachment timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                    }
                    Timeline::Deform(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' deform timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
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
                        }
                    }
                    Timeline::Sequence(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' sequence timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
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
                        let empty = match b {
                            BoneTimeline::Rotate(t) => t.frames.is_empty(),
                            BoneTimeline::Translate(t) => t.frames.is_empty(),
                            BoneTimeline::TranslateX(t) => t.frames.is_empty(),
                            BoneTimeline::TranslateY(t) => t.frames.is_empty(),
                            BoneTimeline::Scale(t) => t.frames.is_empty(),
                            BoneTimeline::ScaleX(t) => t.frames.is_empty(),
                            BoneTimeline::ScaleY(t) => t.frames.is_empty(),
                            BoneTimeline::Shear(t) => t.frames.is_empty(),
                            BoneTimeline::ShearX(t) => t.frames.is_empty(),
                            BoneTimeline::ShearY(t) => t.frames.is_empty(),
                            BoneTimeline::Inherit(t) => t.frames.is_empty(),
                        };
                        let _ = empty;
                    }
                    Timeline::SlotColor(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' color timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                    }
                    Timeline::SlotRgb(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' rgb timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                    }
                    Timeline::SlotAlpha(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' alpha timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                    }
                    Timeline::SlotRgba2(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' rgba2 timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                    }
                    Timeline::SlotRgb2(t) => {
                        if t.slot_index >= slot_count {
                            return Err(val_err(format!(
                                "animation '{}' rgb2 timeline slot {} out of bounds",
                                anim.name, t.slot_index
                            )));
                        }
                    }
                    Timeline::IkConstraint(t) => {
                        if t.constraint_index >= self.ik_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' IK timeline constraint {} out of bounds",
                                anim.name, t.constraint_index
                            )));
                        }
                    }
                    Timeline::TransformConstraint(t) => {
                        if t.constraint_index >= self.transform_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' transform timeline constraint {} out of bounds",
                                anim.name, t.constraint_index
                            )));
                        }
                    }
                    Timeline::PathConstraint(p) => {
                        let ci = match p {
                            PathConstraintTimeline::Position(t) => t.constraint_index,
                            PathConstraintTimeline::Spacing(t) => t.constraint_index,
                            PathConstraintTimeline::Mix(t) => t.constraint_index,
                        };
                        if ci >= self.path_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' path timeline constraint {ci} out of bounds",
                                anim.name
                            )));
                        }
                    }
                    Timeline::PhysicsConstraint(p) => {
                        let ci = match p {
                            PhysicsConstraintTimeline::Inertia(t)
                            | PhysicsConstraintTimeline::Strength(t)
                            | PhysicsConstraintTimeline::Damping(t)
                            | PhysicsConstraintTimeline::Mass(t)
                            | PhysicsConstraintTimeline::Wind(t)
                            | PhysicsConstraintTimeline::Gravity(t)
                            | PhysicsConstraintTimeline::Mix(t) => t.constraint_index,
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
                    }
                    Timeline::SliderTime(t) | Timeline::SliderMix(t) => {
                        if t.constraint_index >= self.slider_constraints.len() {
                            return Err(val_err(format!(
                                "animation '{}' slider timeline constraint {} out of bounds",
                                anim.name, t.constraint_index
                            )));
                        }
                    }
                    Timeline::DrawOrder(t) => {
                        for (fi, f) in t.frames.iter().enumerate() {
                            if let Some(order) = &f.draw_order_to_setup_index {
                                if order.len() != slot_count {
                                    return Err(val_err(format!(
                                        "animation '{}' drawOrder frame {fi} length {} != slot count {slot_count}",
                                        anim.name,
                                        order.len()
                                    )));
                                }
                                for &s in order {
                                    if s >= slot_count {
                                        return Err(val_err(format!(
                                            "animation '{}' drawOrder frame {fi} slot {s} out of bounds",
                                            anim.name
                                        )));
                                    }
                                }
                            }
                        }
                    }
                    Timeline::DrawOrderFolder(t) => {
                        for &s in &t.slots {
                            if s >= slot_count {
                                return Err(val_err(format!(
                                    "animation '{}' drawOrder folder slot {s} out of bounds",
                                    anim.name
                                )));
                            }
                        }
                        for (fi, f) in t.frames.iter().enumerate() {
                            if let Some(order) = &f.folder_draw_order {
                                if order.len() != t.slots.len() {
                                    return Err(val_err(format!(
                                        "animation '{}' drawOrder folder frame {fi} length {} != folder slot count {}",
                                        anim.name,
                                        order.len(),
                                        t.slots.len()
                                    )));
                                }
                                for &s in order {
                                    if s >= t.slots.len() {
                                        return Err(val_err(format!(
                                            "animation '{}' drawOrder folder frame {fi} folder slot index {s} out of bounds (folder slots: {})",
                                            anim.name,
                                            t.slots.len()
                                        )));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

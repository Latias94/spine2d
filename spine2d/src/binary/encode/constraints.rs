use crate::{
    Error, PositionMode, ScaleYMode, SkinConstraintEntry, SkinConstraintKind, SpacingMode,
};

use super::super::writer::BinaryOutput;
use super::{
    EncodeCtx, encode_err, encode_rotate_mode, encode_scale_y_mode, encode_spacing_mode,
    encode_transform_property, scale_f32,
};

const CONSTRAINT_IK: u8 = 0;
const CONSTRAINT_PATH: u8 = 1;
const CONSTRAINT_TRANSFORM: u8 = 2;
const CONSTRAINT_PHYSICS: u8 = 3;
const CONSTRAINT_SLIDER: u8 = 4;

pub(super) fn write_constraints(
    out: &mut BinaryOutput,
    ctx: &EncodeCtx<'_>,
    unified_constraints: &[SkinConstraintEntry],
) -> Result<Vec<usize>, Error> {
    out.write_count(unified_constraints.len(), "constraints")?;
    let mut slider_anim_indices: Vec<usize> = Vec::with_capacity(ctx.data.slider_constraints.len());
    for &entry in unified_constraints.iter() {
        match entry.kind {
            SkinConstraintKind::Ik => {
                let ik = &ctx.data.ik_constraints[entry.index];
                let label = format!("ik constraint '{}'", ik.name);
                out.write_string(Some(&ik.name), &label)?;
                out.write_u8(CONSTRAINT_IK);
                out.write_count(ik.bones.len(), &label)?;
                for &b in &ik.bones {
                    out.write_count(b, &label)?;
                }
                out.write_count(ik.target, &label)?;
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
                    out.write_f32_be(scale_f32(ik.softness, ctx.inv_scale, &label)?);
                }
            }
            SkinConstraintKind::Transform => {
                let tc = &ctx.data.transform_constraints[entry.index];
                let label = format!("transform constraint '{}'", tc.name);
                if tc.properties.len() > 7 {
                    return Err(encode_err(format!(
                        "{label}: properties count {} exceeds 3-bit wire maximum 7",
                        tc.properties.len()
                    )));
                }
                out.write_string(Some(&tc.name), &label)?;
                out.write_u8(CONSTRAINT_TRANSFORM);
                out.write_count(tc.bones.len(), &label)?;
                for &b in &tc.bones {
                    out.write_count(b, &label)?;
                }
                out.write_count(tc.source, &label)?;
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
                            "{label}: transform property to_count {} exceeds signed byte limit (127)",
                            fp.to.len()
                        )));
                    }
                    let from_scale = crate::codec::transform_property_scale(fp.property, ctx.scale);
                    out.write_u8(encode_transform_property(fp.property));
                    out.write_f32_be(scale_f32(fp.offset, 1.0 / from_scale, &label)?);
                    out.write_u8(fp.to.len() as u8);
                    for tp in &fp.to {
                        let to_scale =
                            crate::codec::transform_property_scale(tp.property, ctx.scale);
                        out.write_u8(encode_transform_property(tp.property));
                        out.write_f32_be(scale_f32(tp.offset, 1.0 / to_scale, &label)?);
                        out.write_f32_be(scale_f32(tp.max, 1.0 / to_scale, &label)?);
                        out.write_f32_be(scale_f32(tp.scale, from_scale / to_scale, &label)?);
                    }
                }
                let off_scales = [1.0, ctx.inv_scale, ctx.inv_scale, 1.0, 1.0, 1.0];
                let mut off_flags = 0u8;
                for (bit, &val) in tc.offsets.iter().enumerate() {
                    if val != 0.0 {
                        off_flags |= 1 << bit;
                    }
                }
                out.write_u8(off_flags);
                for (bit, (&val, s)) in tc.offsets.iter().zip(off_scales).enumerate() {
                    if (off_flags & (1 << bit)) != 0 {
                        out.write_f32_be(scale_f32(val, s, &label)?);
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
                let pc = &ctx.data.path_constraints[entry.index];
                let label = format!("path constraint '{}'", pc.name);
                out.write_string(Some(&pc.name), &label)?;
                out.write_u8(CONSTRAINT_PATH);
                out.write_count(pc.bones.len(), &label)?;
                for &b in &pc.bones {
                    out.write_count(b, &label)?;
                }
                out.write_count(pc.target, &label)?;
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
                    scale_f32(pc.position, ctx.inv_scale, &label)?
                } else {
                    pc.position
                };
                out.write_f32_be(pos);
                let spacing = if matches!(pc.spacing_mode, SpacingMode::Length | SpacingMode::Fixed)
                {
                    scale_f32(pc.spacing, ctx.inv_scale, &label)?
                } else {
                    pc.spacing
                };
                out.write_f32_be(spacing);
                out.write_f32_be(pc.mix_rotate);
                out.write_f32_be(pc.mix_x);
                out.write_f32_be(pc.mix_y);
            }
            SkinConstraintKind::Physics => {
                let ph = &ctx.data.physics_constraints[entry.index];
                let label = format!("physics constraint '{}'", ph.name);
                let fps_f = (1.0 / ph.step).round();
                if !fps_f.is_finite() || !(1.0..=255.0).contains(&fps_f) {
                    return Err(encode_err(format!(
                        "{label}: step {} maps to fps {fps_f}, outside Spine .skel u8 range 1..=255",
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
                                "{label}: negative scale_x {} cannot be encoded with ScaleYMode::None",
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
                                "{label}: scale_x {} with ScaleYMode::Uniform cannot be represented distinctly in .skel",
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
                                    "{label}: tiny positive scale_x {} with ScaleYMode::Volume underflows -2.0 - scale_x in f32",
                                    ph.scale_x
                                )));
                            }
                        } else {
                            return Err(encode_err(format!(
                                "{label}: negative scale_x {} cannot be encoded with ScaleYMode::Volume",
                                ph.scale_x
                            )));
                        }
                    }
                };

                let limit_unscaled = scale_f32(ph.limit, ctx.inv_scale, &label)?;
                let write_limit = limit_unscaled != 5000.0;
                let write_mass_inverse = ph.mass_inverse != 1.0;

                out.write_string(Some(&ph.name), &label)?;
                out.write_u8(CONSTRAINT_PHYSICS);
                out.write_count(ph.bone, &label)?;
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
                let sl = &ctx.data.slider_constraints[entry.index];
                let label = format!("slider constraint '{}'", sl.name);
                let anim_idx = sl
                    .animation
                    .filter(|&idx| idx < ctx.data.animations.len())
                    .or_else(|| {
                        sl.animation_name
                            .as_deref()
                            .and_then(|name| ctx.data.find_animation_index(name))
                    })
                    .ok_or_else(|| {
                        encode_err(format!(
                            "{label}: slider constraint must reference a valid animation for .skel encoding"
                        ))
                    })?;
                slider_anim_indices.push(anim_idx);

                let has_bone = sl.bone.is_some();
                if has_bone && sl.property.is_none() {
                    return Err(encode_err(format!(
                        "{label}: bone-driven slider constraint must specify a valid TransformProperty"
                    )));
                }

                out.write_string(Some(&sl.name), &label)?;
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
                    if ctx.nonessential && sl.max != 0.0 {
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
                    let prop_scale = crate::codec::transform_property_scale(prop, ctx.scale);
                    out.write_count(bone_idx, &label)?;
                    out.write_f32_be(scale_f32(sl.property_offset, 1.0 / prop_scale, &label)?);
                    out.write_u8(encode_transform_property(prop));
                    out.write_f32_be(sl.offset);
                    out.write_f32_be(scale_f32(sl.scale, prop_scale, &label)?);
                }
            }
        }
    }

    Ok(slider_anim_indices)
}

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;

use crate::{
    AttachmentData, BlendMode, BoneData, Error, EventData, EventDataId, IdAllocator,
    IkConstraintData, Inherit, LoadLimits, PathConstraintData, PhysicsConstraintData, PositionMode,
    RotateMode, ScaleYMode, SkeletonData, SkeletonDataId, SkinConstraintEntry, SkinConstraintKind,
    SkinData, SliderConstraintData, SlotData, SlotSetupPose, SpacingMode, TransformConstraintData,
    TransformFromProperty, TransformProperty, TransformToProperty, export_version,
};

use super::animations::read_animation;
use super::attachments::{PendingBinaryLinkedMesh, read_attachment};
use super::reader::{BinaryInput, rgb888_to_color, rgba8888_to_color};

const CONSTRAINT_IK: u8 = 0;
const CONSTRAINT_PATH: u8 = 1;
const CONSTRAINT_TRANSFORM: u8 = 2;
const CONSTRAINT_PHYSICS: u8 = 3;
const CONSTRAINT_SLIDER: u8 = 4;

pub(crate) fn decode_inherit(raw: u8, context: &str) -> Result<Inherit, Error> {
    match raw {
        0 => Ok(Inherit::Normal),
        1 => Ok(Inherit::OnlyTranslation),
        2 => Ok(Inherit::NoRotationOrReflection),
        3 => Ok(Inherit::NoScale),
        4 => Ok(Inherit::NoScaleOrReflection),
        other => Err(Error::BinaryParse {
            message: format!("{context}: invalid inherit enum {other}"),
        }),
    }
}

fn decode_blend_mode(raw: u32, context: &str) -> Result<BlendMode, Error> {
    match raw {
        0 => Ok(BlendMode::Normal),
        1 => Ok(BlendMode::Additive),
        2 => Ok(BlendMode::Multiply),
        3 => Ok(BlendMode::Screen),
        other => Err(Error::BinaryParse {
            message: format!("{context}: invalid blend mode enum {other}"),
        }),
    }
}

fn decode_scale_y_mode(raw: u8, context: &str) -> Result<ScaleYMode, Error> {
    match raw {
        0 => Ok(ScaleYMode::None),
        1 => Ok(ScaleYMode::Uniform),
        2 => Ok(ScaleYMode::Volume),
        other => Err(Error::BinaryParse {
            message: format!("{context}: invalid scaleY mode enum {other}"),
        }),
    }
}

pub(crate) fn decode_path_position_mode_from_flags(flags: u8) -> PositionMode {
    match (flags >> 1) & 1 {
        0 => PositionMode::Fixed,
        _ => PositionMode::Percent,
    }
}

fn decode_spacing_mode(raw: u8) -> SpacingMode {
    match raw {
        0 => SpacingMode::Length,
        1 => SpacingMode::Fixed,
        2 => SpacingMode::Percent,
        _ => SpacingMode::Proportional,
    }
}

fn decode_rotate_mode(raw: u8, context: &str) -> Result<RotateMode, Error> {
    match raw {
        0 => Ok(RotateMode::Tangent),
        1 => Ok(RotateMode::Chain),
        2 => Ok(RotateMode::ChainScale),
        other => Err(Error::BinaryParse {
            message: format!("{context}: invalid path rotateMode enum {other}"),
        }),
    }
}

fn decode_transform_property(raw: u8) -> Option<TransformProperty> {
    match raw {
        0 => Some(TransformProperty::Rotate),
        1 => Some(TransformProperty::X),
        2 => Some(TransformProperty::Y),
        3 => Some(TransformProperty::ScaleX),
        4 => Some(TransformProperty::ScaleY),
        5 => Some(TransformProperty::ShearY),
        _ => None,
    }
}

fn transform_property_scale(prop: TransformProperty, scale: f32) -> f32 {
    if matches!(prop, TransformProperty::X | TransformProperty::Y) {
        scale
    } else {
        1.0
    }
}

pub(crate) fn load_binary_skeleton(
    bytes: &[u8],
    scale: f32,
    limits: LoadLimits,
) -> Result<Arc<SkeletonData>, Error> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(Error::InvalidValue {
            message: format!("skeleton load scale {scale} must be finite and > 0"),
        });
    }
    if bytes.is_empty() {
        return Err(Error::BinaryParse {
            message: "empty binary skeleton input".to_string(),
        });
    }

    let mut input = BinaryInput::new(bytes, limits);
    let data_id = SkeletonDataId::next();
    let mut id_alloc = IdAllocator::new();
    let mut data = SkeletonData::new_with_id(data_id);

    // 1. Header.
    let hash_raw = input.read_i64_be("header.hash")?;
    data.hash = if hash_raw == 0 {
        String::new()
    } else {
        hash_raw.to_string()
    };
    let version = input.read_string("header.version")?;
    export_version::validate_spine_version(version.as_deref().unwrap_or(""), |value| {
        Error::BinarySpineVersion { value }
    })?;
    data.spine_version = version;
    data.x = input.read_f32_be("header.x")?;
    data.y = input.read_f32_be("header.y")?;
    data.width = input.read_f32_be("header.width")?;
    data.height = input.read_f32_be("header.height")?;
    data.reference_scale = input.read_f32_be("header.referenceScale")? * scale;

    let nonessential = input.read_bool("header.nonessential")?;
    if nonessential {
        data.fps = input.read_f32_be("header.fps")?;
        data.images_path = input.read_string("header.imagesPath")?.unwrap_or_default();
        data.audio_path = input.read_string("header.audioPath")?.unwrap_or_default();
    }

    // 2. String table (shared Arc<str> entries prevent repeated-reference memory amplification).
    let string_count = input.read_count(1, "strings")?;
    input
        .budget
        .charge_elements::<Arc<str>>(string_count, "binary strings")?;
    let mut strings: Vec<Arc<str>> = Vec::with_capacity(string_count);
    for _ in 0..string_count {
        strings.push(Arc::from(
            input.read_string("strings.entry")?.unwrap_or_default(),
        ));
    }

    // 3. Bones.
    let bone_count = input.read_count(34, "bones")?;
    input
        .budget
        .check_count("max_bones", bone_count, limits.max_bones, "binary bones")?;
    input
        .budget
        .charge_elements::<BoneData>(bone_count, "binary bones")?;
    data.bones.reserve(bone_count);
    for i in 0..bone_count {
        let name = input.read_string("bone.name")?.unwrap_or_default();
        let parent = if i == 0 {
            None
        } else {
            Some(input.read_index(bone_count, "bone.parent")?)
        };
        let rotation = input.read_f32_be("bone.rotation")?;
        let x = input.read_f32_be("bone.x")? * scale;
        let y = input.read_f32_be("bone.y")? * scale;
        let scale_x = input.read_f32_be("bone.scaleX")?;
        let scale_y = input.read_f32_be("bone.scaleY")?;
        let shear_x = input.read_f32_be("bone.shearX")?;
        let shear_y = input.read_f32_be("bone.shearY")?;
        let inherit = decode_inherit(input.read_u8("bone.inherit")?, "bone.inherit")?;
        let length = input.read_f32_be("bone.length")? * scale;
        let skin_required = input.read_bool("bone.skinRequired")?;
        let (color, icon, icon_size, icon_rotation, visible) = if nonessential {
            let color = rgba8888_to_color(input.read_u32_be("bone.color")?);
            let icon = input.read_string("bone.icon")?.unwrap_or_default();
            let icon_size = input.read_f32_be("bone.iconSize")?;
            let icon_rotation = input.read_f32_be("bone.iconRotation")?;
            let visible = input.read_bool("bone.visible")?;
            (color, icon, icon_size, icon_rotation, visible)
        } else {
            ([0.61, 0.61, 0.61, 1.0], String::new(), 1.0, 0.0, true)
        };
        data.bones.push(BoneData {
            index: i,
            name,
            parent,
            length,
            x,
            y,
            rotation,
            scale_x,
            scale_y,
            shear_x,
            shear_y,
            inherit,
            skin_required,
            color,
            icon,
            icon_size,
            icon_rotation,
            visible,
        });
    }

    // 4. Slots.
    let slot_count = input.read_count(12, "slots")?;
    input
        .budget
        .check_count("max_slots", slot_count, limits.max_slots, "binary slots")?;
    input
        .budget
        .charge_elements::<SlotData>(slot_count, "binary slots")?;
    data.slots.reserve(slot_count);
    for i in 0..slot_count {
        let name = input.read_string("slot.name")?.unwrap_or_default();
        let bone = input.read_index(bone_count, "slot.bone")?;
        let color = rgba8888_to_color(input.read_u32_be("slot.color")?);
        let dark_raw = input.read_i32_be("slot.darkColor")?;
        let (has_dark, dark_color) = if dark_raw != -1 {
            (true, rgb888_to_color(dark_raw as u32))
        } else {
            (false, [0.0, 0.0, 0.0])
        };
        let attachment = input
            .read_string_ref(&strings, "slot.attachment")?
            .filter(|s| !s.is_empty())
            .map(Arc::<str>::from);
        let blend = decode_blend_mode(input.read_varint_u32("slot.blend")?, "slot.blend")?;
        let visible = if nonessential {
            input.read_bool("slot.visible")?
        } else {
            true
        };
        data.slots.push(SlotData {
            index: i,
            name,
            bone,
            attachment,
            setup_pose: SlotSetupPose {
                color,
                has_dark,
                dark_color,
                sequence_index: 0,
            },
            blend,
            visible,
        });
    }

    // 5. Constraints (preserve unified binary index -> typed constraint mapping).
    let constraint_count = input.read_count(2, "constraints")?;
    let mut unified_constraints: Vec<SkinConstraintEntry> = Vec::with_capacity(constraint_count);
    for order in 0..constraint_count {
        let name = input.read_string("constraint.name")?.unwrap_or_default();
        let kind = input.read_u8("constraint.type")?;
        let order_i32 = order as i32;
        match kind {
            CONSTRAINT_IK => {
                input
                    .budget
                    .charge_elements::<IkConstraintData>(1, "ik constraint")?;
                let c_bone_count = input.read_count(1, "ik.bones")?;
                let mut c_bones = Vec::with_capacity(c_bone_count);
                for _ in 0..c_bone_count {
                    c_bones.push(input.read_index(bone_count, "ik.bone")?);
                }
                let target = input.read_index(bone_count, "ik.target")?;
                let flags = input.read_u8("ik.flags")?;
                let skin_required = (flags & 1) != 0;
                let scale_y_mode = if (flags & 2) != 0 {
                    decode_scale_y_mode(input.read_u8("ik.scaleY")?, "ik.scaleY")?
                } else {
                    ScaleYMode::None
                };
                let bend_direction = if (flags & 4) != 0 { -1 } else { 1 };
                let compress = (flags & 8) != 0;
                let stretch = (flags & 16) != 0;
                let mix = if (flags & 32) != 0 {
                    if (flags & 64) != 0 {
                        input.read_f32_be("ik.mix")?
                    } else {
                        1.0
                    }
                } else {
                    0.0
                };
                let softness = if (flags & 128) != 0 {
                    input.read_f32_be("ik.softness")? * scale
                } else {
                    0.0
                };
                let typed_idx = data.ik_constraints.len();
                data.ik_constraints.push(IkConstraintData {
                    name,
                    bones: c_bones,
                    target,
                    scale_y_mode,
                    mix,
                    softness,
                    compress,
                    stretch,
                    bend_direction,
                    order: order_i32,
                    skin_required,
                });
                unified_constraints
                    .push(SkinConstraintEntry::new(SkinConstraintKind::Ik, typed_idx));
            }
            CONSTRAINT_TRANSFORM => {
                input
                    .budget
                    .charge_elements::<TransformConstraintData>(1, "transform constraint")?;
                let c_bone_count = input.read_count(1, "transform.bones")?;
                let mut c_bones = Vec::with_capacity(c_bone_count);
                for _ in 0..c_bone_count {
                    c_bones.push(input.read_index(bone_count, "transform.bone")?);
                }
                let source = input.read_index(bone_count, "transform.source")?;
                let flags = input.read_u8("transform.flags")?;
                let skin_required = (flags & 1) != 0;
                let local_source = (flags & 2) != 0;
                let local_target = (flags & 4) != 0;
                let additive = (flags & 8) != 0;
                let clamp = (flags & 16) != 0;
                let from_count = (flags >> 5) as usize;
                let mut properties = Vec::with_capacity(from_count);
                for _ in 0..from_count {
                    let from_raw = input.read_u8("transform.fromProp")?;
                    let from_prop =
                        decode_transform_property(from_raw).ok_or_else(|| Error::BinaryParse {
                            message: format!(
                                "transform constraint '{name}': invalid from property {from_raw}"
                            ),
                        })?;
                    let from_scale = transform_property_scale(from_prop, scale);
                    let from_offset = input.read_f32_be("transform.fromOffset")? * from_scale;
                    let to_count = input.read_u8("transform.toCount")? as usize;
                    let mut to = Vec::with_capacity(to_count);
                    for _ in 0..to_count {
                        let to_raw = input.read_u8("transform.toProp")?;
                        let to_prop = decode_transform_property(to_raw).ok_or_else(|| {
                            Error::BinaryParse {
                                message: format!(
                                    "transform constraint '{name}': invalid to property {to_raw}"
                                ),
                            }
                        })?;
                        let to_scale = transform_property_scale(to_prop, scale);
                        let offset = input.read_f32_be("transform.toOffset")? * to_scale;
                        let max = input.read_f32_be("transform.toMax")? * to_scale;
                        let prop_scale =
                            input.read_f32_be("transform.toScale")? * to_scale / from_scale;
                        to.push(TransformToProperty {
                            property: to_prop,
                            offset,
                            max,
                            scale: prop_scale,
                        });
                    }
                    properties.push(TransformFromProperty {
                        property: from_prop,
                        offset: from_offset,
                        to,
                    });
                }
                let off_flags = input.read_u8("transform.offsetFlags")?;
                let mut offsets = [0.0f32; 6];
                if (off_flags & 1) != 0 {
                    offsets[0] = input.read_f32_be("transform.offsetRotate")?;
                }
                if (off_flags & 2) != 0 {
                    offsets[1] = input.read_f32_be("transform.offsetX")? * scale;
                }
                if (off_flags & 4) != 0 {
                    offsets[2] = input.read_f32_be("transform.offsetY")? * scale;
                }
                if (off_flags & 8) != 0 {
                    offsets[3] = input.read_f32_be("transform.offsetScaleX")?;
                }
                if (off_flags & 16) != 0 {
                    offsets[4] = input.read_f32_be("transform.offsetScaleY")?;
                }
                if (off_flags & 32) != 0 {
                    offsets[5] = input.read_f32_be("transform.offsetShearY")?;
                }
                let mix_flags = input.read_u8("transform.mixFlags")?;
                let mix_rotate = if (mix_flags & 1) != 0 {
                    input.read_f32_be("transform.mixRotate")?
                } else {
                    0.0
                };
                let mix_x = if (mix_flags & 2) != 0 {
                    input.read_f32_be("transform.mixX")?
                } else {
                    0.0
                };
                let mix_y = if (mix_flags & 4) != 0 {
                    input.read_f32_be("transform.mixY")?
                } else {
                    0.0
                };
                let mix_scale_x = if (mix_flags & 8) != 0 {
                    input.read_f32_be("transform.mixScaleX")?
                } else {
                    0.0
                };
                let mix_scale_y = if (mix_flags & 16) != 0 {
                    input.read_f32_be("transform.mixScaleY")?
                } else {
                    0.0
                };
                let mix_shear_y = if (mix_flags & 32) != 0 {
                    input.read_f32_be("transform.mixShearY")?
                } else {
                    0.0
                };
                let typed_idx = data.transform_constraints.len();
                data.transform_constraints.push(TransformConstraintData {
                    name,
                    order: order_i32,
                    skin_required,
                    bones: c_bones,
                    source,
                    local_source,
                    local_target,
                    additive,
                    clamp,
                    offsets,
                    properties,
                    mix_rotate,
                    mix_x,
                    mix_y,
                    mix_scale_x,
                    mix_scale_y,
                    mix_shear_y,
                });
                unified_constraints.push(SkinConstraintEntry::new(
                    SkinConstraintKind::Transform,
                    typed_idx,
                ));
            }
            CONSTRAINT_PATH => {
                input
                    .budget
                    .charge_elements::<PathConstraintData>(1, "path constraint")?;
                let c_bone_count = input.read_count(1, "path.bones")?;
                let mut c_bones = Vec::with_capacity(c_bone_count);
                for _ in 0..c_bone_count {
                    c_bones.push(input.read_index(bone_count, "path.bone")?);
                }
                let target = input.read_index(slot_count, "path.slot")?;
                let flags = input.read_u8("path.flags")?;
                let skin_required = (flags & 1) != 0;
                let position_mode = decode_path_position_mode_from_flags(flags);
                let spacing_mode = decode_spacing_mode((flags >> 2) & 3);
                let rotate_mode = decode_rotate_mode((flags >> 4) & 3, "path.rotateMode")?;
                let offset_rotation = if (flags & 128) != 0 {
                    input.read_f32_be("path.offsetRotation")?
                } else {
                    0.0
                };
                let mut position = input.read_f32_be("path.position")?;
                if position_mode == PositionMode::Fixed {
                    position *= scale;
                }
                let mut spacing = input.read_f32_be("path.spacing")?;
                if matches!(spacing_mode, SpacingMode::Length | SpacingMode::Fixed) {
                    spacing *= scale;
                }
                let mix_rotate = input.read_f32_be("path.mixRotate")?;
                let mix_x = input.read_f32_be("path.mixX")?;
                let mix_y = input.read_f32_be("path.mixY")?;
                let typed_idx = data.path_constraints.len();
                data.path_constraints.push(PathConstraintData {
                    name,
                    order: order_i32,
                    bones: c_bones,
                    target,
                    position_mode,
                    spacing_mode,
                    rotate_mode,
                    offset_rotation,
                    position,
                    spacing,
                    mix_rotate,
                    mix_x,
                    mix_y,
                    skin_required,
                });
                unified_constraints.push(SkinConstraintEntry::new(
                    SkinConstraintKind::Path,
                    typed_idx,
                ));
            }
            CONSTRAINT_PHYSICS => {
                input
                    .budget
                    .charge_elements::<PhysicsConstraintData>(1, "physics constraint")?;
                let bone = input.read_index(bone_count, "physics.bone")?;
                let flags = input.read_u8("physics.flags")?;
                let skin_required = (flags & 1) != 0;
                let x = if (flags & 2) != 0 {
                    input.read_f32_be("physics.x")?
                } else {
                    0.0
                };
                let y = if (flags & 4) != 0 {
                    input.read_f32_be("physics.y")?
                } else {
                    0.0
                };
                let rotate = if (flags & 8) != 0 {
                    input.read_f32_be("physics.rotate")?
                } else {
                    0.0
                };
                let (scale_x, scale_y_mode) = if (flags & 16) != 0 {
                    let raw = input.read_f32_be("physics.scaleX")?;
                    if raw < -2.0 {
                        (-2.0 - raw, ScaleYMode::Volume)
                    } else if raw < 0.0 {
                        (-1.0 - raw, ScaleYMode::Uniform)
                    } else {
                        (raw, ScaleYMode::None)
                    }
                } else {
                    (0.0, ScaleYMode::None)
                };
                let shear_x = if (flags & 32) != 0 {
                    input.read_f32_be("physics.shearX")?
                } else {
                    0.0
                };
                let limit = if (flags & 64) != 0 {
                    input.read_f32_be("physics.limit")?
                } else {
                    5000.0
                } * scale;
                let fps = input.read_u8("physics.fps")?;
                if fps == 0 {
                    return Err(Error::Validation {
                        message: format!("physics constraint '{name}' has fps == 0"),
                    });
                }
                let step = 1.0 / fps as f32;
                let inertia = input.read_f32_be("physics.inertia")?;
                let strength = input.read_f32_be("physics.strength")?;
                let damping = input.read_f32_be("physics.damping")?;
                let mass_inverse = if (flags & 128) != 0 {
                    input.read_f32_be("physics.massInverse")?
                } else {
                    1.0
                };
                let wind = input.read_f32_be("physics.wind")?;
                let gravity = input.read_f32_be("physics.gravity")?;
                let flags2 = input.read_u8("physics.globalFlags")?;
                let inertia_global = (flags2 & 1) != 0;
                let strength_global = (flags2 & 2) != 0;
                let damping_global = (flags2 & 4) != 0;
                let mass_global = (flags2 & 8) != 0;
                let wind_global = (flags2 & 16) != 0;
                let gravity_global = (flags2 & 32) != 0;
                let mix_global = (flags2 & 64) != 0;
                let mix = if (flags2 & 128) != 0 {
                    input.read_f32_be("physics.mix")?
                } else {
                    1.0
                };
                let typed_idx = data.physics_constraints.len();
                data.physics_constraints.push(PhysicsConstraintData {
                    name,
                    order: order_i32,
                    skin_required,
                    bone,
                    x,
                    y,
                    rotate,
                    scale_x,
                    scale_y_mode,
                    shear_x,
                    limit,
                    step,
                    inertia,
                    strength,
                    damping,
                    mass_inverse,
                    wind,
                    gravity,
                    mix,
                    inertia_global,
                    strength_global,
                    damping_global,
                    mass_global,
                    wind_global,
                    gravity_global,
                    mix_global,
                });
                unified_constraints.push(SkinConstraintEntry::new(
                    SkinConstraintKind::Physics,
                    typed_idx,
                ));
            }
            CONSTRAINT_SLIDER => {
                input
                    .budget
                    .charge_elements::<SliderConstraintData>(1, "slider constraint")?;
                let flags = input.read_u8("slider.flags")?;
                let skin_required = (flags & 1) != 0;
                let looped = (flags & 2) != 0;
                let additive = (flags & 4) != 0;
                let mut setup_time = 0.0f32;
                let mut max = 0.0f32;
                if (flags & 8) != 0 {
                    let value = input.read_f32_be("slider.timeOrMax")?;
                    if nonessential && (flags & 64) != 0 {
                        max = value;
                    } else {
                        setup_time = value;
                    }
                }
                // Matches SkeletonBinary.cpp:416 + SliderPose default `_mix(0)`:
                // when bit 16 is unset, `setup_mix` defaults to `0.0` (NOT `1.0`).
                let setup_mix = if (flags & 16) != 0 {
                    if (flags & 32) != 0 {
                        input.read_f32_be("slider.mix")?
                    } else {
                        1.0
                    }
                } else {
                    0.0
                };
                let (local, bone, property, property_offset, offset, slider_scale) =
                    if (flags & 64) != 0 {
                        let local = (flags & 128) != 0;
                        let bone_idx = input.read_index(bone_count, "slider.bone")?;
                        let offset_raw = input.read_f32_be("slider.fromOffset")?;
                        let prop = decode_transform_property(input.read_u8("slider.property")?);
                        let prop_scale = prop
                            .map(|p| transform_property_scale(p, scale))
                            .unwrap_or(1.0);
                        let property_offset = if prop.is_some() {
                            offset_raw * prop_scale
                        } else {
                            0.0
                        };
                        let offset = input.read_f32_be("slider.toOffset")?;
                        let s_scale = input.read_f32_be("slider.scale")? / prop_scale;
                        (
                            local,
                            Some(bone_idx),
                            prop,
                            property_offset,
                            offset,
                            s_scale,
                        )
                    } else {
                        (false, None, None, 0.0, 0.0, 0.0)
                    };
                let typed_idx = data.slider_constraints.len();
                data.slider_constraints.push(SliderConstraintData {
                    name,
                    order: order_i32,
                    skin_required,
                    setup_time,
                    setup_mix,
                    additive,
                    looped,
                    bone,
                    property,
                    property_offset,
                    offset,
                    max,
                    scale: slider_scale,
                    local,
                    animation: None,
                    animation_name: None,
                });
                unified_constraints.push(SkinConstraintEntry::new(
                    SkinConstraintKind::Slider,
                    typed_idx,
                ));
            }
            other => {
                return Err(Error::BinaryParse {
                    message: format!("invalid binary constraint type {other} for '{name}'"),
                });
            }
        }
    }

    // 6. Default skin & Named skins.
    let mut pending_linked: Vec<PendingBinaryLinkedMesh> = Vec::new();
    let default_slot_count = input.read_count(2, "defaultSkin.slots")?;
    if default_slot_count > 0 {
        let skin = read_skin_body(
            &mut input,
            &strings,
            0,
            Arc::from(SkeletonData::DEFAULT_SKIN_NAME),
            SkinData::DEFAULT_COLOR,
            Vec::new(),
            Vec::new(),
            default_slot_count,
            data_id,
            slot_count,
            nonessential,
            scale,
            &mut id_alloc,
            &mut pending_linked,
        )?;
        data.default_skin = Some(0);
        data.skins.push(skin);
    }

    let named_skin_count = input.read_count(1, "skins")?;
    let total_skins = data.skins.len().saturating_add(named_skin_count);
    input
        .budget
        .check_count("max_skins", total_skins, limits.max_skins, "binary skins")?;
    input
        .budget
        .charge_elements::<SkinData>(named_skin_count, "binary skins")?;
    data.skins.reserve(named_skin_count);

    for _ in 0..named_skin_count {
        let skin_idx = data.skins.len();
        let name: Arc<str> = Arc::from(input.read_string("skin.name")?.unwrap_or_default());
        let color = if nonessential {
            rgba8888_to_color(input.read_u32_be("skin.color")?)
        } else {
            SkinData::DEFAULT_COLOR
        };
        let skin_bone_count = input.read_count(1, "skin.bones")?;
        let mut skin_bones = Vec::with_capacity(skin_bone_count);
        for _ in 0..skin_bone_count {
            skin_bones.push(input.read_index(bone_count, "skin.bone")?);
        }
        let skin_constraint_count = input.read_count(1, "skin.constraints")?;
        let mut skin_constraints = Vec::with_capacity(skin_constraint_count);
        for _ in 0..skin_constraint_count {
            let idx = input.read_index(unified_constraints.len(), "skin.constraint")?;
            skin_constraints.push(unified_constraints[idx]);
        }
        let skin_slot_count = input.read_count(2, "skin.slots")?;
        let skin = read_skin_body(
            &mut input,
            &strings,
            skin_idx,
            name,
            color,
            skin_bones,
            skin_constraints,
            skin_slot_count,
            data_id,
            slot_count,
            nonessential,
            scale,
            &mut id_alloc,
            &mut pending_linked,
        )?;
        data.skins.push(skin);
    }

    // 7. Linked meshes.
    resolve_binary_linked_meshes(
        &mut data.skins,
        &pending_linked,
        limits.max_linked_mesh_depth,
    )?;

    // 8. Events.
    let event_count = input.read_count(6, "events")?;
    input
        .budget
        .charge_elements::<EventData>(event_count, "binary events")?;
    data.events.reserve(event_count);
    for i in 0..event_count {
        let name = input.read_string("event.name")?.unwrap_or_default();
        let int_value = input.read_varint_i32_zigzag("event.int")?;
        let float_value = input.read_f32_be("event.float")?;
        let string = input.read_string("event.string")?.unwrap_or_default();
        let audio_path = input.read_string("event.audio")?.unwrap_or_default();
        let (volume, balance) = if !audio_path.is_empty() {
            (
                input.read_f32_be("event.volume")?,
                input.read_f32_be("event.balance")?,
            )
        } else {
            (0.0, 0.0)
        };
        data.events.push(Arc::new(EventData::with_setup_pose(
            EventDataId(i as u32),
            name,
            int_value,
            float_value,
            string,
            audio_path,
            volume,
            balance,
        )));
    }

    // 9. Animations.
    let animation_count = input.read_count(2, "animations")?;
    input.budget.check_count(
        "max_animations",
        animation_count,
        limits.max_animations,
        "binary animations",
    )?;
    data.animations.reserve(animation_count);
    for _ in 0..animation_count {
        let name = input.read_string("animation.name")?.unwrap_or_default();
        let anim = read_animation(
            &mut input,
            name,
            data_id,
            &strings,
            bone_count,
            slot_count,
            &data.skins,
            &unified_constraints,
            &data.path_constraints,
            &data.events,
            nonessential,
            scale,
        )?;
        data.animations.push(anim);
    }

    // 10. Bind slider animations (in unified constraint order).
    for entry in &unified_constraints {
        if entry.kind == SkinConstraintKind::Slider {
            let anim_idx = input.read_index(data.animations.len(), "slider.animation")?;
            let anim_name = data.animations[anim_idx].name.clone();
            let slider = &mut data.slider_constraints[entry.index];
            slider.animation = Some(anim_idx);
            slider.animation_name = Some(anim_name);
        }
    }

    data.rebuild_indices();
    data.validate()?;
    Ok(Arc::new(data))
}

#[expect(
    clippy::too_many_arguments,
    reason = "reads a binary skin's attachment buckets with LoadBudget enforcement"
)]
fn read_skin_body(
    input: &mut BinaryInput<'_>,
    strings: &[Arc<str>],
    skin_index: usize,
    name: Arc<str>,
    color: [f32; 4],
    bones: Vec<usize>,
    constraints: Vec<SkinConstraintEntry>,
    skin_slot_count: usize,
    data_id: SkeletonDataId,
    slot_count: usize,
    nonessential: bool,
    scale: f32,
    id_alloc: &mut IdAllocator,
    pending_linked: &mut Vec<PendingBinaryLinkedMesh>,
) -> Result<SkinData, Error> {
    let mut skin = SkinData::for_skeleton(Arc::clone(&name), data_id);
    skin.color = color;
    skin.bones = bones;
    skin.constraints = constraints;

    let mut attachment_count = 0usize;
    for _ in 0..skin_slot_count {
        let slot_idx = input.read_index(slot_count, "skin.slotIndex")?;
        let bucket_count = input.read_count(2, "skin.slotAttachments")?;
        if bucket_count > 0 && !skin.attachments.contains_key(&slot_idx) {
            input.budget.charge_bytes(
                std::mem::size_of::<IndexMap<String, Arc<AttachmentData>>>(),
                &format!("binary skin '{name}' slot bucket"),
            )?;
        }
        for _ in 0..bucket_count {
            attachment_count += 1;
            input.budget.check_count(
                "max_attachments_per_skin",
                attachment_count,
                input.budget.limits().max_attachments_per_skin,
                &format!("binary skin '{name}'"),
            )?;
            let placeholder = input
                .read_string_ref(strings, "skin.placeholder")?
                .ok_or_else(|| Error::BinaryParse {
                    message: format!("binary skin '{name}': null attachment placeholder"),
                })?;
            let attachment = read_attachment(
                input,
                strings,
                skin_index,
                &name,
                slot_idx,
                slot_count,
                placeholder,
                nonessential,
                scale,
                id_alloc,
                pending_linked,
            )?;
            skin.set_attachment(slot_idx, placeholder, Arc::new(attachment));
        }
    }
    Ok(skin)
}

fn resolve_binary_linked_meshes(
    skins: &mut [SkinData],
    pending: &[PendingBinaryLinkedMesh],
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
                        "binary linked mesh cycle detected involving '{}'",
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
                    context: format!("binary linked mesh '{}'", pending[cur].placeholder),
                });
            }
            let p = &pending[cur];
            if p.source_skin_index >= skins.len() {
                return Err(Error::BinaryParse {
                    message: format!(
                        "binary linked mesh '{}' source skin index {} out of bounds (skins: {})",
                        p.placeholder,
                        p.source_skin_index,
                        skins.len()
                    ),
                });
            }
            if let Some(&next) = pending_lookup.get(&(
                p.source_skin_index,
                p.source_slot_index,
                p.source_name.as_str(),
            )) {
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
                        context: format!("binary linked mesh '{}'", pending[start].placeholder),
                    });
                }
            }
            break;
        }

        for (step, &p_idx) in chain.iter().rev().enumerate() {
            let p = &pending[p_idx];
            let (geometry, width, height, src_object_id) = {
                let src_att = skins[p.source_skin_index]
                    .attachment(p.source_slot_index, &p.source_name)
                    .ok_or_else(|| Error::BinaryParse {
                        message: format!(
                            "binary linked mesh '{}' source '{}' not found in skin {} slot {}",
                            p.placeholder, p.source_name, p.source_skin_index, p.source_slot_index
                        ),
                    })?;
                let AttachmentData::Mesh(src_mesh) = src_att else {
                    return Err(Error::BinaryParse {
                        message: format!(
                            "binary linked mesh '{}' source '{}' is not a mesh attachment",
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

            if p.inherit_timelines
                && p.slot_index != p.source_slot_index
                && let Some(slot_map) = skins[p.source_skin_index]
                    .attachments
                    .get_mut(&p.source_slot_index)
                && let Some(src_arc) = slot_map.get_mut(&p.source_name)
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

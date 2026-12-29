use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    BlendMode, BoneData, Error, EventData, EventDataId, IdAllocator, Inherit, LoadBudget,
    LoadLimits, SkeletonData, SkeletonDataId, SlotData, SlotSetupPose, export_version,
};

use super::animations::parse_animation;
use super::attachments::{SkinsDef, parse_skins_and_attachments};
use super::constraints::{
    ConstraintDef, IkConstraintDef, PathConstraintDef, PhysicsConstraintDef, SliderConstraintDef,
    TransformConstraintDef, parse_constraints,
};
use super::{default_one, default_true, parse_hex_color_rgb, parse_hex_color_rgba};

#[derive(Debug, Deserialize)]
struct Root {
    skeleton: Option<SkeletonHeader>,
    bones: Option<Vec<BoneDef>>,
    slots: Option<Vec<SlotDef>>,
    skins: Option<SkinsDef>,
    #[serde(default)]
    events: IndexMap<String, EventDef>,
    #[serde(default)]
    constraints: Option<Vec<ConstraintDef>>,
    ik: Option<Vec<IkConstraintDef>>,
    transform: Option<Vec<TransformConstraintDef>>,
    path: Option<Vec<PathConstraintDef>>,
    physics: Option<Vec<PhysicsConstraintDef>>,
    slider: Option<Vec<SliderConstraintDef>>,
    #[serde(default)]
    animations: IndexMap<String, Value>,
}

#[derive(Debug, Deserialize)]
struct SkeletonHeader {
    spine: Option<String>,
    #[serde(default)]
    hash: Option<String>,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    width: f32,
    #[serde(default)]
    height: f32,
    #[serde(default, rename = "referenceScale")]
    reference_scale: Option<f32>,
    #[serde(default)]
    fps: Option<f32>,
    #[serde(default)]
    images: Option<String>,
    #[serde(default)]
    audio: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BoneDef {
    name: String,
    parent: Option<String>,
    #[serde(default)]
    length: f32,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    rotation: f32,
    #[serde(default = "default_one", rename = "scaleX")]
    scale_x: f32,
    #[serde(default = "default_one", rename = "scaleY")]
    scale_y: f32,
    #[serde(default, rename = "shearX")]
    shear_x: f32,
    #[serde(default, rename = "shearY")]
    shear_y: f32,
    #[serde(default)]
    inherit: Option<String>,
    #[serde(default, rename = "skin")]
    skin_required: bool,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default = "default_one", rename = "iconSize")]
    icon_size: f32,
    #[serde(default, rename = "iconRotation")]
    icon_rotation: f32,
    #[serde(default = "default_true")]
    visible: bool,
}

#[derive(Debug, Deserialize)]
struct SlotDef {
    name: String,
    bone: String,
    #[serde(default)]
    attachment: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    dark: Option<String>,
    #[serde(default)]
    blend: Option<String>,
    #[serde(default = "default_true")]
    visible: bool,
}

fn default_event_volume() -> f32 {
    1.0
}

#[derive(Debug, Deserialize, Default)]
struct EventDef {
    #[serde(default, rename = "int")]
    int_value: i32,
    #[serde(default, rename = "float")]
    float_value: f32,
    #[serde(default)]
    string: Option<String>,
    #[serde(default)]
    audio: Option<String>,
    #[serde(default = "default_event_volume")]
    volume: f32,
    #[serde(default)]
    balance: f32,
}

pub(crate) fn parse_inherit(value: &str) -> Result<Inherit, Error> {
    match value {
        "normal" => Ok(Inherit::Normal),
        "onlyTranslation" => Ok(Inherit::OnlyTranslation),
        "noRotationOrReflection" => Ok(Inherit::NoRotationOrReflection),
        "noScale" => Ok(Inherit::NoScale),
        "noScaleOrReflection" => Ok(Inherit::NoScaleOrReflection),
        other => Err(Error::JsonParse {
            message: format!("unsupported inherit mode '{other}'"),
        }),
    }
}

fn parse_blend_mode(value: &str) -> Result<BlendMode, Error> {
    match value {
        "normal" => Ok(BlendMode::Normal),
        "additive" => Ok(BlendMode::Additive),
        "multiply" => Ok(BlendMode::Multiply),
        "screen" => Ok(BlendMode::Screen),
        other => Err(Error::JsonParse {
            message: format!("unsupported blend mode '{other}'"),
        }),
    }
}

pub(crate) fn load_json_skeleton(
    input: &str,
    scale: f32,
    limits: LoadLimits,
) -> Result<Arc<SkeletonData>, Error> {
    crate::codec::validate_load_scale(scale)?;

    let root: Root = serde_json::from_str(input).map_err(|e| Error::JsonParse {
        message: e.to_string(),
    })?;

    let mut budget = LoadBudget::new(limits);
    let data_id = SkeletonDataId::next();
    let mut id_alloc = IdAllocator::new();

    // 1. Header.
    let mut data = SkeletonData::new_with_id(data_id);
    #[cfg(feature = "binary")]
    {
        data.nonessential = true;
    }
    if let Some(header) = root.skeleton {
        export_version::validate_spine_version(header.spine.as_deref().unwrap_or(""), |value| {
            Error::JsonSpineVersion { value }
        })?;
        data.spine_version = header.spine;
        data.hash = header.hash.unwrap_or_default();
        data.x = header.x;
        data.y = header.y;
        data.width = header.width;
        data.height = header.height;
        data.reference_scale = header
            .reference_scale
            .unwrap_or(SkeletonData::DEFAULT_REFERENCE_SCALE)
            * scale;
        data.fps = header.fps.unwrap_or(SkeletonData::DEFAULT_FPS);
        data.images_path = header.images.unwrap_or_default();
        data.audio_path = header.audio.unwrap_or_default();
    } else {
        data.reference_scale = SkeletonData::DEFAULT_REFERENCE_SCALE * scale;
    }

    // 2. Bones.
    let bone_defs = root.bones.unwrap_or_default();
    budget.check_count("max_bones", bone_defs.len(), limits.max_bones, "json bones")?;
    budget.charge_elements::<BoneData>(bone_defs.len(), "json bones")?;

    let mut bone_index: HashMap<String, usize> = HashMap::with_capacity(bone_defs.len());
    data.bones.reserve(bone_defs.len());
    for (i, b) in bone_defs.into_iter().enumerate() {
        let parent = match b.parent.as_deref() {
            None => None,
            Some(parent_name) => {
                Some(
                    *bone_index
                        .get(parent_name)
                        .ok_or_else(|| Error::JsonParse {
                            message: format!(
                                "parent bone '{parent_name}' not found for bone '{}'",
                                b.name
                            ),
                        })?,
                )
            }
        };
        let inherit = parse_inherit(b.inherit.as_deref().unwrap_or("normal"))?;
        let color = b
            .color
            .as_deref()
            .map(|c| parse_hex_color_rgba(c, &format!("bone '{}' color", b.name)))
            .transpose()?
            .unwrap_or([0.61, 0.61, 0.61, 1.0]);
        bone_index.entry(b.name.clone()).or_insert(i);
        data.bones.push(BoneData {
            index: i,
            name: b.name,
            parent,
            length: b.length * scale,
            x: b.x * scale,
            y: b.y * scale,
            rotation: b.rotation,
            scale_x: b.scale_x,
            scale_y: b.scale_y,
            shear_x: b.shear_x,
            shear_y: b.shear_y,
            inherit,
            skin_required: b.skin_required,
            color,
            icon: b.icon.unwrap_or_default(),
            icon_size: b.icon_size,
            icon_rotation: b.icon_rotation,
            visible: b.visible,
        });
    }

    // 3. Slots.
    let slot_defs = root.slots.unwrap_or_default();
    budget.check_count("max_slots", slot_defs.len(), limits.max_slots, "json slots")?;
    budget.charge_elements::<SlotData>(slot_defs.len(), "json slots")?;

    let mut slot_index: HashMap<String, usize> = HashMap::with_capacity(slot_defs.len());
    data.slots.reserve(slot_defs.len());
    for (i, s) in slot_defs.into_iter().enumerate() {
        let bone = *bone_index.get(&s.bone).ok_or_else(|| Error::JsonParse {
            message: format!("slot '{}' references unknown bone '{}'", s.name, s.bone),
        })?;
        let color = s
            .color
            .as_deref()
            .map(|c| parse_hex_color_rgba(c, &format!("slot '{}' color", s.name)))
            .transpose()?
            .unwrap_or([1.0, 1.0, 1.0, 1.0]);
        let (has_dark, dark_color) = match s.dark.as_deref() {
            Some(dark_str) => (
                true,
                parse_hex_color_rgb(dark_str, &format!("slot '{}' dark color", s.name))?,
            ),
            None => (false, [0.0, 0.0, 0.0]),
        };
        let blend = parse_blend_mode(s.blend.as_deref().unwrap_or("normal"))?;
        let attachment = s.attachment.filter(|a| !a.is_empty()).map(Arc::<str>::from);
        slot_index.entry(s.name.clone()).or_insert(i);
        data.slots.push(SlotData {
            index: i,
            name: s.name,
            bone,
            attachment,
            setup_pose: SlotSetupPose {
                color,
                has_dark,
                dark_color,
                sequence_index: 0,
            },
            blend,
            visible: s.visible,
        });
    }

    // 4. Constraints.
    let mut parsed_constraints = parse_constraints(
        root.constraints,
        root.ik,
        root.transform,
        root.path,
        root.physics,
        root.slider,
        &bone_index,
        &slot_index,
        scale,
        &mut budget,
    )?;

    // 5. Skins & Attachments.
    let parsed_skins = parse_skins_and_attachments(
        root.skins,
        data_id,
        data.slots.len(),
        &bone_index,
        &slot_index,
        &parsed_constraints,
        scale,
        &mut id_alloc,
        &mut budget,
    )?;
    data.skins = parsed_skins.skins;
    data.default_skin = parsed_skins.default_skin;
    #[cfg(feature = "binary")]
    {
        data.linked_mesh_sources = parsed_skins.linked_mesh_sources;
    }

    // 6. Events.
    budget.charge_elements::<EventData>(root.events.len(), "json events")?;
    let mut event_index: HashMap<String, usize> = HashMap::with_capacity(root.events.len());
    data.events.reserve(root.events.len());
    for (i, (ev_name, ev)) in root.events.into_iter().enumerate() {
        let audio = ev.audio.unwrap_or_default();
        let (volume, balance) = if audio.is_empty() {
            (0.0, 0.0)
        } else {
            (ev.volume, ev.balance)
        };
        event_index.entry(ev_name.clone()).or_insert(i);
        data.events.push(Arc::new(EventData::with_setup_pose(
            EventDataId(i as u32),
            ev_name,
            audio,
            crate::EventSetupPose {
                int_value: ev.int_value,
                float_value: ev.float_value,
                string: Arc::from(ev.string.unwrap_or_default()),
                volume,
                balance,
            },
        )));
    }

    // 7. Animations.
    budget.check_count(
        "max_animations",
        root.animations.len(),
        limits.max_animations,
        "json animations",
    )?;
    data.animations.reserve(root.animations.len());
    for (anim_name, anim_val) in root.animations {
        let animation = parse_animation(
            anim_name,
            anim_val,
            data_id,
            data.slots.len(),
            &bone_index,
            &slot_index,
            &parsed_skins.skin_index,
            &data.skins,
            &parsed_constraints,
            &data.events,
            &event_index,
            scale,
            &mut budget,
        )?;
        data.animations.push(animation);
    }

    // 8. Bind slider animations.
    for (constraint_idx, anim_name) in parsed_constraints.pending_slider_animations {
        let anim_idx = data
            .animations
            .iter()
            .position(|a| a.name == anim_name)
            .ok_or_else(|| Error::JsonParse {
                message: format!(
                    "slider constraint '{}' references unknown animation '{anim_name}'",
                    parsed_constraints.slider_constraints[constraint_idx].name
                ),
            })?;
        let slider = &mut parsed_constraints.slider_constraints[constraint_idx];
        slider.animation = Some(anim_idx);
        slider.animation_name = Some(anim_name);
    }

    data.ik_constraints = parsed_constraints.ik_constraints;
    data.transform_constraints = parsed_constraints.transform_constraints;
    data.path_constraints = parsed_constraints.path_constraints;
    data.physics_constraints = parsed_constraints.physics_constraints;
    data.slider_constraints = parsed_constraints.slider_constraints;

    data.rebuild_indices();
    data.validate()?;
    Ok(Arc::new(data))
}

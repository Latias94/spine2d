use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};

use crate::{
    BlendMode, BoneData, Error, EventData, EventDataId, IdAllocator, Inherit, LoadLimits,
    SkeletonData, SkeletonDataId, SlotData, SlotSetupPose, export_version,
};

use super::animations::{AnimationsMapSeed, RawAnimationDef, parse_animation};
use super::attachments::{SkinDef, SkinsSeed, parse_skins_and_attachments};
use super::bounded::{
    BoundedRecordMapSeed, BoundedRecordVecSeed, CountLimit, JsonBudget, OptSeed,
    charge_opt_str_direct, charge_str_direct,
};
use super::constraints::{
    ConstraintDef, IkConstraintDef, IkConstraintsSeed, PathConstraintDef, PathConstraintsSeed,
    PhysicsConstraintDef, PhysicsConstraintsSeed, SliderConstraintDef, SliderConstraintsSeed,
    TransformConstraintDef, TransformConstraintsSeed, UnifiedConstraintsSeed, parse_constraints,
};
use super::{default_one, default_true, parse_hex_color_rgb, parse_hex_color_rgba};

#[derive(Debug, Default)]
struct Root {
    skeleton: Option<SkeletonHeader>,
    bones: Option<Vec<BoneDef>>,
    slots: Option<Vec<SlotDef>>,
    skins: Option<Vec<SkinDef>>,
    events: IndexMap<String, EventDef>,
    constraints: Option<Vec<ConstraintDef>>,
    ik: Option<Vec<IkConstraintDef>>,
    transform: Option<Vec<TransformConstraintDef>>,
    path: Option<Vec<PathConstraintDef>>,
    physics: Option<Vec<PhysicsConstraintDef>>,
    slider: Option<Vec<SliderConstraintDef>>,
    animations: IndexMap<String, RawAnimationDef>,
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

fn charge_bone_strings(b: &BoneDef, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_str_direct(state, &b.name, ctx)?;
    charge_opt_str_direct(state, b.parent.as_deref(), ctx)?;
    charge_opt_str_direct(state, b.inherit.as_deref(), ctx)?;
    charge_opt_str_direct(state, b.color.as_deref(), ctx)?;
    charge_opt_str_direct(state, b.icon.as_deref(), ctx)
}

fn charge_slot_strings(s: &SlotDef, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_str_direct(state, &s.name, ctx)?;
    charge_str_direct(state, &s.bone, ctx)?;
    charge_opt_str_direct(state, s.attachment.as_deref(), ctx)?;
    charge_opt_str_direct(state, s.color.as_deref(), ctx)?;
    charge_opt_str_direct(state, s.dark.as_deref(), ctx)?;
    charge_opt_str_direct(state, s.blend.as_deref(), ctx)
}

fn charge_event_strings(e: &EventDef, state: &mut JsonBudget, ctx: &str) -> Result<(), Error> {
    charge_opt_str_direct(state, e.string.as_deref(), ctx)?;
    charge_opt_str_direct(state, e.audio.as_deref(), ctx)
}

struct RootSeed<'a> {
    state: &'a mut JsonBudget,
}

impl<'de> DeserializeSeed<'de> for RootSeed<'_> {
    type Value = Root;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RootVisitor<'a>(&'a mut JsonBudget);

        impl<'de> Visitor<'de> for RootVisitor<'_> {
            type Value = Root;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine 4.3 skeleton JSON root object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut root = Root::default();
                let limits = *self.0.limits();

                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    match field.as_ref() {
                        "skeleton" => {
                            let header: Option<SkeletonHeader> = map.next_value()?;
                            if let Some(ref h) = header {
                                if let Err(err) = export_version::validate_spine_version(
                                    h.spine.as_deref().unwrap_or(""),
                                    |value| Error::JsonSpineVersion { value },
                                ) {
                                    return Err(self.0.fail(err));
                                }
                                self.0.charge_opt_str(h.spine.as_deref(), "json header")?;
                                self.0.charge_opt_str(h.hash.as_deref(), "json header")?;
                                self.0.charge_opt_str(h.images.as_deref(), "json header")?;
                                self.0.charge_opt_str(h.audio.as_deref(), "json header")?;
                            }
                            root.skeleton = header;
                        }
                        "bones" => {
                            root.bones = map.next_value_seed(OptSeed(BoundedRecordVecSeed::<
                                BoneDef,
                                BoneData,
                            >::new(
                                self.0,
                                "json bones",
                                Some(CountLimit {
                                    limit: "max_bones",
                                    max: limits.max_bones,
                                }),
                                charge_bone_strings,
                            )))?;
                        }
                        "slots" => {
                            root.slots = map.next_value_seed(OptSeed(BoundedRecordVecSeed::<
                                SlotDef,
                                SlotData,
                            >::new(
                                self.0,
                                "json slots",
                                Some(CountLimit {
                                    limit: "max_slots",
                                    max: limits.max_slots,
                                }),
                                charge_slot_strings,
                            )))?;
                        }
                        "skins" => {
                            root.skins =
                                map.next_value_seed(OptSeed(SkinsSeed { state: self.0 }))?;
                        }
                        "events" => {
                            root.events = map
                                .next_value_seed(OptSeed(BoundedRecordMapSeed::<
                                    EventDef,
                                    EventData,
                                >::new(
                                    self.0,
                                    "json events",
                                    None,
                                    charge_event_strings,
                                )))?
                                .unwrap_or_default();
                        }
                        "constraints" => {
                            root.constraints =
                                map.next_value_seed(OptSeed(UnifiedConstraintsSeed {
                                    state: self.0,
                                }))?;
                        }
                        "ik" => {
                            root.ik =
                                map.next_value_seed(OptSeed(IkConstraintsSeed { state: self.0 }))?;
                        }
                        "transform" => {
                            root.transform =
                                map.next_value_seed(OptSeed(TransformConstraintsSeed {
                                    state: self.0,
                                }))?;
                        }
                        "path" => {
                            root.path = map
                                .next_value_seed(OptSeed(PathConstraintsSeed { state: self.0 }))?;
                        }
                        "physics" => {
                            root.physics =
                                map.next_value_seed(OptSeed(PhysicsConstraintsSeed {
                                    state: self.0,
                                }))?;
                        }
                        "slider" => {
                            root.slider = map.next_value_seed(OptSeed(SliderConstraintsSeed {
                                state: self.0,
                            }))?;
                        }
                        "animations" => {
                            root.animations = map
                                .next_value_seed(OptSeed(AnimationsMapSeed { state: self.0 }))?
                                .unwrap_or_default();
                        }
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }

                Ok(root)
            }
        }

        deserializer.deserialize_map(RootVisitor(self.state))
    }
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

    let mut json_budget = JsonBudget::new(limits);
    let mut de = serde_json::Deserializer::from_str(input);
    let root = match (RootSeed {
        state: &mut json_budget,
    })
    .deserialize(&mut de)
    {
        Ok(root) => {
            de.end().map_err(|e| Error::JsonParse {
                message: e.to_string(),
            })?;
            root
        }
        Err(e) => {
            if let Some(err) = json_budget.take_error() {
                return Err(err);
            }
            return Err(Error::JsonParse {
                message: e.to_string(),
            });
        }
    };

    let mut budget = json_budget.into_budget();
    let data_id = SkeletonDataId::next();
    let mut id_alloc = IdAllocator::new();

    // 1. Header.
    let mut data = SkeletonData::new_with_id(data_id);
    data.nonessential = true;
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
    data.animations.reserve(root.animations.len());
    for (anim_name, anim_def) in root.animations {
        let animation = parse_animation(
            anim_name,
            anim_def,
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

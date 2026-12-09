use std::collections::HashMap;

use indexmap::IndexMap;
use serde::Deserialize;

use crate::{
    Error, IkConstraintData, LoadBudget, PathConstraintData, PhysicsConstraintData, PositionMode,
    RotateMode, ScaleYMode, SliderConstraintData, SpacingMode, TransformConstraintData,
    TransformFromProperty, TransformProperty, TransformToProperty,
};

use super::{default_one, default_true};

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum ConstraintDef {
    #[serde(rename = "ik")]
    Ik(IkConstraintDef),
    #[serde(rename = "transform")]
    Transform(TransformConstraintDef),
    #[serde(rename = "path")]
    Path(PathConstraintDef),
    #[serde(rename = "physics")]
    Physics(PhysicsConstraintDef),
    #[serde(rename = "slider")]
    Slider(SliderConstraintDef),
}

#[derive(Debug, Deserialize)]
pub(crate) struct IkConstraintDef {
    pub name: String,
    #[serde(default)]
    pub order: i32,
    #[serde(default, rename = "skin")]
    pub skin_required: bool,
    pub bones: Vec<String>,
    pub target: String,
    #[serde(default = "default_one")]
    pub mix: f32,
    #[serde(default)]
    pub softness: f32,
    #[serde(default)]
    pub compress: bool,
    #[serde(default)]
    pub stretch: bool,
    #[serde(default, rename = "scaleY")]
    pub scale_y: Option<String>,
    #[serde(default = "default_true", rename = "bendPositive")]
    pub bend_positive: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct TransformConstraintDef {
    pub name: String,
    #[serde(default)]
    pub order: i32,
    #[serde(default, rename = "skin")]
    pub skin_required: bool,
    pub bones: Vec<String>,
    #[serde(default, alias = "target")]
    pub source: String,
    #[serde(default, rename = "localSource")]
    pub local_source: bool,
    #[serde(default, rename = "localTarget")]
    pub local_target: bool,
    #[serde(default)]
    pub additive: bool,
    #[serde(default)]
    pub clamp: bool,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub rotation: f32,
    #[serde(default, rename = "scaleX")]
    pub scale_x: f32,
    #[serde(default, rename = "scaleY")]
    pub scale_y: f32,
    #[serde(default, rename = "shearY")]
    pub shear_y: f32,
    #[serde(default)]
    pub properties: Option<IndexMap<String, TransformFromDef>>,
    #[serde(default, rename = "mixRotate")]
    pub mix_rotate: Option<f32>,
    #[serde(default, rename = "mixX")]
    pub mix_x: Option<f32>,
    #[serde(default, rename = "mixY")]
    pub mix_y: Option<f32>,
    #[serde(default, rename = "mixScaleX")]
    pub mix_scale_x: Option<f32>,
    #[serde(default, rename = "mixScaleY")]
    pub mix_scale_y: Option<f32>,
    #[serde(default, rename = "mixShearY")]
    pub mix_shear_y: Option<f32>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct TransformFromDef {
    #[serde(default)]
    pub offset: f32,
    #[serde(default)]
    pub to: Option<IndexMap<String, TransformToDef>>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct TransformToDef {
    #[serde(default)]
    pub offset: f32,
    #[serde(default = "default_one")]
    pub max: f32,
    #[serde(default = "default_one")]
    pub scale: f32,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PathConstraintDef {
    pub name: String,
    #[serde(default)]
    pub order: i32,
    #[serde(default, rename = "skin")]
    pub skin_required: bool,
    pub bones: Vec<String>,
    #[serde(alias = "slot")]
    pub target: String,
    #[serde(default, rename = "positionMode")]
    pub position_mode: Option<String>,
    #[serde(default, rename = "spacingMode")]
    pub spacing_mode: Option<String>,
    #[serde(default, rename = "rotateMode")]
    pub rotate_mode: Option<String>,
    #[serde(default, rename = "rotation")]
    pub offset_rotation: f32,
    #[serde(default)]
    pub position: f32,
    #[serde(default)]
    pub spacing: f32,
    #[serde(default = "default_one", rename = "mixRotate")]
    pub mix_rotate: f32,
    #[serde(default = "default_one", rename = "mixX")]
    pub mix_x: f32,
    #[serde(default, rename = "mixY")]
    pub mix_y: Option<f32>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PhysicsConstraintDef {
    pub name: String,
    #[serde(default)]
    pub order: i32,
    #[serde(default, rename = "skin")]
    pub skin_required: bool,
    pub bone: String,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub rotate: f32,
    #[serde(default, rename = "scaleX")]
    pub scale_x: f32,
    #[serde(default, rename = "scaleY")]
    pub scale_y: Option<String>,
    #[serde(default, rename = "shearX")]
    pub shear_x: f32,
    #[serde(default)]
    pub limit: Option<f32>,
    #[serde(default)]
    pub fps: Option<i32>,
    #[serde(default)]
    pub inertia: Option<f32>,
    #[serde(default)]
    pub strength: Option<f32>,
    #[serde(default)]
    pub damping: Option<f32>,
    #[serde(default)]
    pub mass: Option<f32>,
    #[serde(default)]
    pub wind: Option<f32>,
    #[serde(default)]
    pub gravity: Option<f32>,
    #[serde(default)]
    pub mix: Option<f32>,
    #[serde(default, rename = "inertiaGlobal")]
    pub inertia_global: bool,
    #[serde(default, rename = "strengthGlobal")]
    pub strength_global: bool,
    #[serde(default, rename = "dampingGlobal")]
    pub damping_global: bool,
    #[serde(default, rename = "massGlobal")]
    pub mass_global: bool,
    #[serde(default, rename = "windGlobal")]
    pub wind_global: bool,
    #[serde(default, rename = "gravityGlobal")]
    pub gravity_global: bool,
    #[serde(default, rename = "mixGlobal")]
    pub mix_global: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SliderConstraintDef {
    pub name: String,
    #[serde(default)]
    pub order: i32,
    #[serde(default, rename = "skin")]
    pub skin_required: bool,
    #[serde(default)]
    pub additive: bool,
    #[serde(default, rename = "loop")]
    pub looped: bool,
    #[serde(default)]
    pub time: f32,
    #[serde(default = "default_one")]
    pub mix: f32,
    #[serde(default)]
    pub max: f32,
    #[serde(default)]
    pub animation: Option<String>,
    #[serde(default)]
    pub bone: Option<String>,
    #[serde(default)]
    pub property: Option<String>,
    #[serde(default)]
    pub from: f32,
    #[serde(default)]
    pub to: f32,
    #[serde(default = "default_one")]
    pub scale: f32,
    #[serde(default)]
    pub local: bool,
}

pub(crate) struct ParsedConstraints {
    pub ik_constraints: Vec<IkConstraintData>,
    pub transform_constraints: Vec<TransformConstraintData>,
    pub path_constraints: Vec<PathConstraintData>,
    pub physics_constraints: Vec<PhysicsConstraintData>,
    pub slider_constraints: Vec<SliderConstraintData>,
    pub ik_index: HashMap<String, usize>,
    pub transform_index: HashMap<String, usize>,
    pub path_index: HashMap<String, usize>,
    pub physics_index: HashMap<String, usize>,
    pub slider_index: HashMap<String, usize>,
    pub pending_slider_animations: Vec<(usize, String)>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "parses all 5 Spine 4.3 constraint sections in one pass"
)]
pub(crate) fn parse_constraints(
    unified: Option<Vec<ConstraintDef>>,
    ik_legacy: Option<Vec<IkConstraintDef>>,
    transform_legacy: Option<Vec<TransformConstraintDef>>,
    path_legacy: Option<Vec<PathConstraintDef>>,
    physics_legacy: Option<Vec<PhysicsConstraintDef>>,
    slider_legacy: Option<Vec<SliderConstraintDef>>,
    bone_index: &HashMap<String, usize>,
    slot_index: &HashMap<String, usize>,
    scale: f32,
    budget: &mut LoadBudget,
) -> Result<ParsedConstraints, Error> {
    let (ik_defs, transform_defs, path_defs, physics_defs, slider_defs) =
        if let Some(constraints) = unified {
            let mut ik = Vec::new();
            let mut transform = Vec::new();
            let mut path = Vec::new();
            let mut physics = Vec::new();
            let mut slider = Vec::new();
            for (order, c) in constraints.into_iter().enumerate() {
                let order = order as i32;
                match c {
                    ConstraintDef::Ik(mut d) => {
                        d.order = order;
                        ik.push(d);
                    }
                    ConstraintDef::Transform(mut d) => {
                        d.order = order;
                        transform.push(d);
                    }
                    ConstraintDef::Path(mut d) => {
                        d.order = order;
                        path.push(d);
                    }
                    ConstraintDef::Physics(mut d) => {
                        d.order = order;
                        physics.push(d);
                    }
                    ConstraintDef::Slider(mut d) => {
                        d.order = order;
                        slider.push(d);
                    }
                }
            }
            (ik, transform, path, physics, slider)
        } else {
            (
                ik_legacy.unwrap_or_default(),
                transform_legacy.unwrap_or_default(),
                path_legacy.unwrap_or_default(),
                physics_legacy.unwrap_or_default(),
                slider_legacy.unwrap_or_default(),
            )
        };

    budget.charge_elements::<IkConstraintData>(ik_defs.len(), "ik constraints")?;
    let mut ik_constraints = Vec::with_capacity(ik_defs.len());
    for ik in ik_defs {
        let mut bones_indices = Vec::with_capacity(ik.bones.len());
        for bone_name in ik.bones {
            let idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown bone '{bone_name}' in IK constraint '{}'", ik.name),
            })?;
            bones_indices.push(idx);
        }
        let target = *bone_index.get(&ik.target).ok_or_else(|| Error::JsonParse {
            message: format!(
                "unknown target bone '{}' in IK constraint '{}'",
                ik.target, ik.name
            ),
        })?;
        ik_constraints.push(IkConstraintData {
            name: ik.name,
            bones: bones_indices,
            target,
            scale_y_mode: ik
                .scale_y
                .as_deref()
                .map(ScaleYMode::from_name)
                .unwrap_or_default(),
            mix: ik.mix,
            softness: ik.softness * scale,
            compress: ik.compress,
            stretch: ik.stretch,
            bend_direction: if ik.bend_positive { 1 } else { -1 },
            order: ik.order,
            skin_required: ik.skin_required,
        });
    }
    let mut ik_index = HashMap::with_capacity(ik_constraints.len());
    for (i, c) in ik_constraints.iter().enumerate() {
        ik_index.entry(c.name.clone()).or_insert(i);
    }

    budget.charge_elements::<TransformConstraintData>(
        transform_defs.len(),
        "transform constraints",
    )?;
    let mut transform_constraints = Vec::with_capacity(transform_defs.len());
    for c in transform_defs {
        let mut bones_indices = Vec::with_capacity(c.bones.len());
        for bone_name in c.bones {
            let idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
                message: format!(
                    "unknown bone '{bone_name}' in transform constraint '{}'",
                    c.name
                ),
            })?;
            bones_indices.push(idx);
        }
        let source = *bone_index.get(&c.source).ok_or_else(|| Error::JsonParse {
            message: format!(
                "unknown source bone '{}' in transform constraint '{}'",
                c.source, c.name
            ),
        })?;

        let mut used_rotate = false;
        let mut used_x = false;
        let mut used_y = false;
        let mut used_scale_x = false;
        let mut used_scale_y = false;
        let mut used_shear_y = false;

        let mut properties = Vec::<TransformFromProperty>::new();
        if let Some(props) = c.properties {
            for (from_name, from_def) in props {
                let Some(from_prop) = TransformProperty::from_json_name(from_name.as_str()) else {
                    return Err(Error::JsonParse {
                        message: format!("invalid transform constraint from property: {from_name}"),
                    });
                };
                let from_scale = if matches!(from_prop, TransformProperty::X | TransformProperty::Y)
                {
                    scale
                } else {
                    1.0
                };
                let mut to = Vec::<TransformToProperty>::new();
                if let Some(to_map) = from_def.to {
                    for (to_name, to_def) in to_map {
                        let Some(to_prop) = TransformProperty::from_json_name(to_name.as_str())
                        else {
                            return Err(Error::JsonParse {
                                message: format!(
                                    "invalid transform constraint to property: {to_name}"
                                ),
                            });
                        };
                        match to_prop {
                            TransformProperty::Rotate => used_rotate = true,
                            TransformProperty::X => used_x = true,
                            TransformProperty::Y => used_y = true,
                            TransformProperty::ScaleX => used_scale_x = true,
                            TransformProperty::ScaleY => used_scale_y = true,
                            TransformProperty::ShearY => used_shear_y = true,
                        }
                        let to_scale =
                            if matches!(to_prop, TransformProperty::X | TransformProperty::Y) {
                                scale
                            } else {
                                1.0
                            };
                        to.push(TransformToProperty {
                            property: to_prop,
                            offset: to_def.offset * to_scale,
                            max: to_def.max * to_scale,
                            scale: to_def.scale * to_scale / from_scale,
                        });
                    }
                }
                if !to.is_empty() {
                    properties.push(TransformFromProperty {
                        property: from_prop,
                        offset: from_def.offset * from_scale,
                        to,
                    });
                }
            }
        }

        let mix_rotate = if used_rotate {
            c.mix_rotate.unwrap_or(1.0)
        } else {
            0.0
        };
        let mix_x = if used_x { c.mix_x.unwrap_or(1.0) } else { 0.0 };
        let mix_y = if used_y {
            c.mix_y.unwrap_or(mix_x)
        } else {
            0.0
        };
        let mix_scale_x = if used_scale_x {
            c.mix_scale_x.unwrap_or(1.0)
        } else {
            0.0
        };
        let mix_scale_y = if used_scale_y {
            c.mix_scale_y.unwrap_or(mix_scale_x)
        } else {
            0.0
        };
        let mix_shear_y = if used_shear_y {
            c.mix_shear_y.unwrap_or(1.0)
        } else {
            0.0
        };

        transform_constraints.push(TransformConstraintData {
            name: c.name,
            order: c.order,
            skin_required: c.skin_required,
            bones: bones_indices,
            source,
            local_source: c.local_source,
            local_target: c.local_target,
            additive: c.additive,
            clamp: c.clamp,
            offsets: [
                c.rotation,
                c.x * scale,
                c.y * scale,
                c.scale_x,
                c.scale_y,
                c.shear_y,
            ],
            properties,
            mix_rotate,
            mix_x,
            mix_y,
            mix_scale_x,
            mix_scale_y,
            mix_shear_y,
        });
    }
    let mut transform_index = HashMap::with_capacity(transform_constraints.len());
    for (i, c) in transform_constraints.iter().enumerate() {
        transform_index.entry(c.name.clone()).or_insert(i);
    }

    budget.charge_elements::<PathConstraintData>(path_defs.len(), "path constraints")?;
    let mut path_constraints = Vec::with_capacity(path_defs.len());
    for c in path_defs {
        let mut bones_indices = Vec::with_capacity(c.bones.len());
        for bone_name in c.bones {
            let idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown bone '{bone_name}' in path constraint '{}'", c.name),
            })?;
            bones_indices.push(idx);
        }
        let target = *slot_index.get(&c.target).ok_or_else(|| Error::JsonParse {
            message: format!(
                "unknown target slot '{}' in path constraint '{}'",
                c.target, c.name
            ),
        })?;
        let position_mode = match c.position_mode.as_deref().unwrap_or("percent") {
            "fixed" => PositionMode::Fixed,
            "percent" => PositionMode::Percent,
            other => {
                return Err(Error::JsonParse {
                    message: format!(
                        "unsupported positionMode '{other}' in path constraint '{}'",
                        c.name
                    ),
                });
            }
        };
        let spacing_mode = match c.spacing_mode.as_deref().unwrap_or("length") {
            "length" => SpacingMode::Length,
            "fixed" => SpacingMode::Fixed,
            "percent" => SpacingMode::Percent,
            "proportional" => SpacingMode::Proportional,
            other => {
                return Err(Error::JsonParse {
                    message: format!(
                        "unsupported spacingMode '{other}' in path constraint '{}'",
                        c.name
                    ),
                });
            }
        };
        let rotate_mode = match c.rotate_mode.as_deref().unwrap_or("tangent") {
            "tangent" => RotateMode::Tangent,
            "chain" => RotateMode::Chain,
            "chainScale" => RotateMode::ChainScale,
            other => {
                return Err(Error::JsonParse {
                    message: format!(
                        "unsupported rotateMode '{other}' in path constraint '{}'",
                        c.name
                    ),
                });
            }
        };
        let mix_y = c.mix_y.unwrap_or(c.mix_x);
        let position = if position_mode == PositionMode::Fixed {
            c.position * scale
        } else {
            c.position
        };
        let spacing = if matches!(spacing_mode, SpacingMode::Length | SpacingMode::Fixed) {
            c.spacing * scale
        } else {
            c.spacing
        };
        path_constraints.push(PathConstraintData {
            name: c.name,
            order: c.order,
            bones: bones_indices,
            target,
            position_mode,
            spacing_mode,
            rotate_mode,
            offset_rotation: c.offset_rotation,
            position,
            spacing,
            mix_rotate: c.mix_rotate,
            mix_x: c.mix_x,
            mix_y,
            skin_required: c.skin_required,
        });
    }
    let mut path_index = HashMap::with_capacity(path_constraints.len());
    for (i, c) in path_constraints.iter().enumerate() {
        path_index.entry(c.name.clone()).or_insert(i);
    }

    budget.charge_elements::<PhysicsConstraintData>(physics_defs.len(), "physics constraints")?;
    let mut physics_constraints = Vec::with_capacity(physics_defs.len());
    for c in physics_defs {
        let bone = *bone_index.get(&c.bone).ok_or_else(|| Error::JsonParse {
            message: format!(
                "unknown bone '{}' in physics constraint '{}'",
                c.bone, c.name
            ),
        })?;
        let fps = c.fps.unwrap_or(60);
        if fps <= 0 {
            return Err(Error::Validation {
                message: format!(
                    "physics constraint '{}' has non-positive fps {}",
                    c.name, fps
                ),
            });
        }
        if fps > 1_000_000 {
            return Err(Error::Validation {
                message: format!(
                    "physics constraint '{}' has out-of-range fps {} (max 1_000_000)",
                    c.name, fps
                ),
            });
        }
        let step = 1.0 / fps as f32;
        let mass = c.mass.unwrap_or(1.0);
        if !mass.is_finite() || mass == 0.0 {
            return Err(Error::Validation {
                message: format!("physics constraint '{}' has invalid mass {}", c.name, mass),
            });
        }
        physics_constraints.push(PhysicsConstraintData {
            name: c.name,
            order: c.order,
            skin_required: c.skin_required,
            bone,
            x: c.x,
            y: c.y,
            rotate: c.rotate,
            scale_x: c.scale_x,
            scale_y_mode: c
                .scale_y
                .as_deref()
                .map(ScaleYMode::from_name)
                .unwrap_or_default(),
            shear_x: c.shear_x,
            limit: c.limit.unwrap_or(5000.0) * scale,
            step,
            inertia: c.inertia.unwrap_or(0.5),
            strength: c.strength.unwrap_or(100.0),
            damping: c.damping.unwrap_or(0.85),
            mass_inverse: 1.0 / mass,
            wind: c.wind.unwrap_or(0.0),
            gravity: c.gravity.unwrap_or(0.0),
            mix: c.mix.unwrap_or(1.0),
            inertia_global: c.inertia_global,
            strength_global: c.strength_global,
            damping_global: c.damping_global,
            mass_global: c.mass_global,
            wind_global: c.wind_global,
            gravity_global: c.gravity_global,
            mix_global: c.mix_global,
        });
    }
    let mut physics_index = HashMap::with_capacity(physics_constraints.len());
    for (i, c) in physics_constraints.iter().enumerate() {
        physics_index.entry(c.name.clone()).or_insert(i);
    }

    budget.charge_elements::<SliderConstraintData>(slider_defs.len(), "slider constraints")?;
    let mut pending_slider_animations = Vec::new();
    let mut slider_constraints = Vec::with_capacity(slider_defs.len());
    for c in slider_defs {
        let bone = match c.bone.as_deref() {
            None => None,
            Some(name) => Some(*bone_index.get(name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown bone '{name}' in slider constraint '{}'", c.name),
            })?),
        };
        let (setup_time, property, property_offset, offset, max, slider_scale, local) = match bone {
            Some(_) => {
                let property = c
                    .property
                    .as_deref()
                    .and_then(TransformProperty::from_json_name);
                let property_scale = match property {
                    Some(TransformProperty::X | TransformProperty::Y) => scale,
                    _ => 1.0,
                };
                if property.is_some() {
                    (
                        0.0,
                        property,
                        c.from * property_scale,
                        c.to,
                        c.max,
                        c.scale / property_scale,
                        c.local,
                    )
                } else {
                    (0.0, None, 0.0, 0.0, 0.0, 0.0, false)
                }
            }
            None => (c.time, None, 0.0, 0.0, 0.0, 0.0, false),
        };
        let idx = slider_constraints.len();
        if let Some(anim) = c.animation {
            pending_slider_animations.push((idx, anim));
        }
        slider_constraints.push(SliderConstraintData {
            name: c.name,
            order: c.order,
            skin_required: c.skin_required,
            setup_time,
            setup_mix: c.mix,
            additive: c.additive,
            looped: c.looped,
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
    }
    let mut slider_index = HashMap::with_capacity(slider_constraints.len());
    for (i, c) in slider_constraints.iter().enumerate() {
        slider_index.entry(c.name.clone()).or_insert(i);
    }

    Ok(ParsedConstraints {
        ik_constraints,
        transform_constraints,
        path_constraints,
        physics_constraints,
        slider_constraints,
        ik_index,
        transform_index,
        path_index,
        physics_index,
        slider_index,
        pending_slider_animations,
    })
}

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::{
    Error, IkConstraintData, PathConstraintData, PhysicsConstraintData, PositionMode, RotateMode,
    ScaleYMode, SliderConstraintData, SpacingMode, TransformConstraintData, TransformFromProperty,
    TransformProperty, TransformToProperty,
};

use super::bounded::{
    BoundedStringVecSeed, BudgetedStringSeed, GuardedKeySeed, JsonBudget, OptSeed,
};
use super::{default_one, default_true};

#[derive(Debug)]
pub(crate) enum ConstraintDef {
    Ik(IkConstraintDef),
    Transform(TransformConstraintDef),
    Path(PathConstraintDef),
    Physics(PhysicsConstraintDef),
    Slider(SliderConstraintDef),
}

#[derive(Debug)]
pub(crate) struct IkConstraintDef {
    pub name: String,
    pub order: i32,
    pub skin_required: bool,
    pub bones: Vec<String>,
    pub target: String,
    pub mix: f32,
    pub softness: f32,
    pub compress: bool,
    pub stretch: bool,
    pub scale_y: Option<String>,
    pub bend_positive: bool,
}

#[derive(Debug)]
pub(crate) struct TransformConstraintDef {
    pub name: String,
    pub order: i32,
    pub skin_required: bool,
    pub bones: Vec<String>,
    pub source: String,
    pub local_source: bool,
    pub local_target: bool,
    pub additive: bool,
    pub clamp: bool,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub shear_y: f32,
    pub properties: Option<IndexMap<String, TransformFromDef>>,
    pub mix_rotate: Option<f32>,
    pub mix_x: Option<f32>,
    pub mix_y: Option<f32>,
    pub mix_scale_x: Option<f32>,
    pub mix_scale_y: Option<f32>,
    pub mix_shear_y: Option<f32>,
}

#[derive(Debug, Default)]
pub(crate) struct TransformFromDef {
    pub offset: f32,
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

#[derive(Debug)]
pub(crate) struct PathConstraintDef {
    pub name: String,
    pub order: i32,
    pub skin_required: bool,
    pub bones: Vec<String>,
    pub slot: String,
    pub position_mode: Option<String>,
    pub spacing_mode: Option<String>,
    pub rotate_mode: Option<String>,
    pub offset_rotation: f32,
    pub position: f32,
    pub spacing: f32,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: Option<f32>,
}

#[derive(Debug)]
pub(crate) struct PhysicsConstraintDef {
    pub name: String,
    pub order: i32,
    pub skin_required: bool,
    pub bone: String,
    pub x: f32,
    pub y: f32,
    pub rotate: f32,
    pub scale_x: f32,
    pub scale_y: Option<String>,
    pub shear_x: f32,
    pub limit: Option<f32>,
    pub fps: Option<i32>,
    pub inertia: Option<f32>,
    pub strength: Option<f32>,
    pub damping: Option<f32>,
    pub mass: Option<f32>,
    pub wind: Option<f32>,
    pub gravity: Option<f32>,
    pub mix: Option<f32>,
    pub inertia_global: bool,
    pub strength_global: bool,
    pub damping_global: bool,
    pub mass_global: bool,
    pub wind_global: bool,
    pub gravity_global: bool,
    pub mix_global: bool,
}

#[derive(Debug)]
pub(crate) struct SliderConstraintDef {
    pub name: String,
    pub order: i32,
    pub skin_required: bool,
    pub additive: bool,
    pub looped: bool,
    pub time: f32,
    pub mix: f32,
    pub max: f32,
    pub animation: Option<String>,
    pub bone: Option<String>,
    pub property: Option<String>,
    pub from: f32,
    pub to: f32,
    pub scale: f32,
    pub local: bool,
}

// ---------------------------------------------------------------------------
// Streaming DeserializeSeed implementations (zero serde::Content buffering)
// ---------------------------------------------------------------------------

struct TransformToMapSeed<'a> {
    state: &'a mut JsonBudget,
}

impl<'de> DeserializeSeed<'de> for TransformToMapSeed<'_> {
    type Value = IndexMap<String, TransformToDef>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MapVisitor<'a> {
            state: &'a mut JsonBudget,
        }

        impl<'de> Visitor<'de> for MapVisitor<'_> {
            type Value = IndexMap<String, TransformToDef>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a transform constraint 'to' property map")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut out = IndexMap::new();
                while let Some(key) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: "transform constraint properties",
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_elements::<TransformToProperty, A::Error>(
                            1,
                            "transform constraint properties",
                        )?;
                    let val = map.next_value::<TransformToDef>()?;
                    out.insert(key, val);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(MapVisitor { state: self.state })
    }
}

struct TransformFromDefSeed<'a> {
    state: &'a mut JsonBudget,
}

impl<'de> DeserializeSeed<'de> for TransformFromDefSeed<'_> {
    type Value = TransformFromDef;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct FromVisitor<'a> {
            state: &'a mut JsonBudget,
        }

        impl<'de> Visitor<'de> for FromVisitor<'_> {
            type Value = TransformFromDef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a transform constraint 'from' property object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut offset = 0.0f32;
                let mut to = None;
                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    match key.as_ref() {
                        "offset" => offset = map.next_value()?,
                        "to" => {
                            to = map.next_value_seed(OptSeed(TransformToMapSeed {
                                state: self.state,
                            }))?;
                        }
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(TransformFromDef { offset, to })
            }
        }

        deserializer.deserialize_map(FromVisitor { state: self.state })
    }
}

struct TransformPropertiesMapSeed<'a> {
    state: &'a mut JsonBudget,
}

impl<'de> DeserializeSeed<'de> for TransformPropertiesMapSeed<'_> {
    type Value = IndexMap<String, TransformFromDef>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct PropsVisitor<'a> {
            state: &'a mut JsonBudget,
        }

        impl<'de> Visitor<'de> for PropsVisitor<'_> {
            type Value = IndexMap<String, TransformFromDef>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a transform constraint properties map")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut out = IndexMap::new();
                while let Some(key) = map.next_key_seed(GuardedKeySeed {
                    state: self.state,
                    context: "transform constraint properties",
                    next_index: out.len() + 1,
                    count_limit: None,
                })? {
                    self.state
                        .charge_elements::<TransformFromProperty, A::Error>(
                            1,
                            "transform constraint properties",
                        )?;
                    let val = map.next_value_seed(TransformFromDefSeed { state: self.state })?;
                    out.insert(key, val);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_map(PropsVisitor { state: self.state })
    }
}

/// Flat streaming seed used for both Spine 4.3 unified `constraints` objects (avoiding
/// `#[serde(tag = "type")]` `Content` buffering) and legacy typed arrays (`ik`/`transform`/...).
#[derive(Copy, Clone)]
enum ConstraintExpect {
    Unified,
    Ik,
    Transform,
    Path,
    Physics,
    Slider,
}

fn constraint_accepts_field(expect: ConstraintExpect, field: &str) -> bool {
    if matches!(expect, ConstraintExpect::Unified) || matches!(field, "name" | "order" | "skin") {
        return true;
    }
    match expect {
        ConstraintExpect::Unified => true,
        ConstraintExpect::Ik => matches!(
            field,
            "bones"
                | "target"
                | "mix"
                | "softness"
                | "compress"
                | "stretch"
                | "scaleY"
                | "bendPositive"
        ),
        ConstraintExpect::Transform => matches!(
            field,
            "bones"
                | "source"
                | "localSource"
                | "localTarget"
                | "additive"
                | "clamp"
                | "x"
                | "y"
                | "rotation"
                | "scaleX"
                | "scaleY"
                | "shearY"
                | "properties"
                | "mixRotate"
                | "mixX"
                | "mixY"
                | "mixScaleX"
                | "mixScaleY"
                | "mixShearY"
        ),
        ConstraintExpect::Path => matches!(
            field,
            "bones"
                | "slot"
                | "positionMode"
                | "spacingMode"
                | "rotateMode"
                | "rotation"
                | "position"
                | "spacing"
                | "mixRotate"
                | "mixX"
                | "mixY"
        ),
        ConstraintExpect::Physics => matches!(
            field,
            "bone"
                | "x"
                | "y"
                | "rotate"
                | "scaleX"
                | "scaleY"
                | "shearX"
                | "limit"
                | "fps"
                | "inertia"
                | "strength"
                | "damping"
                | "mass"
                | "wind"
                | "gravity"
                | "mix"
                | "inertiaGlobal"
                | "strengthGlobal"
                | "dampingGlobal"
                | "massGlobal"
                | "windGlobal"
                | "gravityGlobal"
                | "mixGlobal"
        ),
        ConstraintExpect::Slider => matches!(
            field,
            "additive"
                | "loop"
                | "time"
                | "mix"
                | "max"
                | "animation"
                | "bone"
                | "property"
                | "from"
                | "to"
                | "scale"
                | "local"
        ),
    }
}

struct SingleConstraintSeed<'a> {
    state: &'a mut JsonBudget,
    expect: ConstraintExpect,
}

impl<'de> DeserializeSeed<'de> for SingleConstraintSeed<'_> {
    type Value = ConstraintDef;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ConstraintVisitor<'a> {
            state: &'a mut JsonBudget,
            expect: ConstraintExpect,
        }

        impl<'de> Visitor<'de> for ConstraintVisitor<'_> {
            type Value = ConstraintDef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine constraint JSON object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let ctx = match self.expect {
                    ConstraintExpect::Unified => "json constraints",
                    ConstraintExpect::Ik => "ik constraints",
                    ConstraintExpect::Transform => "transform constraints",
                    ConstraintExpect::Path => "path constraints",
                    ConstraintExpect::Physics => "physics constraints",
                    ConstraintExpect::Slider => "slider constraints",
                };
                match self.expect {
                    ConstraintExpect::Ik => self
                        .state
                        .charge_elements::<IkConstraintData, A::Error>(1, ctx)?,
                    ConstraintExpect::Transform => self
                        .state
                        .charge_elements::<TransformConstraintData, A::Error>(1, ctx)?,
                    ConstraintExpect::Path => self
                        .state
                        .charge_elements::<PathConstraintData, A::Error>(1, ctx)?,
                    ConstraintExpect::Physics => self
                        .state
                        .charge_elements::<PhysicsConstraintData, A::Error>(1, ctx)?,
                    ConstraintExpect::Slider => self
                        .state
                        .charge_elements::<SliderConstraintData, A::Error>(1, ctx)?,
                    ConstraintExpect::Unified => {
                        // Charge a baseline constraint struct size up front; specialized fields
                        // (bones/properties/strings) are charged incrementally as they stream.
                        self.state
                            .charge_elements::<TransformConstraintData, A::Error>(1, ctx)?;
                    }
                }

                let mut kind: Option<String> = None;
                let mut name: Option<String> = None;
                let mut order: i32 = 0;
                let mut skin_required = false;
                let mut bones: Option<Vec<String>> = None;
                let mut target: Option<String> = None;
                let mut source: Option<String> = None;
                let mut slot: Option<String> = None;
                let mut bone: Option<String> = None;
                let mut mix: Option<f32> = None;
                let mut softness: f32 = 0.0;
                let mut compress = false;
                let mut stretch = false;
                let mut scale_y_str: Option<String> = None;
                let mut scale_y_num: Option<f32> = None;
                let mut bend_positive = default_true();

                let mut local_source = false;
                let mut local_target = false;
                let mut additive = false;
                let mut clamp = false;
                let mut x: f32 = 0.0;
                let mut y: f32 = 0.0;
                let mut rotation: f32 = 0.0;
                let mut scale_x: f32 = 0.0;
                let mut shear_x: f32 = 0.0;
                let mut shear_y: f32 = 0.0;
                let mut properties: Option<IndexMap<String, TransformFromDef>> = None;
                let mut mix_rotate: Option<f32> = None;
                let mut mix_x: Option<f32> = None;
                let mut mix_y: Option<f32> = None;
                let mut mix_scale_x: Option<f32> = None;
                let mut mix_scale_y: Option<f32> = None;
                let mut mix_shear_y: Option<f32> = None;

                let mut position_mode: Option<String> = None;
                let mut spacing_mode: Option<String> = None;
                let mut rotate_mode: Option<String> = None;
                let mut position: f32 = 0.0;
                let mut spacing: f32 = 0.0;

                let mut rotate: f32 = 0.0;
                let mut limit: Option<f32> = None;
                let mut fps: Option<i32> = None;
                let mut inertia: Option<f32> = None;
                let mut strength: Option<f32> = None;
                let mut damping: Option<f32> = None;
                let mut mass: Option<f32> = None;
                let mut wind: Option<f32> = None;
                let mut gravity: Option<f32> = None;
                let mut inertia_global = false;
                let mut strength_global = false;
                let mut damping_global = false;
                let mut mass_global = false;
                let mut wind_global = false;
                let mut gravity_global = false;
                let mut mix_global = false;

                let mut looped = false;
                let mut time: f32 = 0.0;
                let mut max: f32 = 0.0;
                let mut animation: Option<String> = None;
                let mut property: Option<String> = None;
                let mut from: f32 = 0.0;
                let mut to: f32 = 0.0;
                let mut scale: f32 = default_one();
                let mut local = false;

                while let Some(field) = map.next_key::<Cow<'de, str>>()? {
                    if !constraint_accepts_field(self.expect, field.as_ref()) {
                        let _ = map.next_value::<IgnoredAny>()?;
                        continue;
                    }
                    match field.as_ref() {
                        "type" => {
                            kind = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "name" => {
                            name = Some(map.next_value_seed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            })?);
                        }
                        "order" => order = map.next_value()?,
                        "skin" => skin_required = map.next_value()?,
                        "bones" => {
                            bones = map.next_value_seed(OptSeed(
                                BoundedStringVecSeed::<usize>::new(self.state, ctx),
                            ))?;
                        }
                        "target" => {
                            target = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "source" => {
                            source = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "slot" => {
                            slot = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "bone" => {
                            bone = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "mix" => mix = map.next_value()?,
                        "softness" => softness = map.next_value()?,
                        "compress" => compress = map.next_value()?,
                        "stretch" => stretch = map.next_value()?,
                        "scaleY" => {
                            // `scaleY` is a string mode (`"uniform"`/`"volume"`) on IK & physics
                            // constraints, and a float offset on transform constraints.
                            struct ScaleYFieldVisitor;
                            enum ScaleYField {
                                Str(String),
                                Num(f32),
                                Null,
                            }
                            impl<'de> Visitor<'de> for ScaleYFieldVisitor {
                                type Value = ScaleYField;
                                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                                    f.write_str("a scaleY mode string or float offset")
                                }
                                fn visit_str<E: de::Error>(
                                    self,
                                    v: &str,
                                ) -> Result<Self::Value, E> {
                                    Ok(ScaleYField::Str(v.to_owned()))
                                }
                                fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                                    Ok(ScaleYField::Num(v as f32))
                                }
                                fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                                    Ok(ScaleYField::Num(v as f32))
                                }
                                fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                                    Ok(ScaleYField::Num(v as f32))
                                }
                                fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                                    Ok(ScaleYField::Null)
                                }
                                fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                                    Ok(ScaleYField::Null)
                                }
                            }
                            struct ScaleYFieldSeed;
                            impl<'de> DeserializeSeed<'de> for ScaleYFieldSeed {
                                type Value = ScaleYField;
                                fn deserialize<D: Deserializer<'de>>(
                                    self,
                                    d: D,
                                ) -> Result<Self::Value, D::Error> {
                                    d.deserialize_any(ScaleYFieldVisitor)
                                }
                            }
                            match map.next_value_seed(ScaleYFieldSeed)? {
                                ScaleYField::Str(s) => {
                                    self.state.charge_str(&s, ctx)?;
                                    scale_y_str = Some(s);
                                    scale_y_num = None;
                                }
                                ScaleYField::Num(n) => {
                                    scale_y_num = Some(n);
                                    scale_y_str = None;
                                }
                                ScaleYField::Null => {
                                    scale_y_str = None;
                                    scale_y_num = None;
                                }
                            }
                        }
                        "bendPositive" => bend_positive = map.next_value()?,
                        "localSource" => local_source = map.next_value()?,
                        "localTarget" => local_target = map.next_value()?,
                        "additive" => additive = map.next_value()?,
                        "clamp" => clamp = map.next_value()?,
                        "x" => x = map.next_value()?,
                        "y" => y = map.next_value()?,
                        "rotation" => rotation = map.next_value()?,
                        "scaleX" => scale_x = map.next_value()?,
                        "shearX" => shear_x = map.next_value()?,
                        "shearY" => shear_y = map.next_value()?,
                        "properties" => {
                            properties =
                                map.next_value_seed(OptSeed(TransformPropertiesMapSeed {
                                    state: self.state,
                                }))?;
                        }
                        "mixRotate" => mix_rotate = map.next_value()?,
                        "mixX" => mix_x = map.next_value()?,
                        "mixY" => mix_y = map.next_value()?,
                        "mixScaleX" => mix_scale_x = map.next_value()?,
                        "mixScaleY" => mix_scale_y = map.next_value()?,
                        "mixShearY" => mix_shear_y = map.next_value()?,
                        "positionMode" => {
                            position_mode = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "spacingMode" => {
                            spacing_mode = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "rotateMode" => {
                            rotate_mode = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "position" => position = map.next_value()?,
                        "spacing" => spacing = map.next_value()?,
                        "rotate" => rotate = map.next_value()?,
                        "limit" => limit = map.next_value()?,
                        "fps" => fps = map.next_value()?,
                        "inertia" => inertia = map.next_value()?,
                        "strength" => strength = map.next_value()?,
                        "damping" => damping = map.next_value()?,
                        "mass" => mass = map.next_value()?,
                        "wind" => wind = map.next_value()?,
                        "gravity" => gravity = map.next_value()?,
                        "inertiaGlobal" => inertia_global = map.next_value()?,
                        "strengthGlobal" => strength_global = map.next_value()?,
                        "dampingGlobal" => damping_global = map.next_value()?,
                        "massGlobal" => mass_global = map.next_value()?,
                        "windGlobal" => wind_global = map.next_value()?,
                        "gravityGlobal" => gravity_global = map.next_value()?,
                        "mixGlobal" => mix_global = map.next_value()?,
                        "loop" => looped = map.next_value()?,
                        "time" => time = map.next_value()?,
                        "max" => max = map.next_value()?,
                        "animation" => {
                            animation = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "property" => {
                            property = map.next_value_seed(OptSeed(BudgetedStringSeed {
                                state: self.state,
                                context: ctx,
                            }))?;
                        }
                        "from" => from = map.next_value()?,
                        "to" => to = map.next_value()?,
                        "scale" => scale = map.next_value()?,
                        "local" => local = map.next_value()?,
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }

                let resolved_kind = match self.expect {
                    ConstraintExpect::Ik => ConstraintExpect::Ik,
                    ConstraintExpect::Transform => ConstraintExpect::Transform,
                    ConstraintExpect::Path => ConstraintExpect::Path,
                    ConstraintExpect::Physics => ConstraintExpect::Physics,
                    ConstraintExpect::Slider => ConstraintExpect::Slider,
                    ConstraintExpect::Unified => match kind.as_deref() {
                        Some("ik") => ConstraintExpect::Ik,
                        Some("transform") => ConstraintExpect::Transform,
                        Some("path") => ConstraintExpect::Path,
                        Some("physics") => ConstraintExpect::Physics,
                        Some("slider") => ConstraintExpect::Slider,
                        Some(other) => {
                            return Err(de::Error::custom(format!(
                                "unsupported constraint type '{other}'"
                            )));
                        }
                        None => return Err(de::Error::missing_field("type")),
                    },
                };

                let name = name.ok_or_else(|| de::Error::missing_field("name"))?;
                match resolved_kind {
                    ConstraintExpect::Ik => {
                        if scale_y_num.is_some() {
                            return Err(de::Error::custom(
                                "invalid type: number, expected scaleY mode string",
                            ));
                        }
                        let bones = bones.ok_or_else(|| de::Error::missing_field("bones"))?;
                        let target = target.ok_or_else(|| de::Error::missing_field("target"))?;
                        Ok(ConstraintDef::Ik(IkConstraintDef {
                            name,
                            order,
                            skin_required,
                            bones,
                            target,
                            mix: mix.unwrap_or_else(default_one),
                            softness,
                            compress,
                            stretch,
                            scale_y: scale_y_str,
                            bend_positive,
                        }))
                    }
                    ConstraintExpect::Transform => {
                        if scale_y_str.is_some() {
                            return Err(de::Error::custom(
                                "invalid type: string, expected f32 for transform scaleY",
                            ));
                        }
                        let bones = bones.ok_or_else(|| de::Error::missing_field("bones"))?;
                        Ok(ConstraintDef::Transform(TransformConstraintDef {
                            name,
                            order,
                            skin_required,
                            bones,
                            source: source.unwrap_or_default(),
                            local_source,
                            local_target,
                            additive,
                            clamp,
                            x,
                            y,
                            rotation,
                            scale_x,
                            scale_y: scale_y_num.unwrap_or(0.0),
                            shear_y,
                            properties,
                            mix_rotate,
                            mix_x,
                            mix_y,
                            mix_scale_x,
                            mix_scale_y,
                            mix_shear_y,
                        }))
                    }
                    ConstraintExpect::Path => {
                        let bones = bones.ok_or_else(|| de::Error::missing_field("bones"))?;
                        let slot = slot.ok_or_else(|| de::Error::missing_field("slot"))?;
                        Ok(ConstraintDef::Path(PathConstraintDef {
                            name,
                            order,
                            skin_required,
                            bones,
                            slot,
                            position_mode,
                            spacing_mode,
                            rotate_mode,
                            offset_rotation: rotation,
                            position,
                            spacing,
                            mix_rotate: mix_rotate.unwrap_or_else(default_one),
                            mix_x: mix_x.unwrap_or_else(default_one),
                            mix_y,
                        }))
                    }
                    ConstraintExpect::Physics => {
                        if scale_y_num.is_some() {
                            return Err(de::Error::custom(
                                "invalid type: number, expected scaleY mode string",
                            ));
                        }
                        let bone = bone.ok_or_else(|| de::Error::missing_field("bone"))?;
                        Ok(ConstraintDef::Physics(PhysicsConstraintDef {
                            name,
                            order,
                            skin_required,
                            bone,
                            x,
                            y,
                            rotate,
                            scale_x,
                            scale_y: scale_y_str,
                            shear_x,
                            limit,
                            fps,
                            inertia,
                            strength,
                            damping,
                            mass,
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
                        }))
                    }
                    ConstraintExpect::Slider => Ok(ConstraintDef::Slider(SliderConstraintDef {
                        name,
                        order,
                        skin_required,
                        additive,
                        looped,
                        time,
                        mix: mix.unwrap_or_else(default_one),
                        max,
                        animation,
                        bone,
                        property,
                        from,
                        to,
                        scale,
                        local,
                    })),
                    ConstraintExpect::Unified => unreachable!(),
                }
            }
        }

        deserializer.deserialize_map(ConstraintVisitor {
            state: self.state,
            expect: self.expect,
        })
    }
}

pub(crate) struct UnifiedConstraintsSeed<'a> {
    pub(crate) state: &'a mut JsonBudget,
}

impl<'de> DeserializeSeed<'de> for UnifiedConstraintsSeed<'_> {
    type Value = Vec<ConstraintDef>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<'a>(&'a mut JsonBudget);
        impl<'de> Visitor<'de> for SeqVisitor<'_> {
            type Value = Vec<ConstraintDef>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON array of Spine 4.3 constraints")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element_seed(SingleConstraintSeed {
                    state: self.0,
                    expect: ConstraintExpect::Unified,
                })? {
                    out.push(item);
                }
                Ok(out)
            }
        }
        deserializer.deserialize_seq(SeqVisitor(self.state))
    }
}

macro_rules! impl_legacy_constraint_vec_seed {
    ($seed_name:ident, $item_ty:ty, $expect:expr, $variant:ident) => {
        pub(crate) struct $seed_name<'a> {
            pub(crate) state: &'a mut JsonBudget,
        }

        impl<'de> DeserializeSeed<'de> for $seed_name<'_> {
            type Value = Vec<$item_ty>;

            fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: Deserializer<'de>,
            {
                struct SeqVisitor<'a>(&'a mut JsonBudget);
                impl<'de> Visitor<'de> for SeqVisitor<'_> {
                    type Value = Vec<$item_ty>;
                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        f.write_str("a JSON array of constraints")
                    }
                    fn visit_seq<A: SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<Self::Value, A::Error> {
                        let mut out = Vec::new();
                        while let Some(item) = seq.next_element_seed(SingleConstraintSeed {
                            state: self.0,
                            expect: $expect,
                        })? {
                            if let ConstraintDef::$variant(v) = item {
                                out.push(v);
                            }
                        }
                        Ok(out)
                    }
                }
                deserializer.deserialize_seq(SeqVisitor(self.state))
            }
        }
    };
}

impl_legacy_constraint_vec_seed!(IkConstraintsSeed, IkConstraintDef, ConstraintExpect::Ik, Ik);
impl_legacy_constraint_vec_seed!(
    TransformConstraintsSeed,
    TransformConstraintDef,
    ConstraintExpect::Transform,
    Transform
);
impl_legacy_constraint_vec_seed!(
    PathConstraintsSeed,
    PathConstraintDef,
    ConstraintExpect::Path,
    Path
);
impl_legacy_constraint_vec_seed!(
    PhysicsConstraintsSeed,
    PhysicsConstraintDef,
    ConstraintExpect::Physics,
    Physics
);
impl_legacy_constraint_vec_seed!(
    SliderConstraintsSeed,
    SliderConstraintDef,
    ConstraintExpect::Slider,
    Slider
);

// ---------------------------------------------------------------------------
// Resolution into validated SkeletonData constraint tables
// ---------------------------------------------------------------------------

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
                let from_scale = crate::codec::transform_property_scale(from_prop, scale);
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
                        let to_scale = crate::codec::transform_property_scale(to_prop, scale);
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

    let mut path_constraints = Vec::with_capacity(path_defs.len());
    for c in path_defs {
        let mut bones_indices = Vec::with_capacity(c.bones.len());
        for bone_name in c.bones {
            let idx = *bone_index.get(&bone_name).ok_or_else(|| Error::JsonParse {
                message: format!("unknown bone '{bone_name}' in path constraint '{}'", c.name),
            })?;
            bones_indices.push(idx);
        }
        let target = *slot_index.get(&c.slot).ok_or_else(|| Error::JsonParse {
            message: format!(
                "unknown target slot '{}' in path constraint '{}'",
                c.slot, c.name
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
                let property_scale = property
                    .map(|p| crate::codec::transform_property_scale(p, scale))
                    .unwrap_or(1.0);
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

use std::fmt;

use serde::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::{Curve, Error};

/// Maximum valid Spine 4.3 curve array length (`rgba2`: 7 channels * 4 Bezier floats = 28).
const MAX_CURVE_ARRAY_LEN: usize = 28;

/// Compact, bounded raw curve deserialized directly without `serde_json::Value`.
#[derive(Debug, Default)]
pub(crate) enum RawCurve {
    #[default]
    Linear,
    Stepped,
    /// Up to [`MAX_CURVE_ARRAY_LEN`] elements (`f32::NAN` marks a non-numeric or non-finite element).
    Array(Box<[f32]>),
    /// Curve array exceeded [`MAX_CURVE_ARRAY_LEN`]; excess elements were drained in O(1) memory.
    TooLong(usize),
}

impl RawCurve {
    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Self::Array(arr) => std::mem::size_of_val(arr.as_ref()),
            Self::Linear | Self::Stepped | Self::TooLong(_) => 0,
        }
    }
}

struct CurveNumber(f32);

impl<'de> Deserialize<'de> for CurveNumber {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct NumVisitor;

        impl<'de> Visitor<'de> for NumVisitor {
            type Value = CurveNumber;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a curve coordinate number")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(CurveNumber(v as f32))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(CurveNumber(v as f32))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                let converted = if v.is_finite() {
                    let f = v as f32;
                    if f.is_finite() { f } else { f32::NAN }
                } else {
                    f32::NAN
                };
                Ok(CurveNumber(converted))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(CurveNumber(f32::NAN))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(CurveNumber(f32::NAN))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(CurveNumber(f32::NAN))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(CurveNumber(f32::NAN))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(CurveNumber(f32::NAN))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(CurveNumber(f32::NAN))
            }
        }

        deserializer.deserialize_any(NumVisitor)
    }
}

impl<'de> Deserialize<'de> for RawCurve {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct CurveVisitor;

        impl<'de> Visitor<'de> for CurveVisitor {
            type Value = RawCurve;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Spine curve string or Bezier array")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(if v == "stepped" {
                    RawCurve::Stepped
                } else {
                    RawCurve::Linear
                })
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut elems =
                    Vec::with_capacity(seq.size_hint().unwrap_or(4).min(MAX_CURVE_ARRAY_LEN));
                let mut count = 0usize;
                while let Some(CurveNumber(n)) = seq.next_element::<CurveNumber>()? {
                    count += 1;
                    if count <= MAX_CURVE_ARRAY_LEN {
                        elems.push(n);
                    } else {
                        // Drain remaining elements in O(1) memory without allocating.
                        while seq.next_element::<IgnoredAny>()?.is_some() {
                            count = count.saturating_add(1);
                        }
                        return Ok(RawCurve::TooLong(count));
                    }
                }
                Ok(RawCurve::Array(elems.into_boxed_slice()))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(RawCurve::Linear)
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(RawCurve::Linear)
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(RawCurve::Linear)
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(RawCurve::Linear)
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawCurve::Linear)
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawCurve::Linear)
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(RawCurve::Linear)
            }
        }

        deserializer.deserialize_any(CurveVisitor)
    }
}

pub(crate) fn timeline_keys_with_next<T>(keys: Vec<T>) -> impl Iterator<Item = (T, bool)> {
    let frame_count = keys.len();
    keys.into_iter()
        .enumerate()
        .map(move |(frame_index, key)| (key, frame_index + 1 < frame_count))
}

fn curve_number(value: f32) -> Option<f32> {
    value.is_finite().then_some(value)
}

pub(crate) fn parse_curve_1(
    value: Option<&RawCurve>,
    has_next_frame: bool,
    scale: f32,
    context: &str,
) -> Result<Curve, Error> {
    if !has_next_frame {
        return Ok(Curve::Linear);
    }

    let Some(value) = value else {
        return Ok(Curve::Linear);
    };

    let arr = match value {
        RawCurve::Linear => return Ok(Curve::Linear),
        RawCurve::Stepped => return Ok(Curve::Stepped),
        RawCurve::TooLong(len) => {
            return Err(Error::JsonInvalidCurve {
                context: context.to_string(),
                message: format!("expected 4 numbers, got {len}"),
            });
        }
        RawCurve::Array(arr) => arr.as_ref(),
    };

    if arr.len() != 4 {
        return Err(Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("expected 4 numbers, got {}", arr.len()),
        });
    }

    let cx1 = curve_number(arr[0]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[0] must be a finite number".to_string(),
    })?;
    let cy1 = curve_number(arr[1]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[1] must be a finite number".to_string(),
    })? * scale;
    let cx2 = curve_number(arr[2]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[2] must be a finite number".to_string(),
    })?;
    let cy2 = curve_number(arr[3]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[3] must be a finite number".to_string(),
    })? * scale;
    if !cy1.is_finite() || !cy2.is_finite() {
        return Err(Error::JsonInvalidCurve {
            context: context.to_string(),
            message: "scaled curve coordinate is non-finite".to_string(),
        });
    }

    Ok(Curve::Bezier { cx1, cy1, cx2, cy2 })
}

pub(crate) fn parse_curve_n<const N: usize>(
    value: Option<&RawCurve>,
    has_next_frame: bool,
    scales: [f32; N],
    context: &str,
) -> Result<[Curve; N], Error> {
    if !has_next_frame {
        return Ok([Curve::Linear; N]);
    }

    let Some(value) = value else {
        return Ok([Curve::Linear; N]);
    };

    let expected = 4 * N;
    let arr = match value {
        RawCurve::Linear => return Ok([Curve::Linear; N]),
        RawCurve::Stepped => return Ok([Curve::Stepped; N]),
        RawCurve::TooLong(len) => {
            return Err(Error::JsonInvalidCurve {
                context: context.to_string(),
                message: format!("expected {expected} numbers, got {len}"),
            });
        }
        RawCurve::Array(arr) => arr.as_ref(),
    };

    if arr.len() != expected {
        return Err(Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("expected {expected} numbers, got {}", arr.len()),
        });
    }

    let mut out = [Curve::Linear; N];
    for value_index in 0..N {
        let base = value_index * 4;
        let cx1 = curve_number(arr[base]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{base}] must be a finite number"),
        })?;
        let cy1 = curve_number(arr[base + 1]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{}] must be a finite number", base + 1),
        })? * scales[value_index];
        let cx2 = curve_number(arr[base + 2]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{}] must be a finite number", base + 2),
        })?;
        let cy2 = curve_number(arr[base + 3]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{}] must be a finite number", base + 3),
        })? * scales[value_index];
        if !cy1.is_finite() || !cy2.is_finite() {
            return Err(Error::JsonInvalidCurve {
                context: context.to_string(),
                message: "scaled curve coordinate is non-finite".to_string(),
            });
        }
        out[value_index] = Curve::Bezier { cx1, cy1, cx2, cy2 };
    }

    Ok(out)
}

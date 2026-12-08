use crate::{Curve, Error};

pub(crate) fn timeline_keys_with_next<T>(keys: Vec<T>) -> impl Iterator<Item = (T, bool)> {
    let frame_count = keys.len();
    keys.into_iter()
        .enumerate()
        .map(move |(frame_index, key)| (key, frame_index + 1 < frame_count))
}

pub(crate) fn curve_number(value: &serde_json::Value) -> Option<f32> {
    if !value.is_number() {
        return None;
    }
    let s = value.to_string();
    if s.is_empty() {
        return None;
    }
    Some(parse_spine_cpp_style_number_to_f32(&s))
}

/// Port of `spine-cpp` `Json.cpp::parseNumber` to maintain tight numeric parity on curve-heavy
/// timelines.
fn parse_spine_cpp_style_number_to_f32(input: &str) -> f32 {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return 0.0;
    }

    let mut i = 0usize;
    let mut negative = false;
    if bytes[i] == b'-' {
        negative = true;
        i += 1;
    }

    let mut result = 0.0f64;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        result = result * 10.0 + (bytes[i] - b'0') as f64;
        i += 1;
    }

    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let mut fraction = 0.0f64;
        let mut n = 0i32;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            fraction = fraction * 10.0 + (bytes[i] - b'0') as f64;
            i += 1;
            n += 1;
        }
        if n > 0 {
            result += fraction / 10.0f64.powi(n);
        }
    }

    if negative {
        result = -result;
    }

    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        let mut exp_negative = false;
        if i < bytes.len() && bytes[i] == b'-' {
            exp_negative = true;
            i += 1;
        } else if i < bytes.len() && bytes[i] == b'+' {
            i += 1;
        }

        let mut exponent = 0.0f64;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            exponent = exponent * 10.0 + (bytes[i] - b'0') as f64;
            i += 1;
        }

        if exp_negative {
            result /= 10.0f64.powf(exponent);
        } else {
            result *= 10.0f64.powf(exponent);
        }
    }

    result as f32
}

pub(crate) fn parse_curve_1(
    value: Option<&serde_json::Value>,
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

    if let Some(s) = value.as_str() {
        return Ok(match s {
            "stepped" => Curve::Stepped,
            _ => Curve::Linear,
        });
    }

    let Some(arr) = value.as_array() else {
        return Ok(Curve::Linear);
    };

    if arr.len() != 4 {
        return Err(Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("expected 4 numbers, got {}", arr.len()),
        });
    }

    let cx1 = curve_number(&arr[0]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[0] must be a number".to_string(),
    })?;
    let cy1 = curve_number(&arr[1]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[1] must be a number".to_string(),
    })? * scale;
    let cx2 = curve_number(&arr[2]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[2] must be a number".to_string(),
    })?;
    let cy2 = curve_number(&arr[3]).ok_or_else(|| Error::JsonInvalidCurve {
        context: context.to_string(),
        message: "curve[3] must be a number".to_string(),
    })? * scale;

    Ok(Curve::Bezier { cx1, cy1, cx2, cy2 })
}

pub(crate) fn parse_curve_n<const N: usize>(
    value: Option<&serde_json::Value>,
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

    if let Some(s) = value.as_str() {
        return Ok(match s {
            "stepped" => [Curve::Stepped; N],
            _ => [Curve::Linear; N],
        });
    }

    let Some(arr) = value.as_array() else {
        return Ok([Curve::Linear; N]);
    };

    let expected = 4 * N;
    if arr.len() != expected {
        return Err(Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("expected {expected} numbers, got {}", arr.len()),
        });
    }

    let mut out = [Curve::Linear; N];
    for value_index in 0..N {
        let base = value_index * 4;
        let cx1 = curve_number(&arr[base]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{base}] must be a number"),
        })?;
        let cy1 = curve_number(&arr[base + 1]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{}] must be a number", base + 1),
        })? * scales[value_index];
        let cx2 = curve_number(&arr[base + 2]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{}] must be a number", base + 2),
        })?;
        let cy2 = curve_number(&arr[base + 3]).ok_or_else(|| Error::JsonInvalidCurve {
            context: context.to_string(),
            message: format!("curve[{}] must be a number", base + 3),
        })? * scales[value_index];
        out[value_index] = Curve::Bezier { cx1, cy1, cx2, cy2 };
    }

    Ok(out)
}

//! Load Spine 4.3 JSON exports with [`crate::SkeletonData::from_json_str`] or supply a scale
//! factor and resource budget with [`crate::SkeletonData::from_json_str_with_limits`].

mod animations;
mod attachments;
mod constraints;
mod curves;
mod skeleton;

use std::sync::Arc;

use serde::de::DeserializeOwned;

use crate::{Error, LoadLimits, SkeletonData};

impl SkeletonData {
    /// Loads a shared Spine 4.3 JSON skeleton at its exported scale with default [`LoadLimits`].
    /// See [`Self::from_json_str_with_limits`] for the validation and error behavior.
    pub fn from_json_str(input: &str) -> Result<Arc<Self>, Error> {
        Self::from_json_str_with_limits(input, 1.0, LoadLimits::default())
    }

    /// Loads a shared Spine 4.3 JSON skeleton with default [`LoadLimits`] and a spatial scale
    /// factor.
    /// The scale must be finite and positive. See [`Self::from_json_str_with_limits`].
    pub fn from_json_str_with_scale(input: &str, scale: f32) -> Result<Arc<Self>, Error> {
        Self::from_json_str_with_limits(input, scale, LoadLimits::default())
    }

    /// Loads and validates a shared Spine 4.3 JSON skeleton under custom resource limits.
    ///
    /// `scale` multiplies spatial values such as bone translations and attachment vertices.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid scale, unsupported export version, malformed or inconsistent
    /// data, or a resource budget overrun.
    pub fn from_json_str_with_limits(
        input: &str,
        scale: f32,
        limits: LoadLimits,
    ) -> Result<Arc<Self>, Error> {
        limits.check_input_bytes(input.len(), "json skeleton")?;
        check_json_nesting_depth(input, limits.max_json_depth)?;
        skeleton::load_json_skeleton(input, scale, limits)
    }
}

/// Fast O(N) non-recursive JSON structural nesting depth guard run before `serde_json`
/// deserialization to prevent stack exhaustion on malicious payloads.
pub(crate) fn check_json_nesting_depth(input: &str, max_depth: usize) -> Result<(), Error> {
    let bytes = input.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max_depth {
                    return Err(Error::LimitExceeded {
                        limit: "max_json_depth",
                        actual: depth,
                        max: max_depth,
                        context: "json skeleton".to_string(),
                    });
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn from_json_value<T: DeserializeOwned>(
    value: serde_json::Value,
    context: &str,
) -> Result<T, Error> {
    serde_json::from_value(value).map_err(|e| Error::JsonParse {
        message: format!("{context}: {e}"),
    })
}

pub(crate) fn parse_hex_color_rgba(input: &str, context: &str) -> Result<[f32; 4], Error> {
    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }

    let bytes = input.as_bytes();
    let (r, g, b, a) = match bytes.len() {
        6 => {
            let r = hex(bytes[0]).zip(hex(bytes[1])).map(|(h, l)| (h << 4) | l);
            let g = hex(bytes[2]).zip(hex(bytes[3])).map(|(h, l)| (h << 4) | l);
            let b = hex(bytes[4]).zip(hex(bytes[5])).map(|(h, l)| (h << 4) | l);
            (r, g, b, Some(255))
        }
        8 => {
            let r = hex(bytes[0]).zip(hex(bytes[1])).map(|(h, l)| (h << 4) | l);
            let g = hex(bytes[2]).zip(hex(bytes[3])).map(|(h, l)| (h << 4) | l);
            let b = hex(bytes[4]).zip(hex(bytes[5])).map(|(h, l)| (h << 4) | l);
            let a = hex(bytes[6]).zip(hex(bytes[7])).map(|(h, l)| (h << 4) | l);
            (r, g, b, a)
        }
        _ => {
            return Err(Error::JsonInvalidColor {
                context: context.to_string(),
                value: input.to_string(),
            });
        }
    };

    let (Some(r), Some(g), Some(b), Some(a)) = (r, g, b, a) else {
        return Err(Error::JsonInvalidColor {
            context: context.to_string(),
            value: input.to_string(),
        });
    };

    Ok([
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a as f32 / 255.0,
    ])
}

pub(crate) fn parse_hex_color_rgb(input: &str, context: &str) -> Result<[f32; 3], Error> {
    let rgba = parse_hex_color_rgba(input, context)?;
    Ok([rgba[0], rgba[1], rgba[2]])
}

pub(crate) fn default_one() -> f32 {
    1.0
}

pub(crate) fn default_true() -> bool {
    true
}

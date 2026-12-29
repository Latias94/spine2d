use indexmap::IndexSet;

use crate::{Curve, Error};

use super::reader::{CURVE_BEZIER, CURVE_LINEAR, CURVE_STEPPED};

/// Pure-std big-endian Spine 4.3 binary writer with strict wire-range checks.
pub(crate) struct BinaryOutput {
    buf: Vec<u8>,
}

impl BinaryOutput {
    pub(crate) fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }

    pub(crate) fn into_vec(self) -> Vec<u8> {
        self.buf
    }

    #[inline]
    pub(crate) fn write_u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    #[inline]
    pub(crate) fn write_bool(&mut self, value: bool) {
        self.buf.push(u8::from(value));
    }

    #[inline]
    pub(crate) fn write_i32_be(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    #[inline]
    pub(crate) fn write_u32_be(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    #[inline]
    pub(crate) fn write_i64_be(&mut self, value: i64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    #[inline]
    pub(crate) fn write_f32_be(&mut self, value: f32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// Writes a Spine varint (`optimizePositive = true`).
    pub(crate) fn write_varint_u32(&mut self, mut value: u32) {
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
                self.buf.push(byte);
            } else {
                self.buf.push(byte);
                break;
            }
        }
    }

    /// Writes a ZigZag-encoded signed varint (`optimizePositive = false`, used by event `int`).
    pub(crate) fn write_varint_i32_zigzag(&mut self, value: i32) {
        let zigzag = ((value << 1) ^ (value >> 31)) as u32;
        self.write_varint_u32(zigzag);
    }

    /// Writes a signed draw-order offset encoded with `optimizePositive = true` (`SkeletonBinary.cpp:1461`).
    pub(crate) fn write_varint_i32_signed_offset(&mut self, value: i32) {
        self.write_varint_u32(value as u32);
    }

    pub(crate) fn write_count(&mut self, count: usize, context: &str) -> Result<(), Error> {
        if count > i32::MAX as usize {
            return Err(Error::BinaryEncode {
                message: format!("{context}: count {count} exceeds Spine varint i32::MAX"),
            });
        }
        self.write_varint_u32(count as u32);
        Ok(())
    }

    /// Writes a length-prefixed UTF-8 string (`None` -> `0`, `Some("")` -> `1`, `Some(s)` -> `len + 1`).
    pub(crate) fn write_string(&mut self, value: Option<&str>, context: &str) -> Result<(), Error> {
        let Some(s) = value else {
            self.write_u8(0);
            return Ok(());
        };
        if s.len() >= i32::MAX as usize {
            return Err(Error::BinaryEncode {
                message: format!("{context}: string length {} exceeds i32::MAX - 1", s.len()),
            });
        }
        self.write_varint_u32((s.len() + 1) as u32);
        self.buf.extend_from_slice(s.as_bytes());
        Ok(())
    }

    /// Writes `None` when empty and `Some(s)` otherwise.
    pub(crate) fn write_optional_string(
        &mut self,
        value: &str,
        context: &str,
    ) -> Result<(), Error> {
        if value.is_empty() {
            self.write_u8(0);
            Ok(())
        } else {
            self.write_string(Some(value), context)
        }
    }

    /// Writes a 1-based reference into the skeleton string table (`None` -> `0`).
    pub(crate) fn write_string_ref(
        &mut self,
        value: Option<&str>,
        table: &StringTable<'_>,
        context: &str,
    ) -> Result<(), Error> {
        let Some(s) = value else {
            self.write_u8(0);
            return Ok(());
        };
        let idx = table.index_of(s).ok_or_else(|| Error::BinaryEncode {
            message: format!("{context}: string '{s}' missing from interned string table"),
        })?;
        self.write_count(idx + 1, context)
    }

    pub(crate) fn write_bezier(
        &mut self,
        cx1: f32,
        cy1: f32,
        cx2: f32,
        cy2: f32,
        inv_scale: f32,
        context: &str,
    ) -> Result<(), Error> {
        let sy1 = cy1 * inv_scale;
        let sy2 = cy2 * inv_scale;
        if !cx1.is_finite() || !sy1.is_finite() || !cx2.is_finite() || !sy2.is_finite() {
            return Err(Error::BinaryEncode {
                message: format!("{context}: non-finite Bezier control point after scaling"),
            });
        }
        self.write_f32_be(cx1);
        self.write_f32_be(sy1);
        self.write_f32_be(cx2);
        self.write_f32_be(sy2);
        Ok(())
    }

    pub(crate) fn write_curve_1(
        &mut self,
        curve: Curve,
        inv_scale: f32,
        context: &str,
    ) -> Result<(), Error> {
        match curve {
            Curve::Linear => self.write_u8(CURVE_LINEAR),
            Curve::Stepped => self.write_u8(CURVE_STEPPED),
            Curve::Bezier { cx1, cy1, cx2, cy2 } => {
                self.write_u8(CURVE_BEZIER);
                self.write_bezier(cx1, cy1, cx2, cy2, inv_scale, context)?;
            }
        }
        Ok(())
    }

    pub(crate) fn write_curve_n<const N: usize>(
        &mut self,
        curves: [Curve; N],
        prev: (f32, [f32; N]),
        next: (f32, [f32; N]),
        inv_scales: [f32; N],
        context: &str,
    ) -> Result<(), Error> {
        let (t1, v1) = prev;
        let (t2, v2) = next;
        match classify_curve_group(&curves, context)? {
            CurveGroupKind::Linear => self.write_u8(CURVE_LINEAR),
            CurveGroupKind::Stepped => self.write_u8(CURVE_STEPPED),
            CurveGroupKind::Bezier => {
                self.write_u8(CURVE_BEZIER);
                for i in 0..N {
                    let (cx1, cy1, cx2, cy2) = match curves[i] {
                        Curve::Bezier { cx1, cy1, cx2, cy2 } => (cx1, cy1, cx2, cy2),
                        Curve::Linear => linear_as_bezier(t1, v1[i], t2, v2[i]),
                        Curve::Stepped => unreachable!("checked by classify_curve_group"),
                    };
                    self.write_bezier(cx1, cy1, cx2, cy2, inv_scales[i], context)?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum CurveGroupKind {
    Linear,
    Stepped,
    Bezier,
}

pub(crate) fn classify_curve_group(
    curves: &[Curve],
    context: &str,
) -> Result<CurveGroupKind, Error> {
    let mut has_stepped = false;
    let mut has_bezier = false;
    let mut has_linear = false;
    for &c in curves {
        match c {
            Curve::Linear => has_linear = true,
            Curve::Stepped => has_stepped = true,
            Curve::Bezier { .. } => has_bezier = true,
        }
    }
    if has_stepped && (has_linear || has_bezier) {
        return Err(Error::BinaryEncode {
            message: format!(
                "{context}: Spine .skel cannot mix Stepped with Linear/Bezier channels on one frame"
            ),
        });
    }
    if has_stepped {
        Ok(CurveGroupKind::Stepped)
    } else if has_bezier {
        Ok(CurveGroupKind::Bezier)
    } else {
        Ok(CurveGroupKind::Linear)
    }
}

#[inline]
pub(crate) fn linear_as_bezier(t1: f32, v1: f32, t2: f32, v2: f32) -> (f32, f32, f32, f32) {
    let dt = t2 - t1;
    let dv = v2 - v1;
    (
        t1 + dt / 3.0,
        v1 + dv / 3.0,
        t1 + dt * (2.0 / 3.0),
        v1 + dv * (2.0 / 3.0),
    )
}

/// Ordered deduplicated string table for Section 2 of Spine 4.3 `.skel`.
pub(crate) struct StringTable<'a> {
    entries: IndexSet<&'a str>,
}

impl<'a> StringTable<'a> {
    pub(crate) fn new() -> Self {
        Self {
            entries: IndexSet::new(),
        }
    }

    pub(crate) fn intern(&mut self, s: &'a str) {
        self.entries.insert(s);
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &&'a str> {
        self.entries.iter()
    }

    pub(crate) fn index_of(&self, s: &str) -> Option<usize> {
        self.entries.get_index_of(s)
    }
}

#[inline]
pub(crate) fn float_to_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
pub(crate) fn color_to_rgba8888(color: [f32; 4]) -> u32 {
    let r = u32::from(float_to_u8(color[0]));
    let g = u32::from(float_to_u8(color[1]));
    let b = u32::from(float_to_u8(color[2]));
    let a = u32::from(float_to_u8(color[3]));
    (r << 24) | (g << 16) | (b << 8) | a
}

#[inline]
pub(crate) fn color_to_rgb888(color: [f32; 3]) -> u32 {
    let r = u32::from(float_to_u8(color[0]));
    let g = u32::from(float_to_u8(color[1]));
    let b = u32::from(float_to_u8(color[2]));
    (r << 16) | (g << 8) | b
}

/// Encodes `SkeletonData::hash` into the 64-bit big-endian integer stored in `.skel` headers.
///
/// - Empty string -> `0`
/// - Decimal `i64` (as produced by binary decoding) -> exact `i64`
/// - 11- or 12-character standard Base64 (as emitted by Spine Editor JSON exports) -> exact BE `i64`
/// - Any other non-empty string -> deterministic 64-bit FNV-1a digest
pub(crate) fn encode_header_hash(hash: &str) -> i64 {
    if hash.is_empty() {
        return 0;
    }
    let is_canonical_decimal = !hash.starts_with('+')
        && !(hash.len() > 1 && (hash.starts_with('0') || hash.starts_with("-0")));
    if is_canonical_decimal && let Ok(parsed) = hash.parse::<i64>() {
        return parsed;
    }
    if let Some(bytes) = decode_base64_8_bytes(hash) {
        return i64::from_be_bytes(bytes);
    }
    // Deterministic 64-bit FNV-1a fallback for custom metadata strings.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in hash.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h as i64
}

fn decode_base64_8_bytes(input: &str) -> Option<[u8; 8]> {
    let trimmed = input.strip_suffix('=').unwrap_or(input);
    let raw = trimmed.as_bytes();
    if raw.len() != 11 {
        return None;
    }
    let mut vals = [0u8; 11];
    for (i, &b) in raw.iter().enumerate() {
        vals[i] = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
    }
    // 11 base64 chars = 66 bits; bottom 2 bits of last char must be 0 for a valid 64-bit value.
    if (vals[10] & 0x03) != 0 {
        return None;
    }
    let b0 = (vals[0] << 2) | (vals[1] >> 4);
    let b1 = (vals[1] << 4) | (vals[2] >> 2);
    let b2 = (vals[2] << 6) | vals[3];
    let b3 = (vals[4] << 2) | (vals[5] >> 4);
    let b4 = (vals[5] << 4) | (vals[6] >> 2);
    let b5 = (vals[6] << 6) | vals[7];
    let b6 = (vals[8] << 2) | (vals[9] >> 4);
    let b7 = (vals[9] << 4) | (vals[10] >> 2);
    Some([b0, b1, b2, b3, b4, b5, b6, b7])
}

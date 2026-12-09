use std::sync::Arc;

use crate::{Curve, Error, FloatFrame, LoadBudget, LoadLimits, RotateFrame, Vec2Frame};

pub(crate) const CURVE_LINEAR: u8 = 0;
pub(crate) const CURVE_STEPPED: u8 = 1;
pub(crate) const CURVE_BEZIER: u8 = 2;

/// Pure-std big-endian binary reader with explicit bounds checking and [`LoadBudget`] tracking.
pub(crate) struct BinaryInput<'a> {
    data: &'a [u8],
    pos: usize,
    pub(crate) budget: LoadBudget,
}

impl<'a> BinaryInput<'a> {
    pub(crate) fn new(data: &'a [u8], limits: LoadLimits) -> Self {
        Self {
            data,
            pos: 0,
            budget: LoadBudget::new(limits),
        }
    }

    #[cfg(test)]
    pub(crate) fn position(&self) -> usize {
        self.pos
    }

    #[inline]
    pub(crate) fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_bytes<const N: usize>(&mut self, context: &str) -> Result<[u8; N], Error> {
        let end = self.pos.checked_add(N).ok_or_else(|| Error::BinaryParse {
            message: format!("{context}: cursor overflow"),
        })?;
        if end > self.data.len() {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: unexpected EOF (need {N} bytes, remaining {})",
                    self.remaining()
                ),
            });
        }
        let mut buf = [0u8; N];
        buf.copy_from_slice(&self.data[self.pos..end]);
        self.pos = end;
        Ok(buf)
    }

    #[inline]
    pub(crate) fn read_u8(&mut self, context: &str) -> Result<u8, Error> {
        Ok(self.read_bytes::<1>(context)?[0])
    }

    #[inline]
    pub(crate) fn read_bool(&mut self, context: &str) -> Result<bool, Error> {
        Ok(self.read_u8(context)? != 0)
    }

    #[inline]
    pub(crate) fn read_i32_be(&mut self, context: &str) -> Result<i32, Error> {
        Ok(i32::from_be_bytes(self.read_bytes::<4>(context)?))
    }

    #[inline]
    pub(crate) fn read_u32_be(&mut self, context: &str) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.read_bytes::<4>(context)?))
    }

    #[inline]
    pub(crate) fn read_i64_be(&mut self, context: &str) -> Result<i64, Error> {
        Ok(i64::from_be_bytes(self.read_bytes::<8>(context)?))
    }

    #[inline]
    pub(crate) fn read_f32_be(&mut self, context: &str) -> Result<f32, Error> {
        Ok(f32::from_be_bytes(self.read_bytes::<4>(context)?))
    }

    /// Reads a Spine varint (`optimizePositive = true`), returning the raw 32-bit unsigned value.
    pub(crate) fn read_varint_u32(&mut self, context: &str) -> Result<u32, Error> {
        let b = self.read_u8(context)?;
        let mut value = (b & 0x7f) as u32;
        if (b & 0x80) != 0 {
            let b = self.read_u8(context)?;
            value |= ((b & 0x7f) as u32) << 7;
            if (b & 0x80) != 0 {
                let b = self.read_u8(context)?;
                value |= ((b & 0x7f) as u32) << 14;
                if (b & 0x80) != 0 {
                    let b = self.read_u8(context)?;
                    value |= ((b & 0x7f) as u32) << 21;
                    if (b & 0x80) != 0 {
                        let b = self.read_u8(context)?;
                        if b > 0x0f {
                            return Err(Error::BinaryParse {
                                message: format!("{context}: varint exceeds 32 payload bits"),
                            });
                        }
                        value |= ((b & 0x0f) as u32) << 28;
                    }
                }
            }
        }
        Ok(value)
    }

    /// Reads a non-negative varint count (`optimizePositive = true`), validating `<= i32::MAX`
    /// and ensuring the remaining input holds at least `count * min_bytes_per_item` bytes before
    /// any allocation occurs.
    pub(crate) fn read_count(
        &mut self,
        min_bytes_per_item: usize,
        context: &str,
    ) -> Result<usize, Error> {
        let raw = self.read_varint_u32(context)?;
        if raw > i32::MAX as u32 {
            return Err(Error::BinaryParse {
                message: format!("{context}: negative varint count ({})", raw as i32),
            });
        }
        let count = raw as usize;
        if min_bytes_per_item > 0 {
            let needed =
                count
                    .checked_mul(min_bytes_per_item)
                    .ok_or_else(|| Error::BinaryParse {
                        message: format!("{context}: count {count} overflows byte length"),
                    })?;
            if needed > self.remaining() {
                return Err(Error::BinaryParse {
                    message: format!(
                        "{context}: count {count} requires at least {needed} bytes, but only {} remain",
                        self.remaining()
                    ),
                });
            }
        }
        Ok(count)
    }

    /// Reads a non-negative varint index (`optimizePositive = true`) and checks `idx < len`.
    pub(crate) fn read_index(&mut self, len: usize, context: &str) -> Result<usize, Error> {
        let raw = self.read_varint_u32(context)?;
        if raw > i32::MAX as u32 {
            return Err(Error::BinaryParse {
                message: format!("{context}: negative varint index ({})", raw as i32),
            });
        }
        let idx = raw as usize;
        if idx >= len {
            return Err(Error::BinaryParse {
                message: format!("{context}: index {idx} out of bounds (len {len})"),
            });
        }
        Ok(idx)
    }

    /// Reads a ZigZag-encoded signed varint (`optimizePositive = false`, used by event `intValue`).
    pub(crate) fn read_varint_i32_zigzag(&mut self, context: &str) -> Result<i32, Error> {
        let raw = self.read_varint_u32(context)?;
        Ok(((raw >> 1) as i32) ^ -((raw & 1) as i32))
    }

    /// Reads a signed offset encoded with `optimizePositive = true` (`readInt(true)` cast to `i32`,
    /// used by `readDrawOrder` per `SkeletonBinary.cpp:1461`).
    pub(crate) fn read_varint_i32_signed_offset(&mut self, context: &str) -> Result<i32, Error> {
        Ok(self.read_varint_u32(context)? as i32)
    }

    /// Reads a length-prefixed UTF-8 string (`0` = `None`, `1` = `Some("")`, `n` = `n - 1` bytes).
    pub(crate) fn read_string(&mut self, context: &str) -> Result<Option<String>, Error> {
        let raw_len = self.read_varint_u32(context)?;
        if raw_len == 0 {
            return Ok(None);
        }
        if raw_len > i32::MAX as u32 {
            return Err(Error::BinaryParse {
                message: format!("{context}: negative string length ({})", raw_len as i32),
            });
        }
        let byte_len = (raw_len - 1) as usize;
        if byte_len > self.remaining() {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: string length {byte_len} exceeds remaining {} bytes",
                    self.remaining()
                ),
            });
        }
        self.budget.charge_bytes(byte_len, context)?;
        let slice = &self.data[self.pos..self.pos + byte_len];
        self.pos += byte_len;
        let s = std::str::from_utf8(slice).map_err(|e| Error::BinaryParse {
            message: format!("{context}: invalid UTF-8 string: {e}"),
        })?;
        Ok(Some(s.to_owned()))
    }

    /// Reads a 1-based reference into the skeleton string table (`0` = `None`).
    pub(crate) fn read_string_ref<'s>(
        &mut self,
        strings: &'s [Arc<str>],
        context: &str,
    ) -> Result<Option<&'s str>, Error> {
        let raw = self.read_varint_u32(context)?;
        if raw == 0 {
            return Ok(None);
        }
        if raw > i32::MAX as u32 {
            return Err(Error::BinaryParse {
                message: format!("{context}: negative string ref ({})", raw as i32),
            });
        }
        let idx = (raw - 1) as usize;
        strings
            .get(idx)
            .map(Arc::as_ref)
            .ok_or_else(|| Error::BinaryParse {
                message: format!(
                    "{context}: string ref {idx} out of bounds (strings: {})",
                    strings.len()
                ),
            })
            .map(Some)
    }

    /// Reads a 1-based reference into the skeleton string table, returning a shared `Arc<str>`.
    pub(crate) fn read_string_ref_arc(
        &mut self,
        strings: &[Arc<str>],
        context: &str,
    ) -> Result<Option<Arc<str>>, Error> {
        let raw = self.read_varint_u32(context)?;
        if raw == 0 {
            return Ok(None);
        }
        if raw > i32::MAX as u32 {
            return Err(Error::BinaryParse {
                message: format!("{context}: negative string ref ({})", raw as i32),
            });
        }
        let idx = (raw - 1) as usize;
        strings
            .get(idx)
            .cloned()
            .ok_or_else(|| Error::BinaryParse {
                message: format!(
                    "{context}: string ref {idx} out of bounds (strings: {})",
                    strings.len()
                ),
            })
            .map(Some)
    }

    pub(crate) fn read_float_array(
        &mut self,
        count: usize,
        scale: f32,
        context: &str,
    ) -> Result<Vec<f32>, Error> {
        let needed = count.checked_mul(4).ok_or_else(|| Error::BinaryParse {
            message: format!("{context}: float array length overflow"),
        })?;
        if needed > self.remaining() {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: float array of {count} needs {needed} bytes, remaining {}",
                    self.remaining()
                ),
            });
        }
        self.budget.charge_elements::<f32>(count, context)?;
        let mut out = Vec::with_capacity(count);
        if scale == 1.0 {
            for _ in 0..count {
                out.push(self.read_f32_be(context)?);
            }
        } else {
            for _ in 0..count {
                out.push(self.read_f32_be(context)? * scale);
            }
        }
        Ok(out)
    }

    pub(crate) fn read_u32_varint_array(
        &mut self,
        count: usize,
        context: &str,
    ) -> Result<Vec<u32>, Error> {
        if count > self.remaining() {
            return Err(Error::BinaryParse {
                message: format!(
                    "{context}: array of {count} varints exceeds remaining {} bytes",
                    self.remaining()
                ),
            });
        }
        self.budget.charge_elements::<u32>(count, context)?;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.read_varint_u32(context)?);
        }
        Ok(out)
    }

    pub(crate) fn read_bezier(&mut self, scale: f32, context: &str) -> Result<Curve, Error> {
        let cx1 = self.read_f32_be(context)?;
        let cy1 = self.read_f32_be(context)? * scale;
        let cx2 = self.read_f32_be(context)?;
        let cy2 = self.read_f32_be(context)? * scale;
        Ok(Curve::Bezier { cx1, cy1, cx2, cy2 })
    }

    pub(crate) fn read_curve_1(&mut self, scale: f32, context: &str) -> Result<Curve, Error> {
        match self.read_u8(context)? {
            CURVE_LINEAR => Ok(Curve::Linear),
            CURVE_STEPPED => Ok(Curve::Stepped),
            CURVE_BEZIER => self.read_bezier(scale, context),
            other => Err(Error::BinaryParse {
                message: format!("{context}: invalid curve type {other}"),
            }),
        }
    }

    pub(crate) fn read_curve_n<const N: usize>(
        &mut self,
        scales: [f32; N],
        context: &str,
    ) -> Result<[Curve; N], Error> {
        match self.read_u8(context)? {
            CURVE_LINEAR => Ok([Curve::Linear; N]),
            CURVE_STEPPED => Ok([Curve::Stepped; N]),
            CURVE_BEZIER => {
                let mut out = [Curve::Linear; N];
                for i in 0..N {
                    out[i] = self.read_bezier(scales[i], context)?;
                }
                Ok(out)
            }
            other => Err(Error::BinaryParse {
                message: format!("{context}: invalid curve type {other}"),
            }),
        }
    }

    pub(crate) fn read_curve_timeline1(
        &mut self,
        frame_count: usize,
        scale: f32,
        context: &str,
    ) -> Result<Vec<FloatFrame>, Error> {
        self.budget.check_count(
            "max_frames_per_timeline",
            frame_count,
            self.budget.limits().max_frames_per_timeline,
            context,
        )?;
        self.budget
            .charge_elements::<FloatFrame>(frame_count, context)?;
        if frame_count == 0 {
            return Ok(Vec::new());
        }
        let mut frames = Vec::with_capacity(frame_count);
        let mut time = self.read_f32_be(context)?;
        let mut value = self.read_f32_be(context)? * scale;
        for frame in 0..frame_count {
            if frame + 1 == frame_count {
                frames.push(FloatFrame {
                    time,
                    value,
                    curve: Curve::Linear,
                });
                break;
            }
            let time2 = self.read_f32_be(context)?;
            let value2 = self.read_f32_be(context)? * scale;
            let curve = self.read_curve_1(scale, context)?;
            frames.push(FloatFrame { time, value, curve });
            time = time2;
            value = value2;
        }
        Ok(frames)
    }

    pub(crate) fn read_rotate_timeline(
        &mut self,
        frame_count: usize,
        context: &str,
    ) -> Result<Vec<RotateFrame>, Error> {
        self.budget.check_count(
            "max_frames_per_timeline",
            frame_count,
            self.budget.limits().max_frames_per_timeline,
            context,
        )?;
        self.budget
            .charge_elements::<RotateFrame>(frame_count, context)?;
        if frame_count == 0 {
            return Ok(Vec::new());
        }
        let mut frames = Vec::with_capacity(frame_count);
        let mut time = self.read_f32_be(context)?;
        let mut angle = self.read_f32_be(context)?;
        for frame in 0..frame_count {
            if frame + 1 == frame_count {
                frames.push(RotateFrame {
                    time,
                    angle,
                    curve: Curve::Linear,
                });
                break;
            }
            let time2 = self.read_f32_be(context)?;
            let angle2 = self.read_f32_be(context)?;
            let curve = self.read_curve_1(1.0, context)?;
            frames.push(RotateFrame { time, angle, curve });
            time = time2;
            angle = angle2;
        }
        Ok(frames)
    }

    pub(crate) fn read_curve_timeline2(
        &mut self,
        frame_count: usize,
        scale: f32,
        context: &str,
    ) -> Result<Vec<Vec2Frame>, Error> {
        self.budget.check_count(
            "max_frames_per_timeline",
            frame_count,
            self.budget.limits().max_frames_per_timeline,
            context,
        )?;
        self.budget
            .charge_elements::<Vec2Frame>(frame_count, context)?;
        if frame_count == 0 {
            return Ok(Vec::new());
        }
        let mut frames = Vec::with_capacity(frame_count);
        let mut time = self.read_f32_be(context)?;
        let mut x = self.read_f32_be(context)? * scale;
        let mut y = self.read_f32_be(context)? * scale;
        for frame in 0..frame_count {
            if frame + 1 == frame_count {
                frames.push(Vec2Frame {
                    time,
                    x,
                    y,
                    curve: [Curve::Linear; 2],
                });
                break;
            }
            let time2 = self.read_f32_be(context)?;
            let x2 = self.read_f32_be(context)? * scale;
            let y2 = self.read_f32_be(context)? * scale;
            let curve = self.read_curve_n([scale, scale], context)?;
            frames.push(Vec2Frame { time, x, y, curve });
            time = time2;
            x = x2;
            y = y2;
        }
        Ok(frames)
    }
}

#[inline]
pub(crate) fn rgba8888_to_color(raw: u32) -> [f32; 4] {
    [
        ((raw >> 24) & 0xff) as f32 / 255.0,
        ((raw >> 16) & 0xff) as f32 / 255.0,
        ((raw >> 8) & 0xff) as f32 / 255.0,
        (raw & 0xff) as f32 / 255.0,
    ]
}

#[inline]
pub(crate) fn rgb888_to_color(raw: u32) -> [f32; 3] {
    [
        ((raw >> 16) & 0xff) as f32 / 255.0,
        ((raw >> 8) & 0xff) as f32 / 255.0,
        (raw & 0xff) as f32 / 255.0,
    ]
}

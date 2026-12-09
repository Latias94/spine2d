//! Load Spine 4.3 binary `.skel` exports with [`crate::SkeletonData::from_skel_bytes`] or supply
//! a scale factor and resource budget with [`crate::SkeletonData::from_skel_bytes_with_limits`].

mod animations;
mod attachments;
mod reader;
mod skeleton;

use std::sync::Arc;

use crate::{Error, LoadLimits, SkeletonData};

impl SkeletonData {
    /// Loads a shared Spine 4.3 `.skel` skeleton at its exported scale with default [`LoadLimits`].
    /// See [`Self::from_skel_bytes_with_limits`] for the validation and error behavior.
    pub fn from_skel_bytes(bytes: &[u8]) -> Result<Arc<Self>, Error> {
        Self::from_skel_bytes_with_limits(bytes, 1.0, LoadLimits::default())
    }

    /// Loads a shared Spine 4.3 `.skel` skeleton with default [`LoadLimits`] and a spatial scale
    /// factor.
    /// The scale must be finite and positive. See [`Self::from_skel_bytes_with_limits`].
    pub fn from_skel_bytes_with_scale(bytes: &[u8], scale: f32) -> Result<Arc<Self>, Error> {
        Self::from_skel_bytes_with_limits(bytes, scale, LoadLimits::default())
    }

    /// Loads and validates a shared Spine 4.3 `.skel` skeleton under custom resource limits.
    ///
    /// `scale` multiplies spatial values such as bone translations and attachment vertices.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid scale, unsupported export version, malformed or inconsistent
    /// data, or a resource budget overrun.
    pub fn from_skel_bytes_with_limits(
        bytes: &[u8],
        scale: f32,
        limits: LoadLimits,
    ) -> Result<Arc<Self>, Error> {
        limits.check_input_bytes(bytes.len(), "binary skeleton")?;
        skeleton::load_binary_skeleton(bytes, scale, limits)
    }
}

#[cfg(test)]
pub(crate) fn decode_path_constraint_position_mode_for_test(flags: u8) -> crate::PositionMode {
    skeleton::decode_path_position_mode_from_flags(flags)
}

#[cfg(test)]
pub(crate) fn read_vertices_for_test(
    bytes: &[u8],
    weighted: bool,
    scale: f32,
) -> Result<(crate::MeshVertices, usize, usize), Error> {
    let mut input = reader::BinaryInput::new(bytes, crate::LoadLimits::default());
    let (verts, world_len) =
        attachments::read_vertices(&mut input, weighted, scale, "test vertices")?;
    Ok((verts, world_len, input.position()))
}

//! Load and encode Spine 4.3 binary `.skel` exports.
//!
//! Load skeletons with [`crate::SkeletonData::from_skel_bytes`] (or
//! [`crate::SkeletonData::from_skel_bytes_with_limits`]) and encode any validated
//! [`crate::SkeletonData`] — including assets parsed from JSON — back into compact, spec-compliant
//! Spine 4.3 `.skel` bytes with [`crate::SkeletonData::to_skel_bytes`] or
//! [`crate::SkeletonData::to_skel_bytes_with_options`].

mod animations;
mod attachments;
mod encode;
mod reader;
mod skeleton;
mod writer;

use std::sync::Arc;

use crate::{Error, LoadLimits, SkeletonData};

pub use encode::SkelEncodeOptions;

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

    /// Encodes this skeleton into a Spine 4.3 binary `.skel` byte vector using default
    /// [`SkelEncodeOptions`].
    ///
    /// Preserves the source skeleton's `nonessential` flag (`true` for JSON exports, matching the
    /// header flag for `.skel` exports) and encodes coordinates at `scale = 1.0`. Use
    /// [`Self::to_skel_bytes_with_options`] with [`SkelEncodeOptions::compact`] to strip editor
    /// metadata for smaller runtime bundles.
    ///
    /// # Errors
    ///
    /// Returns an error if [`Self::validate`] fails, the Spine version is not `4.3.*`, or the
    /// skeleton violates a Spine 4.3 `.skel` wire-format constraint (such as multiple root bones,
    /// non-planar mesh triangulation, out-of-range physics FPS, or a slider without an animation).
    pub fn to_skel_bytes(&self) -> Result<Vec<u8>, Error> {
        self.to_skel_bytes_with_options(SkelEncodeOptions::default())
    }

    /// Encodes this skeleton into a Spine 4.3 binary `.skel` byte vector using custom
    /// [`SkelEncodeOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] for an invalid `options.scale`, [`Error::Validation`] if
    /// [`Self::validate`] fails, [`Error::BinarySpineVersion`] for a non-`4.3` version string, or
    /// [`Error::BinaryEncode`] if the skeleton cannot be represented in `.skel` wire format.
    pub fn to_skel_bytes_with_options(&self, options: SkelEncodeOptions) -> Result<Vec<u8>, Error> {
        encode::encode_binary_skeleton(self, options)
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

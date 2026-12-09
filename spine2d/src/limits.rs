use crate::Error;

/// Shared resource-budget limits enforced across JSON, binary, atlas, and host loaders.
///
/// Prevents untrusted or malformed Spine assets from triggering out-of-memory aborts,
/// stack overflows, or quadratic amplification (for example via sparse deform timelines,
/// deeply chained linked meshes, or oversized sequence definitions).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LoadLimits {
    /// Maximum raw input byte length accepted by a loader (JSON text, `.skel` bytes, `.atlas` text).
    pub max_input_bytes: usize,
    /// Cumulative decoded payload byte budget across vertices, frames, strings, and tables.
    pub max_decoded_bytes: usize,
    /// Maximum bones per skeleton.
    pub max_bones: usize,
    /// Maximum slots per skeleton.
    pub max_slots: usize,
    /// Maximum skins per skeleton, including the default skin.
    pub max_skins: usize,
    /// Maximum attachment entries in a single skin across all slots.
    pub max_attachments_per_skin: usize,
    /// Maximum animations per skeleton.
    pub max_animations: usize,
    /// Maximum timelines in a single animation.
    pub max_timelines_per_animation: usize,
    /// Maximum keyframes in a single timeline.
    pub max_frames_per_timeline: usize,
    /// Maximum vertices in one attachment, counted in coordinate pairs.
    pub max_vertices_per_attachment: usize,
    /// Maximum depth while resolving a chain of linked mesh parents.
    pub max_linked_mesh_depth: usize,
    /// Maximum number of images in an attachment sequence.
    pub max_sequence_count: usize,
    /// Maximum zero-padding width for a sequence's numeric filename suffix.
    pub max_sequence_digits: usize,
    /// Maximum texture pages in one atlas.
    pub max_atlas_pages: usize,
    /// Maximum regions across all pages of one atlas.
    pub max_atlas_regions: usize,
    /// Maximum nesting depth of JSON objects and arrays.
    pub max_json_depth: usize,
}

impl Default for LoadLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 64 * 1024 * 1024,
            max_decoded_bytes: 256 * 1024 * 1024,
            max_bones: 32_768,
            max_slots: 32_768,
            max_skins: 16_384,
            max_attachments_per_skin: 65_536,
            max_animations: 16_384,
            max_timelines_per_animation: 65_536,
            max_frames_per_timeline: 1_000_000,
            max_vertices_per_attachment: 1_000_000,
            max_linked_mesh_depth: 64,
            max_sequence_count: 65_536,
            max_sequence_digits: 16,
            max_atlas_pages: 4_096,
            max_atlas_regions: 262_144,
            max_json_depth: 128,
        }
    }
}

impl LoadLimits {
    /// Validates a raw input byte slice length against [`Self::max_input_bytes`].
    pub fn check_input_bytes(&self, len: usize, context: &str) -> Result<(), Error> {
        if len > self.max_input_bytes {
            return Err(Error::LimitExceeded {
                limit: "max_input_bytes",
                actual: len,
                max: self.max_input_bytes,
                context: context.to_string(),
            });
        }
        Ok(())
    }

    pub(crate) fn check_count(
        &self,
        limit: &'static str,
        actual: usize,
        max: usize,
        context: &str,
    ) -> Result<(), Error> {
        if actual > max {
            return Err(Error::LimitExceeded {
                limit,
                actual,
                max,
                context: context.to_string(),
            });
        }
        Ok(())
    }
}

/// Tracks cumulative decoded memory while loading an asset.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoadBudget {
    limits: LoadLimits,
    used_bytes: usize,
}

impl LoadBudget {
    pub(crate) fn new(limits: LoadLimits) -> Self {
        Self {
            limits,
            used_bytes: 0,
        }
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn limits(&self) -> &LoadLimits {
        &self.limits
    }

    pub(crate) fn charge_bytes(&mut self, bytes: usize, context: &str) -> Result<(), Error> {
        let next = self.used_bytes.saturating_add(bytes);
        if next > self.limits.max_decoded_bytes {
            return Err(Error::LimitExceeded {
                limit: "max_decoded_bytes",
                actual: next,
                max: self.limits.max_decoded_bytes,
                context: context.to_string(),
            });
        }
        self.used_bytes = next;
        Ok(())
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn charge_elements<T>(&mut self, count: usize, context: &str) -> Result<(), Error> {
        let elem_size = std::mem::size_of::<T>().max(1);
        let bytes = count
            .checked_mul(elem_size)
            .ok_or_else(|| Error::LimitExceeded {
                limit: "max_decoded_bytes",
                actual: usize::MAX,
                max: self.limits.max_decoded_bytes,
                context: context.to_string(),
            })?;
        self.charge_bytes(bytes, context)
    }

    pub(crate) fn check_count(
        &self,
        limit: &'static str,
        actual: usize,
        max: usize,
        context: &str,
    ) -> Result<(), Error> {
        self.limits.check_count(limit, actual, max, context)
    }
}

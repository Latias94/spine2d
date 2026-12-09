use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

mod attachment;
mod constraint;
mod curve;
mod event;
mod skeleton;
mod skin;
mod timeline;
mod validate;

pub use attachment::*;
pub use constraint::*;
pub use curve::*;
pub use event::*;
pub use skeleton::*;
pub use skin::*;
pub use timeline::*;

static NEXT_SKELETON_DATA_ID: AtomicU64 = AtomicU64::new(1);

/// Unique runtime identity assigned to each [`SkeletonData`] instance.
///
/// Guards against accidentally applying animations or skins compiled for a previous or
/// hot-reloaded skeleton whose bone/slot/constraint indices no longer match.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct SkeletonDataId(NonZeroU64);

impl SkeletonDataId {
    pub(crate) fn next() -> Self {
        let raw = NEXT_SKELETON_DATA_ID.fetch_add(1, Ordering::Relaxed);
        Self(NonZeroU64::new(raw).expect("SkeletonDataId counter overflowed"))
    }

    /// Returns the nonzero process-local identifier for this asset.
    pub fn raw(self) -> u64 {
        self.0.get()
    }
}

/// Deterministic, per-[`SkeletonData`] allocator for local attachment, vertex, and sequence IDs.
///
/// Replaces the process-global monotonic `u32` counter so long-running editors/servers that
/// repeatedly load/reload skeletons never overflow 16-bit or 32-bit property ID spaces.
#[cfg(any(test, feature = "json", feature = "binary"))]
#[derive(Clone, Debug)]
pub(crate) struct IdAllocator {
    next_attachment_id: u32,
    #[cfg(any(feature = "json", feature = "binary"))]
    next_vertex_id: u32,
    #[cfg(any(feature = "json", feature = "binary"))]
    next_sequence_id: u32,
}

#[cfg(any(test, feature = "json", feature = "binary"))]
impl Default for IdAllocator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "json", feature = "binary"))]
impl IdAllocator {
    pub(crate) fn new() -> Self {
        Self {
            next_attachment_id: 1,
            #[cfg(any(feature = "json", feature = "binary"))]
            next_vertex_id: 1,
            #[cfg(any(feature = "json", feature = "binary"))]
            next_sequence_id: 1,
        }
    }

    pub(crate) fn next_attachment_id(&mut self) -> u32 {
        let id = self.next_attachment_id;
        self.next_attachment_id = self
            .next_attachment_id
            .checked_add(1)
            .expect("attachment ID counter overflowed");
        id
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn next_vertex_id(&mut self) -> u32 {
        let id = self.next_vertex_id;
        self.next_vertex_id = self
            .next_vertex_id
            .checked_add(1)
            .expect("vertex attachment ID counter overflowed");
        id
    }

    #[cfg(any(feature = "json", feature = "binary"))]
    pub(crate) fn next_sequence_id(&mut self) -> u32 {
        let id = self.next_sequence_id;
        self.next_sequence_id = self
            .next_sequence_id
            .checked_add(1)
            .expect("sequence ID counter overflowed");
        id
    }
}

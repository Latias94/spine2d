//! Pure Rust runtime for Spine 4.3 exported data (unofficial).
//!
//! This crate is renderer-agnostic. Rendering integrations live in separate crates
//! (e.g. `spine2d-wgpu`, `spine2d-bevy`, `spine2d-web`).

#![forbid(unsafe_code)]

mod atlas;
mod bounds;
mod error;
#[cfg(any(feature = "json", feature = "binary"))]
mod export_version;
mod geometry;
mod limits;
mod model;
mod render;
mod runtime;

#[cfg(feature = "json")]
pub mod json;

#[cfg(feature = "binary")]
pub mod binary;

pub use atlas::*;
pub use bounds::*;
pub use error::*;
pub use geometry::{SkeletonClipper, Triangulator};
pub use limits::*;
pub use model::*;
pub use render::*;
pub use runtime::*;

// Compile-time concurrency guarantee: every primary runtime and data type is `Send + Sync`.
const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SkeletonData>();
    assert_send_sync::<Skeleton>();
    assert_send_sync::<Animation>();
    assert_send_sync::<AnimationStateData>();
    assert_send_sync::<AnimationState>();
    assert_send_sync::<Atlas>();
    assert_send_sync::<SkeletonRenderer>();
    assert_send_sync::<SkeletonBounds>();
    assert_send_sync::<SkeletonPhysicsMovement>();
    assert_send_sync::<PhysicsMovementTransform>();
    assert_send_sync::<DrawList>();
};

#[cfg(test)]
mod geometry_tests;

#[cfg(test)]
mod model_lookup_tests;

#[cfg(all(test, feature = "json"))]
mod render_tests;

#[cfg(all(test, feature = "json"))]
mod json_scale_tests;

#[cfg(all(test, feature = "binary"))]
mod binary_tests;

#[cfg(all(test, any(feature = "json", feature = "binary")))]
mod version_tests;

#[cfg(all(test, feature = "json"))]
mod json_event_tests;

#[cfg(all(test, feature = "json"))]
mod json_physics_defaults_tests;

#[cfg(all(test, feature = "json"))]
mod json_transform_constraint_tests;

#[cfg(all(test, feature = "json"))]
mod json_timeline_order_tests;

#[cfg(all(test, feature = "json"))]
mod json_timeline_parity_tests;

#[cfg(all(test, feature = "json", feature = "upstream-smoke"))]
mod render_oracle_parity_tests;

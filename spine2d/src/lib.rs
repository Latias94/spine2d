//! `spine2d` 0.7.0 is an unofficial, renderer-agnostic, pure Rust runtime for Spine 4.3 exports.
//! It animates skeletons, resolves skin attachments and constraints, and produces indexed
//! triangles for your graphics backend. The crate enforces `#![forbid(unsafe_code)]`, and its
//! primary asset and runtime types are `Send + Sync`.
//!
//! An animation-to-draw-list loop can run with zero steady-state heap allocations. Keep the same
//! renderer and output buffers between frames so they can reuse capacity after warm-up.
//!
//! # Cargo features
//!
//! The default feature set is empty.
//!
//! | Feature | Adds |
//! | --- | --- |
//! | `json` | Loading Spine 4.3 `.json` skeletons with `SkeletonData::from_json_str`. |
//! | `binary` | Loading and encoding Spine 4.3 `.skel` skeletons with `SkeletonData::from_skel_bytes` and `SkeletonData::to_skel_bytes`. |
//! | `bytemuck` | `bytemuck::Pod` and `bytemuck::Zeroable` on [`Vertex`] for byte casts. |
//!
//! # Runtime workflow
//!
//! 1. Load [`SkeletonData`] and parse an [`Atlas`]. Share both across instances or threads with
//!    [`Arc`](std::sync::Arc). Skeleton loaders return `Arc<SkeletonData>` directly.
//! 2. Create a [`Skeleton`] and an [`AnimationState`] for each character. Every frame, advance the
//!    tracks and apply their pose, advance the skeleton's physics clock, then update world transforms.
//! 3. Reuse a [`SkeletonRenderer`] and [`DrawList`] to extract the posed geometry. Your backend
//!    resolves atlas page textures and submits the draw batches in order.
//!
//! ## Play an animation
//!
//! With the `json` feature enabled, a half-second tick samples the root bone halfway through a
//! one-second translation.
//!
//! ```
//! # #[cfg(feature = "json")]
//! # fn main() -> Result<(), spine2d::Error> {
//! use std::sync::Arc;
//!
//! use spine2d::{AnimationState, AnimationStateData, Physics, Skeleton, SkeletonData};
//!
//! let data = SkeletonData::from_json_str(r#"{
//!     "skeleton": {"spine": "4.3.00"},
//!     "bones": [{"name": "root"}],
//!     "animations": {"slide": {"bones": {"root": {
//!         "translate": [{"x": 0}, {"time": 1, "x": 8}]
//!     }}}}
//! }"#)?;
//! let mut skeleton = Skeleton::new(Arc::clone(&data));
//! let mut state = AnimationState::new(AnimationStateData::new(data));
//! state.set_animation(0, "slide", false)?;
//!
//! let dt = 0.5; // Seconds.
//! state.update(dt);
//! state.try_apply(&mut skeleton)?;
//! skeleton.update(dt);
//! skeleton.update_world_transform(Physics::Update);
//!
//! assert_eq!(skeleton.bones()[0].world_x(), 4.0);
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "json"))]
//! # fn main() {}
//! ```
//!
//! ## Build a draw list
//!
//! With the `json` feature enabled, a one-region atlas supplies page and UV metadata for the
//! setup pose. The runtime can produce geometry before a graphics backend loads the page image.
//!
//! ```
//! # #[cfg(feature = "json")]
//! # fn main() -> Result<(), spine2d::Error> {
//! use spine2d::{Atlas, DrawList, Physics, Skeleton, SkeletonData, SkeletonRenderer};
//!
//! let data = SkeletonData::from_json_str(r#"{
//!     "skeleton": {"spine": "4.3.00"},
//!     "bones": [{"name": "root"}],
//!     "slots": [{"name": "art", "bone": "root", "attachment": "tile"}],
//!     "skins": [{"name": "default", "attachments": {
//!         "art": {"tile": {"width": 8, "height": 8}}
//!     }}]
//! }"#)?;
//! let atlas = Atlas::parse("tiles.png\nsize: 16, 16\ntile\nbounds: 0, 0, 8, 8\n")?;
//! let mut skeleton = Skeleton::new(data);
//! skeleton.update_world_transform(Physics::Pose);
//!
//! let mut renderer = SkeletonRenderer::new();
//! let mut draws = DrawList::new();
//! renderer.render(&skeleton, Some(&atlas), &mut draws);
//!
//! assert_eq!(draws.vertices.len(), 4);
//! assert_eq!(draws.indices.len(), 6);
//! assert_eq!(draws.draws[0].page_index, Some(0));
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "json"))]
//! # fn main() {}
//! ```
//!
//! Run the full example with `cargo run -p spine2d --example quickstart --features json`.
//! See [Host Integration Best Practices](https://github.com/Latias94/spine2d/blob/main/docs/host-integration.md)
//! for command-phase events, physics movement, hot reload, and the GPU rendering contract.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod atlas;
mod bounds;
#[cfg(any(feature = "json", feature = "binary"))]
mod codec;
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

#[cfg(feature = "binary")]
pub use binary::SkelEncodeOptions;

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

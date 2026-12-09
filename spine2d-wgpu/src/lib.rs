//! Render [`spine2d`] draw lists in a wgpu 31 render pass.
//!
//! # Frame lifecycle
//!
//! 1. Call [`SpineRenderer::begin_frame`] after submitting the previous frame.
//! 2. Set the shared camera with [`SpineRenderer::update_globals_ortho_centered`]
//!    or [`SpineRenderer::update_globals_matrix`].
//! 3. Pose the skeleton and build a [`spine2d::DrawList`] with [`spine2d::SkeletonRenderer`].
//!    Call [`SpineRenderer::prepare`] for each list you want to draw this frame.
//! 4. Call [`SpineRenderer::render`] in your render pass for each prepared list,
//!    then submit the encoder before reusing the frame storage.
//!
//! # Atlas textures and blending
//!
//! Upload each atlas page with [`SpineRenderer::create_atlas_page_bind_group`] and register
//! the binding in an [`AtlasTextureMap`] by atlas ID and page index. Use
//! [`AtlasTextureMap::insert_path`] for draws identified only by texture path, or implement
//! [`SpineTextureProvider`] to look up bindings in your own texture cache.
//!
//! Upload Spine PNG bytes as `Rgba8Unorm` and keep the export's straight or premultiplied
//! alpha (PMA) encoding. [`spine2d::Draw::premultiplied_alpha`] selects the matching pipeline
//! for each draw. The core renderer supplies light and dark vertex tints in the matching
//! encoding, premultiplying their RGB by the light tint's alpha for PMA pages. The shader
//! applies both tints and supports normal, additive, multiply, and screen blending. With an
//! sRGB attachment, it converts the tinted color to linear light before blending. Other
//! attachments blend in the texture and tint color space.
//!
//! # Render targets
//!
//! Match [`SpineRendererOptions`] to the pass's color format and sample count. For MSAA, set
//! the sample count to that of the multisampled attachment and configure the resolve target
//! in your pass. To depth-test Spine against other geometry, provide a matching depth format
//! and select a depth comparison. Spine's depth writes are disabled.
//!
//! Choose the target format and keep the single-sample defaults for a color-only pass.
//!
//! ```
//! use spine2d_wgpu::{SpineRendererOptions, wgpu};
//!
//! let options = SpineRendererOptions {
//!     target_format: wgpu::TextureFormat::Bgra8UnormSrgb,
//!     ..Default::default()
//! };
//! assert_eq!(options.sample_count, 1);
//! assert_eq!(options.depth_format, None);
//! ```
//!
//! # Cargo features
//!
//! All features are opt-in. `json` enables the Spine JSON loader, `binary` enables the
//! `.skel` loader, and `webgl` enables wgpu's WebGL2 backend for browser builds.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

/// The wgpu API used by this renderer.
pub use wgpu;

mod renderer;
mod textures;

pub use renderer::{PrepareError, PreparedDraw, SpineRenderer, SpineRendererOptions};
pub use textures::{
    AtlasTextureMap, SpineTextureProvider, create_sampler_for_atlas_page, create_texture_bind_group,
};

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/common/device.rs"]
mod test_device;

//! wgpu renderer integration for [`spine2d`].

#![forbid(unsafe_code)]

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

//! wgpu renderer integration for [`spine2d`].

#![forbid(unsafe_code)]

pub use wgpu;

mod renderer;
mod textures;

pub use renderer::{PreparedDraw, SpineRenderer, SpineRendererOptions};
pub use textures::{
    AtlasTextureMap, SpineTextureProvider, create_sampler_for_atlas_page, create_texture_bind_group,
};

use std::collections::HashMap;

use spine2d::{AtlasFilter, AtlasId, AtlasPage, AtlasWrap, Draw};
use wgpu::util::DeviceExt;

use crate::SpineRenderer;

pub trait SpineTextureProvider {
    fn bind_group_for(&self, draw: &Draw) -> Option<&wgpu::BindGroup>;
}

/// Texture bindings indexed by atlas identity and page. Unindexed draws can use named bindings.
#[derive(Default)]
pub struct AtlasTextureMap {
    pages: HashMap<(AtlasId, usize), wgpu::BindGroup>,
    paths: HashMap<String, wgpu::BindGroup>,
}

impl AtlasTextureMap {
    pub fn insert(
        &mut self,
        atlas: AtlasId,
        page: usize,
        binding: wgpu::BindGroup,
    ) -> Option<wgpu::BindGroup> {
        self.pages.insert((atlas, page), binding)
    }

    pub fn insert_path(
        &mut self,
        path: impl Into<String>,
        binding: wgpu::BindGroup,
    ) -> Option<wgpu::BindGroup> {
        self.paths.insert(path.into(), binding)
    }
}

impl SpineTextureProvider for AtlasTextureMap {
    fn bind_group_for(&self, draw: &Draw) -> Option<&wgpu::BindGroup> {
        match draw.atlas_id.zip(draw.page_index) {
            Some(key) => self.pages.get(&key),
            None => self.paths.get(draw.texture_path.as_ref()),
        }
    }
}

impl SpineRenderer {
    /// Creates an atlas binding from packed RGBA8 pixels in the export's original alpha encoding.
    /// Returns `None` if the page dimensions or pixel length are invalid for this device.
    pub fn create_atlas_page_bind_group(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        page: &AtlasPage,
        pixels: &[u8],
    ) -> Option<wgpu::BindGroup> {
        let max_size = device.limits().max_texture_dimension_2d;
        if page.width == 0 || page.height == 0 || page.width > max_size || page.height > max_size {
            return None;
        }
        let pixel_count = u64::from(page.width) * u64::from(page.height);
        if pixel_count.checked_mul(4) != Some(pixels.len() as u64) {
            return None;
        }
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(&page.texture_path),
                size: wgpu::Extent3d {
                    width: page.width,
                    height: page.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            pixels,
        );
        Some(create_texture_bind_group(
            device,
            self.texture_bind_group_layout(),
            &texture.create_view(&Default::default()),
            &create_sampler_for_atlas_page(device, page),
        ))
    }
}

pub fn create_texture_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("spine2d texture bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

pub fn create_sampler_for_atlas_page(device: &wgpu::Device, page: &AtlasPage) -> wgpu::Sampler {
    use wgpu::{FilterMode as Filter, MipmapFilterMode as Mipmap};

    let (min_filter, mipmap_filter) = match page.min_filter {
        AtlasFilter::Unknown | AtlasFilter::Nearest | AtlasFilter::MipMapNearestNearest => {
            (Filter::Nearest, Mipmap::Nearest)
        }
        AtlasFilter::Linear | AtlasFilter::MipMapLinearNearest => (Filter::Linear, Mipmap::Nearest),
        AtlasFilter::MipMapNearestLinear => (Filter::Nearest, Mipmap::Linear),
        AtlasFilter::MipMap | AtlasFilter::MipMapLinearLinear => (Filter::Linear, Mipmap::Linear),
    };
    let mag_filter = match page.mag_filter {
        AtlasFilter::Unknown
        | AtlasFilter::Nearest
        | AtlasFilter::MipMapNearestNearest
        | AtlasFilter::MipMapLinearNearest => Filter::Nearest,
        _ => Filter::Linear,
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("spine2d atlas sampler"),
        mag_filter,
        min_filter,
        mipmap_filter,
        address_mode_u: address_mode(page.wrap_u),
        address_mode_v: address_mode(page.wrap_v),
        ..Default::default()
    })
}

fn address_mode(wrap: AtlasWrap) -> wgpu::AddressMode {
    match wrap {
        AtlasWrap::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        AtlasWrap::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
        AtlasWrap::Repeat => wgpu::AddressMode::Repeat,
    }
}

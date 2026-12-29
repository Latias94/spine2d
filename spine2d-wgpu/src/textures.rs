use std::collections::HashMap;

use spine2d::{AtlasFilter, AtlasId, AtlasPage, AtlasWrap, Draw};
use wgpu::util::DeviceExt;

use crate::SpineRenderer;

/// Supplies atlas page bindings when [`SpineRenderer::render`] records a draw.
pub trait SpineTextureProvider {
    /// Returns the binding for this draw, or `None` to skip the draw.
    ///
    /// The binding must match [`SpineRenderer::texture_bind_group_layout`].
    fn bind_group_for(&self, draw: &Draw) -> Option<&wgpu::BindGroup>;
}

/// Texture bindings keyed by atlas ID and page index.
///
/// Draws without a complete atlas and page key use their texture path.
#[derive(Default)]
pub struct AtlasTextureMap {
    pages: HashMap<(AtlasId, usize), wgpu::BindGroup>,
    paths: HashMap<String, wgpu::BindGroup>,
}

impl AtlasTextureMap {
    /// Registers a binding for a zero-based atlas page index and returns any previous binding.
    pub fn insert(
        &mut self,
        atlas: AtlasId,
        page: usize,
        binding: wgpu::BindGroup,
    ) -> Option<wgpu::BindGroup> {
        self.pages.insert((atlas, page), binding)
    }

    /// Registers a path binding for draws without an atlas and page key.
    /// Returns any previous binding for the path.
    pub fn insert_path(
        &mut self,
        path: impl Into<String>,
        binding: wgpu::BindGroup,
    ) -> Option<wgpu::BindGroup> {
        self.paths.insert(path.into(), binding)
    }

    /// Drops all page bindings belonging to this atlas and returns the number removed.
    /// Bindings registered by path are unaffected.
    pub fn remove_atlas(&mut self, atlas_id: AtlasId) -> usize {
        let before = self.pages.len();
        self.pages.retain(|&(atlas, _), _| atlas != atlas_id);
        before - self.pages.len()
    }

    /// Removes a binding registered by path, without affecting indexed atlas pages.
    pub fn remove_path(&mut self, path: &str) -> Option<wgpu::BindGroup> {
        self.paths.remove(path)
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
    /// This upload creates only the base mip level. To use mipmaps, bind an external mip chain
    /// with [`create_texture_bind_group`] and [`create_sampler_for_atlas_page`].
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

/// Binds a filterable 2D texture view and sampler using the renderer's texture layout.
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

/// Creates a sampler from the atlas page's filtering, mipmap, and wrapping settings.
pub fn create_sampler_for_atlas_page(device: &wgpu::Device, page: &AtlasPage) -> wgpu::Sampler {
    let (min_filter, mipmap_filter) = filters(page.min_filter);
    let (mag_filter, _) = filters(page.mag_filter);
    let lod_max_clamp = match page.min_filter {
        AtlasFilter::Unknown | AtlasFilter::Nearest | AtlasFilter::Linear => 0.0,
        _ => wgpu::SamplerDescriptor::default().lod_max_clamp,
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("spine2d atlas sampler"),
        mag_filter,
        min_filter,
        mipmap_filter,
        lod_max_clamp,
        address_mode_u: address_mode(page.wrap_u),
        address_mode_v: address_mode(page.wrap_v),
        ..Default::default()
    })
}

fn filters(filter: AtlasFilter) -> (wgpu::FilterMode, wgpu::MipmapFilterMode) {
    use wgpu::{FilterMode as Filter, MipmapFilterMode as Mipmap};

    match filter {
        AtlasFilter::Unknown | AtlasFilter::Nearest | AtlasFilter::MipMapNearestNearest => {
            (Filter::Nearest, Mipmap::Nearest)
        }
        AtlasFilter::Linear | AtlasFilter::MipMapLinearNearest => (Filter::Linear, Mipmap::Nearest),
        AtlasFilter::MipMapNearestLinear => (Filter::Nearest, Mipmap::Linear),
        AtlasFilter::MipMap | AtlasFilter::MipMapLinearLinear => (Filter::Linear, Mipmap::Linear),
    }
}

fn address_mode(wrap: AtlasWrap) -> wgpu::AddressMode {
    match wrap {
        AtlasWrap::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        AtlasWrap::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
        AtlasWrap::Repeat => wgpu::AddressMode::Repeat,
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use spine2d::Atlas;

    use super::*;

    #[test]
    fn magnification_uses_the_texel_filter_independently_of_mipmap_interpolation() {
        use wgpu::FilterMode::{Linear, Nearest};
        for (filter, expected) in [
            (AtlasFilter::Unknown, Nearest),
            (AtlasFilter::Nearest, Nearest),
            (AtlasFilter::Linear, Linear),
            (AtlasFilter::MipMap, Linear),
            (AtlasFilter::MipMapNearestNearest, Nearest),
            (AtlasFilter::MipMapNearestLinear, Nearest),
            (AtlasFilter::MipMapLinearNearest, Linear),
            (AtlasFilter::MipMapLinearLinear, Linear),
        ] {
            assert_eq!(filters(filter).0, expected, "{filter:?}");
        }
    }

    #[test]
    fn removing_an_atlas_preserves_other_atlases_and_path_bindings() {
        let Some((device, queue)) = crate::test_device::request_device(wgpu::Limits::default())
        else {
            return;
        };
        let atlas = Atlas::parse("page.png\nsize: 1,1\n\nother.png\nsize: 1,1\n").unwrap();
        let other = Atlas::parse("page.png\nsize: 1,1\n").unwrap();
        let renderer = SpineRenderer::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let binding = renderer
            .create_atlas_page_bind_group(&device, &queue, &atlas.pages()[0], &[255; 4])
            .unwrap();
        let mut textures = AtlasTextureMap::default();
        textures.insert(atlas.id(), 0, binding.clone());
        textures.insert(atlas.id(), 1, binding.clone());
        textures.insert(other.id(), 0, binding.clone());
        textures.insert_path("page.png", binding.clone());

        assert_eq!(textures.remove_atlas(atlas.id()), 2);
        assert_eq!(textures.remove_atlas(atlas.id()), 0);
        assert_eq!(textures.pages.len(), 1);
        assert_eq!(textures.pages.get(&(other.id(), 0)), Some(&binding));
        assert_eq!(textures.remove_path("page.png"), Some(binding));
        assert_eq!(textures.pages.len(), 1);
    }
}

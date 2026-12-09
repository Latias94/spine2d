use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

use bevy::{
    asset::{AssetEvent, AssetId, StrongHandle, uuid_handle},
    ecs::system::{SystemParamItem, lifetimeless::SRes},
    mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef},
    prelude::*,
    render::{
        render_asset::RenderAssets,
        render_resource::{
            AddressMode, AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout,
            BindGroupLayoutEntries, BindGroupLayoutEntry, BlendComponent, BlendFactor,
            BlendOperation, BlendState, BufferInitDescriptor, BufferUsages, FilterMode,
            MipmapFilterMode, RenderPipelineDescriptor, SamplerBindingType, SamplerDescriptor,
            ShaderStages, SpecializedMeshPipelineError, TextureSampleType, TextureViewDimension,
            UnpreparedBindingResource, VertexFormat,
            binding_types::{sampler, texture_2d, uniform_buffer},
        },
        renderer::RenderDevice,
        texture::GpuImage,
    },
    shader::{ShaderDefVal, ShaderRef},
    sprite_render::{AlphaMode2d, Material2d, Material2dKey, Material2dPipeline, Material2dPlugin},
};
use spine2d::{AtlasFilter, AtlasPage, AtlasWrap, BlendMode};

const SPINE_SHADER_HANDLE: Handle<Shader> = uuid_handle!("a1b2c3d4-e5f6-7890-abcd-ef1234567890");

/// Vertex attribute carrying Spine's second tint, including its PMA convention in the alpha channel.
pub const DARK_COLOR_ATTRIBUTE: MeshVertexAttribute =
    MeshVertexAttribute::new("Vertex_DarkColor", 10, VertexFormat::Float32x4);

/// Atlas sampling state. The same image may be shared by pages with different samplers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpineSamplerKey {
    pub min_filter: AtlasFilter,
    pub mag_filter: AtlasFilter,
    pub wrap_u: AtlasWrap,
    pub wrap_v: AtlasWrap,
}

impl From<&AtlasPage> for SpineSamplerKey {
    fn from(page: &AtlasPage) -> Self {
        Self {
            min_filter: page.min_filter,
            mag_filter: page.mag_filter,
            wrap_u: page.wrap_u,
            wrap_v: page.wrap_v,
        }
    }
}

impl SpineSamplerKey {
    pub fn descriptor(&self) -> SamplerDescriptor<'static> {
        let (min_filter, mipmap_filter) = atlas_filter(self.min_filter);
        SamplerDescriptor {
            label: Some("spine atlas sampler"),
            address_mode_u: atlas_wrap(self.wrap_u),
            address_mode_v: atlas_wrap(self.wrap_v),
            mag_filter: atlas_filter(self.mag_filter).0,
            min_filter,
            mipmap_filter,
            ..default()
        }
    }
}

fn atlas_filter(filter: AtlasFilter) -> (FilterMode, MipmapFilterMode) {
    use AtlasFilter::*;
    match filter {
        Unknown | Nearest | MipMapNearestNearest => {
            (FilterMode::Nearest, MipmapFilterMode::Nearest)
        }
        Linear | MipMapLinearNearest => (FilterMode::Linear, MipmapFilterMode::Nearest),
        MipMapNearestLinear => (FilterMode::Nearest, MipmapFilterMode::Linear),
        MipMap | MipMapLinearLinear => (FilterMode::Linear, MipmapFilterMode::Linear),
    }
}

fn atlas_wrap(wrap: AtlasWrap) -> AddressMode {
    match wrap {
        AtlasWrap::ClampToEdge => AddressMode::ClampToEdge,
        AtlasWrap::MirroredRepeat => AddressMode::MirrorRepeat,
        AtlasWrap::Repeat => AddressMode::Repeat,
    }
}

/// Pipeline specialization key, shared across all textures and sampler configurations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpineMaterialKey {
    pub blend: BlendMode,
    pub premultiplied_alpha: bool,
}

impl SpineMaterialKey {
    /// Multiply and screen require alpha-weighted source RGB even for straight textures.
    fn output_pma(self) -> bool {
        self.premultiplied_alpha || matches!(self.blend, BlendMode::Multiply | BlendMode::Screen)
    }

    pub fn blend_state(self) -> BlendState {
        let source = if self.output_pma() {
            BlendFactor::One
        } else {
            BlendFactor::SrcAlpha
        };
        let (src_factor, dst_factor) = match self.blend {
            BlendMode::Normal => (source, BlendFactor::OneMinusSrcAlpha),
            BlendMode::Additive => (source, BlendFactor::One),
            BlendMode::Multiply => (BlendFactor::Dst, BlendFactor::OneMinusSrcAlpha),
            BlendMode::Screen => (BlendFactor::One, BlendFactor::OneMinusSrc),
        };
        BlendState {
            color: BlendComponent {
                src_factor,
                dst_factor,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: if self.blend == BlendMode::Additive {
                    BlendFactor::One
                } else {
                    BlendFactor::OneMinusSrcAlpha
                },
                operation: BlendOperation::Add,
            },
        }
    }
}

/// Single material for all Spine atlas pages and blend modes.
#[derive(Asset, TypePath, Debug, Clone)]
pub struct SpineMaterial {
    #[dependency]
    pub texture: Handle<Image>,
    pub sampler: SpineSamplerKey,
    pub key: SpineMaterialKey,
}

// A custom bind group lets atlas pages share the same GPU texture while owning different
// samplers. Changing Image::sampler would change the sampler for every user of that image.
impl AsBindGroup for SpineMaterial {
    type Data = SpineMaterialKey;
    type Param = SRes<RenderAssets<GpuImage>>;

    fn label() -> &'static str {
        "spine material"
    }

    fn bind_group_data(&self) -> Self::Data {
        self.key
    }

    fn build_bind_group(
        &self,
        _layout: &BindGroupLayout,
        render_device: &RenderDevice,
        images: &mut SystemParamItem<'_, '_, Self::Param>,
        _force_no_bindless: bool,
        output: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        let image = images
            .get(&self.texture)
            .ok_or(AsBindGroupError::RetryNextUpdate)?;
        let sampler = render_device.create_sampler(&self.sampler.descriptor());
        let encoding = u32::from(image.view_format().is_srgb());
        let buffer = render_device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("spine image encoding"),
            contents: &encoding.to_le_bytes(),
            usage: BufferUsages::UNIFORM,
        });
        output.push((
            0,
            UnpreparedBindingResource::TextureView(
                TextureViewDimension::D2,
                image.texture_view.clone(),
            ),
        ));
        output.push((
            1,
            UnpreparedBindingResource::Sampler(SamplerBindingType::Filtering, sampler),
        ));
        output.push((2, UnpreparedBindingResource::Buffer(buffer)));
        Ok(())
    }

    fn bind_group_layout_entries(_: &RenderDevice, _: bool) -> Vec<BindGroupLayoutEntry> {
        BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<u32>(false),
            ),
        )
        .to_vec()
    }
}

impl Material2d for SpineMaterial {
    fn vertex_shader() -> ShaderRef {
        SPINE_SHADER_HANDLE.into()
    }

    fn fragment_shader() -> ShaderRef {
        SPINE_SHADER_HANDLE.into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }

    fn specialize(
        _pipeline: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        key: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let vertex_attributes = [
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(4),
            DARK_COLOR_ATTRIBUTE.at_shader_location(10),
        ];
        descriptor.vertex.buffers = vec![layout.0.get_layout(&vertex_attributes)?];
        if let Some(fragment) = &mut descriptor.fragment {
            let material_key = key.bind_group_data;
            fragment.shader_defs.push(ShaderDefVal::Bool(
                "SPINE_PMA".into(),
                material_key.premultiplied_alpha,
            ));
            fragment.shader_defs.push(ShaderDefVal::Bool(
                "SPINE_OUTPUT_PMA".into(),
                material_key.output_pma(),
            ));
            if let Some(Some(target)) = fragment.targets.first_mut() {
                target.blend = Some(material_key.blend_state());
            }
        }
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Cache keys contain asset IDs, and values hold weak references to the material handle.
/// Only the visible mesh children own strong material handles, so unused textures can unload.
#[derive(Resource, Default)]
pub(crate) struct SpineMaterialCache {
    materials: HashMap<(AssetId<Image>, SpineSamplerKey, SpineMaterialKey), Weak<StrongHandle>>,
}

impl SpineMaterialCache {
    pub(crate) fn material(
        &mut self,
        materials: &mut Assets<SpineMaterial>,
        texture: &Handle<Image>,
        sampler: SpineSamplerKey,
        key: SpineMaterialKey,
    ) -> Handle<SpineMaterial> {
        let cache_key = (texture.id(), sampler, key);
        if let Some(strong) = self.materials.get(&cache_key).and_then(Weak::upgrade) {
            let handle = Handle::Strong(strong);
            if materials.contains(&handle) {
                return handle;
            }
        }
        let handle = materials.add(SpineMaterial {
            texture: texture.clone(),
            sampler,
            key,
        });
        if let Handle::Strong(strong) = &handle {
            self.materials.insert(cache_key, Arc::downgrade(strong));
        }
        handle
    }

    pub(crate) fn prune(&mut self) {
        self.materials
            .retain(|_, handle| handle.strong_count() != 0);
    }

    pub(crate) fn invalidate_images(&mut self, events: impl Iterator<Item = AssetEvent<Image>>) {
        for event in events {
            if let AssetEvent::Modified { id } | AssetEvent::Removed { id } = event {
                // A modified image can have a new GPU texture view or encoding.
                self.materials.retain(|(image, _, _), _| *image != id);
            }
        }
    }
}

pub(crate) struct SpineMaterialPlugin;

impl Plugin for SpineMaterialPlugin {
    fn build(&self, app: &mut App) {
        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>() {
            shaders
                .insert(
                    SPINE_SHADER_HANDLE.id(),
                    Shader::from_wesl(
                        include_str!("spine.wesl"),
                        "embedded://spine2d_bevy/spine.wesl",
                    ),
                )
                .expect("fixed Spine shader UUID");
        }
        app.add_plugins(Material2dPlugin::<SpineMaterial>::default())
            .init_resource::<SpineMaterialCache>();
    }
}

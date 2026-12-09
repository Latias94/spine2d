use std::fmt;
use std::mem::{offset_of, size_of};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use spine2d::{BlendMode, Draw, DrawList, Vertex};
use wgpu::util::DeviceExt;

use crate::SpineTextureProvider;

/// Attachment formats, multisampling, and depth testing for a [`SpineRenderer`].
#[derive(Clone, Copy, Debug)]
pub struct SpineRendererOptions {
    /// Color attachment format used by the render pass.
    pub target_format: wgpu::TextureFormat,
    /// Sample count of the render attachments, including the depth attachment if present.
    pub sample_count: u32,
    /// Format of the depth attachment. Use `None` for a pass without depth.
    pub depth_format: Option<wgpu::TextureFormat>,
    /// Depth test for Spine geometry when a depth attachment is present. Depth writes are disabled.
    pub depth_compare: wgpu::CompareFunction,
}

impl Default for SpineRendererOptions {
    fn default() -> Self {
        Self {
            target_format: wgpu::TextureFormat::Rgba8Unorm,
            sample_count: 1,
            depth_format: None,
            depth_compare: wgpu::CompareFunction::LessEqual,
        }
    }
}

/// A draw list's geometry cannot fit in a single device buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrepareError {
    /// The draw list's vertices exceed the device's buffer size limit.
    VertexBufferTooLarge {
        /// Required vertex buffer size in bytes.
        bytes: u64,
        /// Maximum buffer size in bytes supported by the device.
        max_buffer_size: u64,
    },
    /// The draw list's indices exceed the device's buffer size limit.
    IndexBufferTooLarge {
        /// Required index buffer size in bytes.
        bytes: u64,
        /// Maximum buffer size in bytes supported by the device.
        max_buffer_size: u64,
    },
}

impl fmt::Display for PrepareError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, bytes, limit) = match *self {
            Self::VertexBufferTooLarge {
                bytes,
                max_buffer_size,
            } => ("vertex", bytes, max_buffer_size),
            Self::IndexBufferTooLarge {
                bytes,
                max_buffer_size,
            } => ("index", bytes, max_buffer_size),
        };
        write!(
            formatter,
            "Draw list {kind} data requires {bytes} bytes, exceeding the device buffer limit of {limit} bytes"
        )
    }
}

impl std::error::Error for PrepareError {}

/// Geometry and draw ranges prepared for the current frame of a [`SpineRenderer`].
///
/// Submit all passes using this data before starting the next frame.
#[must_use]
pub struct PreparedDraw {
    frame: u64,
    vertices: Upload,
    indices: Upload,
    draws: Range<usize>,
}

/// Uploads Spine draw lists and records GPU draws using the atlas pages' alpha encoding.
///
/// Reuse the renderer across frames and call [`Self::begin_frame`] before preparing new lists.
pub struct SpineRenderer {
    pipelines: Pipelines,
    pipelines_pma: Pipelines,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    vertices: UploadBuffer,
    indices: UploadBuffer,
    draws: Vec<Draw>,
    frame: u64,
}

struct Pipelines {
    normal: wgpu::RenderPipeline,
    additive: wgpu::RenderPipeline,
    multiply: wgpu::RenderPipeline,
    screen: wgpu::RenderPipeline,
}

impl Pipelines {
    fn by_blend(&self, blend: BlendMode) -> &wgpu::RenderPipeline {
        match blend {
            BlendMode::Normal => &self.normal,
            BlendMode::Additive => &self.additive,
            BlendMode::Multiply => &self.multiply,
            BlendMode::Screen => &self.screen,
        }
    }
}

impl SpineRenderer {
    /// Creates a renderer for a single-sample color attachment without depth testing.
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        Self::with_options(
            device,
            SpineRendererOptions {
                target_format,
                ..Default::default()
            },
        )
    }

    /// Creates pipelines for the attachment formats and sample count in `options`.
    pub fn with_options(device: &wgpu::Device, options: SpineRendererOptions) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("spine2d shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("spine.wgsl").into()),
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("spine2d globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("spine2d texture layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("spine2d pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_bind_group_layout)],
            immediate_size: 0,
        });
        let pipelines = create_pipelines(device, &layout, &shader, options, false);
        let pipelines_pma = create_pipelines(device, &layout, &shader, options, true);
        let identity: [[f32; 4]; 4] = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let globals_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("spine2d globals"),
            contents: bytemuck::bytes_of(&identity),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("spine2d globals bind group"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });
        Self {
            pipelines,
            pipelines_pma,
            globals_buffer,
            globals_bind_group,
            texture_bind_group_layout,
            vertices: UploadBuffer::new(
                device,
                "spine2d vertices",
                wgpu::BufferUsages::VERTEX,
                1024 * size_of::<Vertex>() as u64,
            ),
            indices: UploadBuffer::new(
                device,
                "spine2d indices",
                wgpu::BufferUsages::INDEX,
                2048 * size_of::<u32>() as u64,
            ),
            draws: Vec::new(),
            frame: next_frame(),
        }
    }

    /// Returns the texture and sampler layout for [`crate::create_texture_bind_group`].
    pub fn texture_bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.texture_bind_group_layout
    }

    /// Centers an orthographic camera at the origin with positive Y up.
    ///
    /// `width` and `height` are world-space spans, each clamped to at least `1.0`.
    pub fn update_globals_ortho_centered(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        self.update_globals_matrix(
            queue,
            [
                [2.0 / width.max(1.0), 0.0, 0.0, 0.0],
                [0.0, 2.0 / height.max(1.0), 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        );
    }

    /// Uploads a column-major transform from world space to wgpu clip space.
    ///
    /// All draws from this renderer in the same submission share the camera uniform.
    pub fn update_globals_matrix(&self, queue: &wgpu::Queue, clip_from_world: [[f32; 4]; 4]) {
        queue.write_buffer(
            &self.globals_buffer,
            0,
            bytemuck::bytes_of(&clip_from_world),
        );
    }

    /// Reuses upload storage after submission and invalidates earlier [`PreparedDraw`] handles.
    pub fn begin_frame(&mut self) {
        self.vertices.cursor = 0;
        self.indices.cursor = 0;
        self.draws.clear();
        self.frame = next_frame();
    }

    /// Appends a draw list to the frame. The caller can reuse the CPU draw list immediately.
    /// If either upload exceeds the device's buffer size limit, the frame is left unchanged.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        draw_list: &DrawList,
    ) -> Result<PreparedDraw, PrepareError> {
        let vertices = bytemuck::cast_slice(&draw_list.vertices);
        let indices = bytemuck::cast_slice(&draw_list.indices);
        let max_buffer_size = device.limits().max_buffer_size;
        let vertex_bytes = vertices.len() as u64;
        let index_bytes = indices.len() as u64;
        if vertex_bytes > max_buffer_size {
            return Err(PrepareError::VertexBufferTooLarge {
                bytes: vertex_bytes,
                max_buffer_size,
            });
        }
        if index_bytes > max_buffer_size {
            return Err(PrepareError::IndexBufferTooLarge {
                bytes: index_bytes,
                max_buffer_size,
            });
        }
        let vertices = self
            .vertices
            .write(device, queue, vertices, max_buffer_size);
        let indices = self.indices.write(device, queue, indices, max_buffer_size);
        let start = self.draws.len();
        self.draws.extend_from_slice(&draw_list.draws);
        Ok(PreparedDraw {
            frame: self.frame,
            vertices,
            indices,
            draws: start..self.draws.len(),
        })
    }

    /// Encodes prepared geometry in draw order and returns the number of draw calls recorded.
    ///
    /// Uses geometry prepared by this renderer in the current frame. Skips draws with
    /// unavailable texture bindings.
    pub fn render(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedDraw,
        textures: &dyn SpineTextureProvider,
    ) -> usize {
        if prepared.frame != self.frame
            || prepared.vertices.range.is_empty()
            || prepared.indices.range.is_empty()
        {
            return 0;
        }

        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        pass.set_vertex_buffer(
            0,
            prepared
                .vertices
                .buffer
                .slice(prepared.vertices.range.clone()),
        );
        pass.set_index_buffer(
            prepared
                .indices
                .buffer
                .slice(prepared.indices.range.clone()),
            wgpu::IndexFormat::Uint32,
        );
        let index_count =
            (prepared.indices.range.end - prepared.indices.range.start) / size_of::<u32>() as u64;
        let mut recorded = 0;
        for draw in &self.draws[prepared.draws.clone()] {
            let Some(end) = draw
                .first_index
                .checked_add(draw.index_count)
                .and_then(|end| u32::try_from(end).ok())
            else {
                continue;
            };
            if u64::from(end) > index_count || draw.index_count == 0 {
                continue;
            }
            let Some(bind_group) = textures.bind_group_for(draw) else {
                continue;
            };
            let pipelines = if draw.premultiplied_alpha {
                &self.pipelines_pma
            } else {
                &self.pipelines
            };
            pass.set_pipeline(pipelines.by_blend(draw.blend));
            pass.set_bind_group(1, bind_group, &[]);
            pass.draw_indexed(draw.first_index as u32..end, 0, 0..1);
            recorded += 1;
        }
        recorded
    }
}

fn next_frame() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct Upload {
    buffer: wgpu::Buffer,
    range: Range<u64>,
}

struct UploadBuffer {
    buffer: wgpu::Buffer,
    cursor: u64,
    label: &'static str,
    usage: wgpu::BufferUsages,
}

impl UploadBuffer {
    fn new(
        device: &wgpu::Device,
        label: &'static str,
        usage: wgpu::BufferUsages,
        size: u64,
    ) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        Self {
            buffer: Self::allocate(
                device,
                label,
                usage,
                size.min(device.limits().max_buffer_size),
            ),
            cursor: 0,
            label,
            usage,
        }
    }

    fn allocate(
        device: &wgpu::Device,
        label: &str,
        usage: wgpu::BufferUsages,
        size: u64,
    ) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    }

    fn write(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
        max_buffer_size: u64,
    ) -> Upload {
        let len = bytes.len() as u64;
        if len > self.buffer.size() - self.cursor {
            let size = self
                .cursor
                .saturating_add(len)
                .max(self.buffer.size().saturating_mul(2))
                .min(max_buffer_size);
            // Prepared draws own handles to earlier allocations, so growing needs no GPU copy.
            self.buffer = Self::allocate(device, self.label, self.usage, size);
            self.cursor = 0;
        }
        let start = self.cursor;
        self.cursor += len;
        if len != 0 {
            queue.write_buffer(&self.buffer, start, bytes);
        }
        Upload {
            buffer: self.buffer.clone(),
            range: start..self.cursor,
        }
    }
}

fn create_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    options: SpineRendererOptions,
    pma: bool,
) -> Pipelines {
    let create = |blend| create_pipeline(device, layout, shader, options, blend, pma);
    Pipelines {
        normal: create(BlendMode::Normal),
        additive: create(BlendMode::Additive),
        multiply: create(BlendMode::Multiply),
        screen: create(BlendMode::Screen),
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    options: SpineRendererOptions,
    blend: BlendMode,
    pma: bool,
) -> wgpu::RenderPipeline {
    let label = format!("spine2d {blend:?} (PMA {pma})");
    let vertex_layout = wgpu::VertexBufferLayout {
        array_stride: size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(Vertex, position) as u64,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: offset_of!(Vertex, uv) as u64,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: offset_of!(Vertex, color) as u64,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: offset_of!(Vertex, dark_color) as u64,
                shader_location: 3,
            },
        ],
    };
    let depth_stencil = options.depth_format.map(|format| wgpu::DepthStencilState {
        format,
        depth_write_enabled: Some(false),
        depth_compare: Some(options.depth_compare),
        stencil: Default::default(),
        bias: Default::default(),
    });
    let constants = [
        ("pma", f64::from(pma)),
        (
            "associate_alpha",
            f64::from(matches!(blend, BlendMode::Multiply | BlendMode::Screen)),
        ),
        (
            "srgb_target",
            f64::from(options.target_format.has_srgb_suffix()),
        ),
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(&label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(vertex_layout)],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
            targets: &[Some(wgpu::ColorTargetState {
                format: options.target_format,
                blend: Some(blend_state(blend, pma)),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil,
        multisample: wgpu::MultisampleState {
            count: options.sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn blend_state(blend: BlendMode, pma: bool) -> wgpu::BlendState {
    use wgpu::BlendFactor::{Dst, One, OneMinusSrc, OneMinusSrcAlpha, SrcAlpha};

    let src = if pma { One } else { SrcAlpha };
    let (src_color, dst_color, dst_alpha) = match blend {
        BlendMode::Normal => (src, OneMinusSrcAlpha, OneMinusSrcAlpha),
        BlendMode::Additive => (src, One, One),
        BlendMode::Multiply => (Dst, OneMinusSrcAlpha, OneMinusSrcAlpha),
        BlendMode::Screen => (One, OneMinusSrc, OneMinusSrcAlpha),
    };
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: src_color,
            dst_factor: dst_color,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: One,
            dst_factor: dst_alpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn rejects_either_oversize_upload_without_changing_the_frame() {
        let max_buffer_size = 16 * 1024;
        let Some((device, queue)) = crate::test_device::request_device(wgpu::Limits {
            max_buffer_size,
            ..Default::default()
        }) else {
            return;
        };
        let mut renderer = SpineRenderer::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let mut list = DrawList::new();
        list.vertices.push(bytemuck::Zeroable::zeroed());
        list.indices.push(0);
        let first = renderer.prepare(&device, &queue, &list).unwrap();

        let vertex_count = max_buffer_size as usize / size_of::<Vertex>() + 1;
        list.vertices.resize(vertex_count, list.vertices[0]);
        assert!(matches!(
            renderer.prepare(&device, &queue, &list),
            Err(PrepareError::VertexBufferTooLarge { bytes, max_buffer_size: limit })
                if limit == max_buffer_size && bytes == (vertex_count * size_of::<Vertex>()) as u64
        ));
        assert_eq!(renderer.vertices.cursor, first.vertices.range.end);
        assert_eq!(renderer.indices.cursor, first.indices.range.end);

        list.vertices.truncate(1);
        let index_count = max_buffer_size as usize / size_of::<u32>() + 1;
        list.indices.resize(index_count, 0);
        assert!(matches!(
            renderer.prepare(&device, &queue, &list),
            Err(PrepareError::IndexBufferTooLarge { bytes, max_buffer_size: limit })
                if limit == max_buffer_size && bytes == (index_count * size_of::<u32>()) as u64
        ));
        assert_eq!(renderer.vertices.cursor, first.vertices.range.end);
        assert_eq!(renderer.indices.cursor, first.indices.range.end);
        assert_eq!(renderer.vertices.buffer, first.vertices.buffer);
        assert_eq!(renderer.indices.buffer, first.indices.buffer);
        assert_eq!(renderer.draws.len(), first.draws.end);
    }
}

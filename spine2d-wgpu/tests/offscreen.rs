#![cfg(not(target_arch = "wasm32"))]

#[path = "common/device.rs"]
mod device;
#[path = "../examples/common/readback.rs"]
mod readback;

use std::mem::{offset_of, size_of};
use std::ops::Range;
use std::sync::Arc;

use spine2d::{Atlas, AtlasId, BlendMode, Draw, DrawList, Vertex};
use spine2d_wgpu::{AtlasTextureMap, PreparedDraw, SpineRenderer, SpineRendererOptions, wgpu};

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Gpu {
    fn new() -> Option<Self> {
        let (device, queue) = device::request_device(wgpu::Limits::default())?;
        Some(Self { device, queue })
    }

    fn page(&self, renderer: &SpineRenderer, atlas: &Atlas, pixels: &[u8]) -> wgpu::BindGroup {
        renderer
            .create_atlas_page_bind_group(&self.device, &self.queue, &atlas.pages()[0], pixels)
            .expect("upload test atlas page")
    }

    fn prepare(&self, renderer: &mut SpineRenderer, list: &DrawList) -> PreparedDraw {
        renderer
            .prepare(&self.device, &self.queue, list)
            .expect("upload test geometry")
    }

    fn render(
        &self,
        options: SpineRendererOptions,
        clear: wgpu::Color,
        render: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) -> Vec<u8> {
        let size = wgpu::Extent3d {
            width: 64,
            height: 8,
            depth_or_array_layers: 1,
        };
        let texture = |format, sample_count, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Spine GPU test texture"),
                size,
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let target = texture(
            options.target_format,
            1,
            attachment | wgpu::TextureUsages::COPY_SRC,
        );
        let view = target.create_view(&Default::default());
        let msaa = (options.sample_count > 1).then(|| {
            texture(options.target_format, options.sample_count, attachment)
                .create_view(&Default::default())
        });
        let depth = options.depth_format.map(|format| {
            texture(format, options.sample_count, attachment).create_view(&Default::default())
        });
        let readback = readback::Readback::new(
            &self.device,
            size,
            options.target_format.block_copy_size(None).unwrap(),
        )
        .unwrap();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: msaa.as_ref().unwrap_or(&view),
                    depth_slice: None,
                    resolve_target: msaa.as_ref().map(|_| &view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: depth.as_ref().map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.5),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }
                }),
                ..Default::default()
            });
            render(&mut pass);
        }
        readback.copy_from(&mut encoder, &target);
        readback
            .read(&self.device, self.queue.submit([encoder.finish()]))
            .expect("read rendered pixels back from the GPU")
    }
}

fn draw(atlas: Option<AtlasId>, blend: BlendMode, pma: bool) -> Draw {
    Draw {
        atlas_id: atlas,
        page_index: atlas.map(|_| 0),
        texture_path: Arc::from("page.png"),
        blend,
        premultiplied_alpha: pma,
        first_index: 0,
        index_count: 6,
    }
}

fn append_quad(list: &mut DrawList, x: Range<f32>, template: Vertex, mut draw: Draw) {
    let base_index = list.vertices.len() as u32;
    list.vertices.extend(
        [[x.start, -1.0], [x.end, -1.0], [x.end, 1.0], [x.start, 1.0]].map(|position| Vertex {
            position,
            ..template
        }),
    );
    draw.first_index = list.indices.len();
    list.indices
        .extend([0, 1, 2, 2, 3, 0].map(|index| base_index + index));
    list.draws.push(draw);
}

const WHITE: Vertex = Vertex {
    position: [0.0; 2],
    uv: [0.5; 2],
    color: [1.0; 4],
    dark_color: [0.0, 0.0, 0.0, 1.0],
};

fn pixel<const N: usize>(pixels: &[u8], x: usize, y: usize) -> [u8; N] {
    let offset = (x + y * 64) * N;
    pixels[offset..offset + N].try_into().unwrap()
}

#[test]
fn frame_ranges_and_atlas_keys_survive_buffer_growth() {
    assert_eq!(size_of::<Vertex>(), 48);
    assert_eq!(offset_of!(Vertex, position), 0);
    assert_eq!(offset_of!(Vertex, uv), 8);
    assert_eq!(offset_of!(Vertex, color), 16);
    assert_eq!(offset_of!(Vertex, dark_color), 32);

    let Some(gpu) = Gpu::new() else {
        return;
    };
    let options = SpineRendererOptions::default();
    let mut renderer = SpineRenderer::with_options(&gpu.device, options);
    let red = Atlas::parse("page.png\nsize: 1,1\n").unwrap();
    let green = Atlas::parse("page.png\nsize: 1,1\n").unwrap();
    let missing = Atlas::parse("page.png\nsize: 1,1\n").unwrap();
    let mut textures = AtlasTextureMap::default();
    textures.insert(red.id(), 0, gpu.page(&renderer, &red, &[255, 0, 0, 255]));
    textures.insert(
        green.id(),
        0,
        gpu.page(&renderer, &green, &[0, 255, 0, 255]),
    );
    textures.insert_path("page.png", gpu.page(&renderer, &red, &[0, 0, 255, 255]));

    let mut list = DrawList::new();
    renderer.begin_frame();
    append_quad(
        &mut list,
        -1.0..-0.5,
        WHITE,
        draw(Some(red.id()), BlendMode::Normal, false),
    );
    let first = gpu.prepare(&mut renderer, &list);
    list.clear();
    append_quad(
        &mut list,
        -0.5..0.0,
        WHITE,
        draw(Some(green.id()), BlendMode::Normal, false),
    );
    let second = gpu.prepare(&mut renderer, &list);
    list.clear();
    // Force both buffers to grow after the first two prepares. The last quad uses u32-only indices.
    list.vertices.resize(66_000, WHITE);
    list.indices.resize(2_048, 0);
    append_quad(
        &mut list,
        0.0..0.5,
        WHITE,
        draw(None, BlendMode::Normal, false),
    );
    append_quad(
        &mut list,
        0.5..1.0,
        WHITE,
        draw(Some(missing.id()), BlendMode::Normal, false),
    );
    let third = gpu.prepare(&mut renderer, &list);

    let pixels = gpu.render(options, wgpu::Color::TRANSPARENT, |pass| {
        for (prepared, expected) in [(&first, 1), (&second, 1), (&third, 1)] {
            assert_eq!(renderer.render(pass, prepared, &textures), expected);
        }
    });
    assert_eq!(pixel(&pixels, 8, 4), [255, 0, 0, 255]);
    assert_eq!(pixel(&pixels, 24, 4), [0, 255, 0, 255]);
    assert_eq!(pixel(&pixels, 40, 4), [0, 0, 255, 255]);
    assert_eq!(pixel(&pixels, 56, 4), [0, 0, 0, 0]);
}

fn decode_srgb(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn encode_srgb(value: f32) -> f32 {
    if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

const BLENDS: [BlendMode; 4] = [
    BlendMode::Normal,
    BlendMode::Additive,
    BlendMode::Multiply,
    BlendMode::Screen,
];
const CLEAR: wgpu::Color = wgpu::Color {
    r: 0.25,
    g: 0.5,
    b: 0.125,
    a: 0.25,
};

#[test]
fn two_color_tint_and_blends_match_linear_and_srgb_readback() {
    let Some(gpu) = Gpu::new() else {
        return;
    };
    let atlas = Atlas::parse("page.png\nsize: 2,1\n").unwrap();
    let tint = Vertex {
        uv: [0.75, 0.5],
        color: [0.8, 0.3, 0.6, 0.5],
        dark_color: [0.2, 0.7, 0.1, 0.0],
        ..WHITE
    };
    let mut pma_tint = tint;
    for channel in 0..3 {
        pma_tint.color[channel] *= tint.color[3];
        pma_tint.dark_color[channel] *= tint.color[3];
    }
    pma_tint.dark_color[3] = 1.0;
    pma_tint.uv[0] = 0.25;
    // The left texel is PMA, and the right texel is straight with different RGB.
    let samples = [[96, 64, 32, 128], [180, 120, 60, 128]];
    let mut list = DrawList::new();
    for (half, vertex) in [pma_tint, tint].into_iter().enumerate() {
        for (index, blend) in BLENDS.into_iter().enumerate() {
            let left = -1.0 + (half * 4 + index) as f32 * 0.25;
            append_quad(
                &mut list,
                left..left + 0.25,
                vertex,
                draw(Some(atlas.id()), blend, half == 0),
            );
        }
    }

    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        let options = SpineRendererOptions {
            target_format: format,
            ..Default::default()
        };
        let mut renderer = SpineRenderer::with_options(&gpu.device, options);
        let mut textures = AtlasTextureMap::default();
        textures.insert(
            atlas.id(),
            0,
            gpu.page(&renderer, &atlas, samples.as_flattened()),
        );
        renderer.begin_frame();
        let prepared = gpu.prepare(&mut renderer, &list);
        let pixels = gpu.render(options, CLEAR, |pass| {
            renderer.render(pass, &prepared, &textures);
        });
        for (half, sample) in samples.into_iter().enumerate() {
            let tex_alpha = f32::from(sample[3]) / 255.0;
            let alpha = tex_alpha * tint.color[3];
            for (index, blend) in BLENDS.into_iter().enumerate() {
                let actual = pixel::<4>(&pixels, 4 + (half * 4 + index) * 8, 4);
                for (channel, destination) in [CLEAR.r, CLEAR.g, CLEAR.b].into_iter().enumerate() {
                    let tex_rgb = f32::from(sample[channel])
                        / if half == 0 {
                            f32::from(sample[3])
                        } else {
                            255.0
                        };
                    let dark = tint.dark_color[channel];
                    let mut tinted = tex_rgb * tint.color[channel] + (1.0 - tex_rgb) * dark;
                    if format.has_srgb_suffix() {
                        tinted = decode_srgb(tinted);
                    }
                    let src = tinted * alpha;
                    let dst = destination as f32;
                    let mut expected = match blend {
                        BlendMode::Normal => src + dst * (1.0 - alpha),
                        BlendMode::Additive => src + dst,
                        BlendMode::Multiply => src * dst + dst * (1.0 - alpha),
                        BlendMode::Screen => src + dst * (1.0 - src),
                    };
                    if format.has_srgb_suffix() {
                        expected = encode_srgb(expected);
                    }
                    assert_channel(actual[channel], expected, format, blend);
                }
                let dst_factor = if blend == BlendMode::Additive {
                    1.0
                } else {
                    1.0 - alpha
                };
                assert_channel(
                    actual[3],
                    alpha + CLEAR.a as f32 * dst_factor,
                    format,
                    blend,
                );
            }
        }
    }
}

#[test]
fn half_alpha_dark_tint_matches_between_straight_and_pma() {
    let Some(gpu) = Gpu::new() else {
        return;
    };
    let atlas = Atlas::parse("page.png\nsize: 1,1\n").unwrap();
    let mut list = DrawList::new();
    for (range, pma) in [(-1.0..0.0, false), (0.0..1.0, true)] {
        let tint = if pma { 0.5 } else { 1.0 };
        append_quad(
            &mut list,
            range,
            Vertex {
                color: [tint, tint, tint, 0.5],
                dark_color: [tint, tint, tint, f32::from(pma)],
                ..WHITE
            },
            draw(Some(atlas.id()), BlendMode::Normal, pma),
        );
    }

    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        let options = SpineRendererOptions {
            target_format: format,
            ..Default::default()
        };
        let mut renderer = SpineRenderer::with_options(&gpu.device, options);
        let mut textures = AtlasTextureMap::default();
        textures.insert(atlas.id(), 0, gpu.page(&renderer, &atlas, &[0, 0, 0, 255]));
        let prepared = gpu.prepare(&mut renderer, &list);
        let pixels = gpu.render(options, wgpu::Color::TRANSPARENT, |pass| {
            assert_eq!(renderer.render(pass, &prepared, &textures), 2);
        });
        let straight = pixel::<4>(&pixels, 16, 4);
        let pma = pixel::<4>(&pixels, 48, 4);
        assert_eq!(straight[3], pma[3], "{format:?}");
        assert!(
            straight[..3]
                .iter()
                .zip(&pma[..3])
                .all(|(straight, pma)| straight.abs_diff(*pma) <= 1),
            "{format:?}: straight {straight:?} and PMA {pma:?} differ beyond one RGB quantization step"
        );
        let rgb = if format.has_srgb_suffix() {
            encode_srgb(0.5)
        } else {
            0.5
        };
        for (actual, expected) in straight.into_iter().zip([rgb, rgb, rgb, 0.5]) {
            assert_channel(actual, expected, format, BlendMode::Normal);
        }
    }
}

fn assert_channel(actual: u8, expected: f32, format: wgpu::TextureFormat, blend: BlendMode) {
    assert!(
        actual.abs_diff((expected * 255.0).round() as u8) <= 2,
        "{format:?} {blend:?}: channel {actual}, expected {}",
        expected * 255.0
    );
}

#[test]
fn transparent_screen_texels_preserve_float_channels_and_alpha() {
    let Some(gpu) = Gpu::new() else {
        return;
    };
    let atlas = Atlas::parse("page.png\nsize: 1,1\n").unwrap();
    let mut list = DrawList::new();
    for (x, pma) in [(-1.0..0.0, false), (0.0..1.0, true)] {
        append_quad(
            &mut list,
            x,
            Vertex {
                dark_color: [0.9, 0.7, 0.3, f32::from(pma)],
                ..WHITE
            },
            draw(Some(atlas.id()), BlendMode::Screen, pma),
        );
    }
    let options = SpineRendererOptions {
        target_format: wgpu::TextureFormat::Rgba16Float,
        ..Default::default()
    };
    let mut renderer = SpineRenderer::with_options(&gpu.device, options);
    let mut textures = AtlasTextureMap::default();
    textures.insert(
        atlas.id(),
        0,
        gpu.page(&renderer, &atlas, &[255, 0, 180, 0]),
    );
    let prepared = gpu.prepare(&mut renderer, &list);
    let pixels = gpu.render(options, wgpu::Color { a: 0.0, ..CLEAR }, |pass| {
        renderer.render(pass, &prepared, &textures);
    });
    // Exact half-float values for [0.25, 0.5, 0.125, 0.0], including finiteness.
    let expected = [0x00, 0x34, 0x00, 0x38, 0x00, 0x30, 0x00, 0x00];
    assert_eq!(pixel(&pixels, 16, 4), expected);
    assert_eq!(pixel(&pixels, 48, 4), expected);
}

#[test]
fn multisample_pass_depth_tests_without_writing_depth() {
    let Some(gpu) = Gpu::new() else {
        return;
    };
    let options = SpineRendererOptions {
        sample_count: 4,
        depth_format: Some(wgpu::TextureFormat::Depth24Plus),
        depth_compare: wgpu::CompareFunction::Less,
        ..Default::default()
    };
    let mut renderer = SpineRenderer::with_options(&gpu.device, options);
    let atlas = Atlas::parse("page.png\nsize: 1,1\n").unwrap();
    let mut textures = AtlasTextureMap::default();
    textures.insert(atlas.id(), 0, gpu.page(&renderer, &atlas, &[255; 4]));
    let mut list = DrawList::new();
    append_quad(
        &mut list,
        -1.0..1.0,
        Vertex {
            color: [1.0, 0.0, 0.0, 1.0],
            ..WHITE
        },
        draw(Some(atlas.id()), BlendMode::Normal, false),
    );
    append_quad(
        &mut list,
        0.0..1.0,
        Vertex {
            color: [0.0, 0.0, 1.0, 1.0],
            ..WHITE
        },
        draw(Some(atlas.id()), BlendMode::Normal, false),
    );
    let prepared = gpu.prepare(&mut renderer, &list);
    let pixels = gpu.render(options, wgpu::Color::TRANSPARENT, |pass| {
        renderer.render(pass, &prepared, &textures);
    });
    assert_eq!(pixel(&pixels, 16, 4), [255, 0, 0, 255]);
    assert_eq!(pixel(&pixels, 48, 4), [0, 0, 255, 255]);
}

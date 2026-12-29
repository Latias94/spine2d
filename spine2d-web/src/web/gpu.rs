use std::sync::{Arc, Mutex};

use spine2d::DrawList;
use spine2d_wgpu::{AtlasTextureMap, PrepareError, SpineRenderer, wgpu};
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

use crate::viewer::{Backend, canvas_size};

pub(super) fn backend_name(backend: Backend) -> &'static str {
    match backend {
        Backend::WebGpu => "WebGPU",
        Backend::WebGl2 => "WebGL2",
    }
}

#[derive(Clone, Copy, Default)]
pub(super) enum Background {
    #[default]
    Dark,
    Light,
    Checker,
}

impl Background {
    fn clear_color(self, config: &wgpu::SurfaceConfiguration) -> wgpu::Color {
        let [r, g, b] = match self {
            Self::Dark => [0x11, 0x13, 0x18],
            Self::Light => [0xe8, 0xed, 0xf2],
            Self::Checker if transparent(config.alpha_mode) => return wgpu::Color::TRANSPARENT,
            Self::Checker => [0x64, 0x68, 0x70],
        };
        let channel = |byte: u8| {
            let value = f64::from(byte) / 255.0;
            if config.format.has_srgb_suffix() {
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            } else {
                value
            }
        };
        wgpu::Color {
            r: channel(r),
            g: channel(g),
            b: channel(b),
            a: 1.0,
        }
    }
}

fn transparent(mode: wgpu::CompositeAlphaMode) -> bool {
    use wgpu::CompositeAlphaMode::{PostMultiplied, PreMultiplied};
    matches!(mode, PreMultiplied | PostMultiplied)
}

#[derive(Debug)]
struct BrowserDisplayHandle;

impl wgpu::rwh::HasDisplayHandle for BrowserDisplayHandle {
    fn display_handle(&self) -> Result<wgpu::rwh::DisplayHandle<'_>, wgpu::rwh::HandleError> {
        Ok(wgpu::rwh::DisplayHandle::web())
    }
}

pub(super) enum Fault {
    Lost(String),
    Error(String),
}

fn lock_fault(fault: &Mutex<Option<Fault>>) -> std::sync::MutexGuard<'_, Option<Fault>> {
    fault.lock().unwrap_or_else(|error| error.into_inner())
}

impl Fault {
    pub(super) fn description(&self) -> &str {
        match self {
            Self::Lost(message) | Self::Error(message) => message,
        }
    }
}

pub(super) enum RenderError {
    Graphics(Fault),
    Geometry(PrepareError),
}

pub(super) struct FrameStats {
    pub(super) draw_calls: usize,
    pub(super) vertices: usize,
}

impl From<Fault> for RenderError {
    fn from(fault: Fault) -> Self {
        Self::Graphics(fault)
    }
}

pub(super) struct Graphics {
    pub(super) backend: Backend,
    pub(super) canvas: HtmlCanvasElement,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) renderer: SpineRenderer,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    backing_size: Option<(u32, u32)>,
    camera_matrix: Option<[[f32; 4]; 4]>,
    context: Option<WebGl2RenderingContext>,
    fault: Arc<Mutex<Option<Fault>>>,
}

impl Graphics {
    pub(super) async fn connect(
        source: &HtmlCanvasElement,
        backend: Backend,
    ) -> Result<Self, String> {
        // A canvas cannot switch context types once getContext has succeeded.
        // Stage each attempt on a fresh canvas and mount it only on success.
        let canvas: HtmlCanvasElement = source
            .clone_node()
            .and_then(|node| node.dyn_into().map_err(Into::into))
            .map_err(|e| format!("Clone canvas: {e:?}"))?;
        let mut descriptor =
            wgpu::InstanceDescriptor::new_with_display_handle(Box::new(BrowserDisplayHandle));
        descriptor.backends = match backend {
            Backend::WebGpu => wgpu::Backends::BROWSER_WEBGPU,
            Backend::WebGl2 => wgpu::Backends::GL,
        };
        let instance = wgpu::Instance::new(descriptor);
        let (surface, adapter) = match backend {
            Backend::WebGpu => {
                let adapter = request_adapter(&instance, None).await?;
                let surface = create_surface(&instance, &canvas)?;
                (surface, adapter)
            }
            Backend::WebGl2 => {
                let surface = create_surface(&instance, &canvas)?;
                let adapter = request_adapter(&instance, Some(&surface)).await?;
                (surface, adapter)
            }
        };
        let required_limits = match backend {
            Backend::WebGpu => wgpu::Limits::default(),
            Backend::WebGl2 => wgpu::Limits::downlevel_webgl2_defaults(),
        }
        .using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Request device: {e}"))?;
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or("The device has no supported canvas configuration")?;
        use wgpu::CompositeAlphaMode::{PostMultiplied, PreMultiplied};
        let alpha_modes = surface.get_capabilities(&adapter).alpha_modes;
        if let Some(mode) = [PreMultiplied, PostMultiplied]
            .into_iter()
            .find(|mode| alpha_modes.contains(mode))
        {
            config.alpha_mode = mode;
        }
        let context = if backend == Backend::WebGl2 {
            Some(
                canvas
                    .get_context("webgl2")
                    .map_err(|e| format!("Get WebGL2 context: {e:?}"))?
                    .and_then(|context| context.dyn_into().ok())
                    .ok_or("Missing WebGL2 context")?,
            )
        } else {
            None
        };
        let fault = Arc::new(Mutex::new(None));
        let errors = Arc::clone(&fault);
        device.on_uncaptured_error(Arc::new(move |error| {
            let error = Fault::Error(error.to_string());
            lock_fault(&errors).get_or_insert(error);
        }));
        let loss = Arc::clone(&fault);
        device.set_device_lost_callback(move |reason, message| {
            let lost = Fault::Lost(format!("{reason:?}: {message}"));
            *lock_fault(&loss) = Some(lost);
        });
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = SpineRenderer::new(&device, config.format);
        let mut graphics = Self {
            backend,
            canvas,
            device,
            queue,
            renderer,
            surface,
            config,
            backing_size: None,
            camera_matrix: None,
            context,
            fault,
        };
        graphics.resize(physical_size(source, &graphics.device));
        if let Some(error) = validation.pop().await {
            return Err(format!("Configure renderer: {error}"));
        }
        if let Some(fault) = graphics.take_fault() {
            return Err(fault.description().to_owned());
        }
        graphics
            .canvas
            .set_attribute("data-renderer-backend", backend_name(backend))
            .map_err(|e| format!("Set canvas backend: {e:?}"))?;
        Ok(graphics)
    }

    pub(super) fn take_fault(&self) -> Option<Fault> {
        if self
            .context
            .as_ref()
            .is_some_and(WebGl2RenderingContext::is_context_lost)
        {
            return Some(Fault::Lost("WebGL2 context lost".into()));
        }
        lock_fault(&self.fault).take()
    }

    fn resize(&mut self, size: Option<(u32, u32)>) {
        let changed = self.backing_size != size;
        self.backing_size = size;
        let (width, height) = size.unwrap_or((0, 0));
        if self.canvas.width() != width || self.canvas.height() != height {
            self.canvas.set_width(width);
            self.canvas.set_height(height);
        }
        if changed && size.is_some() {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub(super) fn resize_to_canvas(&mut self) -> Option<(u32, u32)> {
        let size = physical_size(&self.canvas, &self.device);
        self.resize(size);
        size
    }

    pub(super) fn update_camera(&mut self, matrix: [[f32; 4]; 4]) {
        if self.camera_matrix != Some(matrix) {
            self.renderer.update_globals_matrix(&self.queue, matrix);
            self.camera_matrix = Some(matrix);
        }
    }

    pub(super) fn render(
        &mut self,
        draw_list: &DrawList,
        textures: &AtlasTextureMap,
        background: Background,
    ) -> Result<Option<FrameStats>, RenderError> {
        let (frame, reconfigure) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                return Err(Fault::Lost("Canvas surface lost".into()).into());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(Fault::Error("Canvas surface validation failed".into()).into());
            }
        };
        self.renderer.begin_frame();
        let prepared = self
            .renderer
            .prepare(&self.device, &self.queue, draw_list)
            .map_err(RenderError::Geometry)?;
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let draw_calls = {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Spine web viewer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(background.clear_color(&self.config)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.renderer.render(&mut pass, &prepared, textures)
        };
        let submission = self.queue.submit([encoder.finish()]);
        if self.backend == Backend::WebGl2 && submission.is_none() {
            return Err(self
                .take_fault()
                .unwrap_or_else(|| Fault::Lost("WebGL2 submission failed".into()))
                .into());
        }
        self.queue.present(frame);
        if reconfigure {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(Some(FrameStats {
            draw_calls,
            vertices: draw_list.vertices.len(),
        }))
    }
}

fn create_surface(
    instance: &wgpu::Instance,
    canvas: &HtmlCanvasElement,
) -> Result<wgpu::Surface<'static>, String> {
    instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| format!("Create canvas surface: {e}"))
}

async fn request_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, String> {
    instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        })
        .await
        .map_err(|e| format!("Request adapter: {e}"))
}

fn physical_size(canvas: &HtmlCanvasElement, device: &wgpu::Device) -> Option<(u32, u32)> {
    let dpr = web_sys::window().map_or(1.0, |window| window.device_pixel_ratio());
    canvas_size(
        canvas.client_width(),
        canvas.client_height(),
        dpr,
        device.limits().max_texture_dimension_2d,
    )
}

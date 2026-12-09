//! Shared Spine playback, atlas uploads, and winit rendering for the examples.

use std::sync::Arc;
use std::time::Instant;

use image::RgbaImage;
use spine2d::{
    AnimationState, AnimationStateData, Atlas, DrawList, Physics, Skeleton, SkeletonClipper,
    SkeletonData, SkeletonRenderer,
};
use spine2d_wgpu::{AtlasTextureMap, SpineRenderer, wgpu};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

const CONTROLS: &str = "Controls | Space pause/resume | R restart | Left/Right animation | S skin | Up/Down speed | P physics | F refit | Esc quit";

pub struct Playback<'a> {
    pub animation: Option<&'a str>,
    pub animation2: Option<&'a str>,
    pub skin: Option<&'a str>,
    pub physics: Physics,
}

pub struct Scene {
    atlas: Atlas,
    images: Vec<RgbaImage>,
    skeleton: Skeleton,
    state: AnimationState,
    core_renderer: SkeletonRenderer,
    clipper: SkeletonClipper,
    animation: Option<Arc<str>>,
    animation2: Option<Arc<str>>,
    pub physics: Physics,
    pub draw_list: DrawList,
}

impl Scene {
    pub fn new(
        data: Arc<SkeletonData>,
        mut atlas: Atlas,
        images: Vec<RgbaImage>,
        playback: Playback<'_>,
    ) -> Result<Self, String> {
        for (index, image) in images.iter().enumerate() {
            atlas
                .set_page_size(index, image.width(), image.height())
                .map_err(|e| e.to_string())?;
        }
        let default_animation = ["run", "walk", "idle"]
            .into_iter()
            .find_map(|name| data.find_animation(name))
            .or_else(|| data.animations().first());
        let animation = playback
            .animation
            .map(Arc::from)
            .or_else(|| default_animation.map(|animation| Arc::from(animation.name())));
        let animation2 = playback.animation2.map(Arc::from);
        let mut skeleton = Skeleton::new(Arc::clone(&data));
        let skin = playback.skin.or_else(|| {
            if data.default_skin().is_some() {
                None
            } else {
                data.skins().first().map(|skin| skin.name())
            }
        });
        if let Some(skin) = skin {
            skeleton.set_skin(skin).map_err(|e| e.to_string())?;
            skeleton.setup_pose_slots();
        }
        let mut scene = Self {
            atlas,
            images,
            skeleton,
            state: AnimationState::new(AnimationStateData::new(data)),
            core_renderer: SkeletonRenderer::new(),
            clipper: SkeletonClipper::new(),
            animation,
            animation2,
            physics: playback.physics,
            draw_list: DrawList::new(),
        };
        scene.restart()?;
        Ok(scene)
    }

    fn restart(&mut self) -> Result<(), String> {
        self.state.clear_tracks();
        self.skeleton.setup_pose();
        self.skeleton.set_time(0.0);
        for (track, name) in [self.animation.as_deref(), self.animation2.as_deref()]
            .into_iter()
            .enumerate()
        {
            if let Some(name) = name {
                self.state
                    .set_animation(track, name, true)
                    .map_err(|e| e.to_string())?;
            }
        }
        let initial_physics = if self.physics == Physics::Update {
            Physics::Reset
        } else {
            self.physics
        };
        self.step(0.0, initial_physics);
        Ok(())
    }

    fn step(&mut self, dt: f32, physics: Physics) {
        // Apply the animation before updating world transforms and physics.
        self.state.update(dt);
        self.state.apply(&mut self.skeleton);
        self.skeleton.update(dt);
        self.skeleton.update_world_transform(physics);
    }

    pub fn advance(&mut self, dt: f32) {
        self.step(dt, self.physics);
    }

    pub fn animation(&self) -> &str {
        self.animation.as_deref().unwrap_or("(setup pose)")
    }

    fn skin_name(&self) -> Option<&str> {
        self.skeleton
            .skin()
            .or_else(|| self.skeleton.data().default_skin())
            .map(|skin| skin.name())
    }

    fn cycle_animation(&mut self, forward: bool) -> Result<(), String> {
        let animations = self.skeleton.data().animations();
        if !animations.is_empty() {
            let index = animations
                .iter()
                .position(|animation| Some(animation.name()) == self.animation.as_deref())
                .unwrap_or(0);
            let count = animations.len();
            let index = (index + if forward { 1 } else { count - 1 }) % count;
            self.animation = Some(Arc::from(animations[index].name()));
            self.restart()?;
        }
        Ok(())
    }

    fn cycle_skin(&mut self) -> Result<(), String> {
        let skins = self.skeleton.data().skins();
        if !skins.is_empty() {
            let current = self.skin_name();
            let index = skins.iter().position(|skin| Some(skin.name()) == current);
            let next = index.map_or(0, |index| (index + 1) % skins.len());
            let name = Arc::<str>::from(skins[next].name());
            self.skeleton.set_skin(&name).map_err(|e| e.to_string())?;
            self.skeleton.setup_pose_slots();
            self.advance(0.0);
        }
        Ok(())
    }

    pub fn bounds(&mut self) -> Option<(f32, f32, f32, f32)> {
        self.skeleton
            .render_bounds(Some(&self.atlas), &mut self.clipper)
    }

    pub fn build_draw_list(&mut self) {
        self.core_renderer
            .render(&self.skeleton, Some(&self.atlas), &mut self.draw_list);
    }

    pub fn textures(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &SpineRenderer,
    ) -> Result<AtlasTextureMap, String> {
        let mut textures = AtlasTextureMap::default();
        for (page, image) in self.atlas.pages().iter().zip(&self.images) {
            let binding = renderer
                .create_atlas_page_bind_group(device, queue, page, image.as_raw())
                .ok_or_else(|| {
                    format!(
                        "Cannot upload atlas page {:?} ({} by {})",
                        page.texture_path, page.width, page.height
                    )
                })?;
            textures.insert(self.atlas.id(), page.index, binding);
        }
        Ok(textures)
    }
}

pub fn physics_name(physics: Physics) -> &'static str {
    match physics {
        Physics::None => "none",
        Physics::Reset => "reset",
        Physics::Update => "update",
        Physics::Pose => "pose",
    }
}

pub fn fit_matrix((x, y, w, h): (f32, f32, f32, f32), width: u32, height: u32) -> [[f32; 4]; 4] {
    let width = width as f32;
    let height = height as f32;
    let scale = (width / w.max(1.0)).min(height / h.max(1.0)) * 0.90;
    let sx = 2.0 * scale / width;
    let sy = 2.0 * scale / height;
    [
        [sx, 0.0, 0.0, 0.0],
        [0.0, sy, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [-(x + w * 0.5) * sx, -(y + h * 0.5) * sy, 0.0, 1.0],
    ]
}

pub fn draw_frame(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    renderer: &SpineRenderer,
    prepared: &spine2d_wgpu::PreparedDraw,
    textures: &AtlasTextureMap,
    format: wgpu::TextureFormat,
) -> usize {
    let channel = |value: f64| {
        if format.has_srgb_suffix() {
            ((value + 0.055) / 1.055).powf(2.4)
        } else {
            value
        }
    };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Spine example"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: channel(0.12),
                    g: channel(0.13),
                    b: channel(0.16),
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    renderer.render(&mut pass, prepared, textures)
}

pub fn run_window(scene: Scene, width: u32, height: u32) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    eprintln!("{CONTROLS}");
    let mut app = App {
        scene,
        size: PhysicalSize::new(width, height),
        graphics: None,
        fit: None,
        last_frame: None,
        paused: false,
        speed: 1.0,
        error: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    scene: Scene,
    size: PhysicalSize<u32>,
    graphics: Option<WindowGpu>,
    fit: Option<(f32, f32, f32, f32)>,
    last_frame: Option<Instant>,
    paused: bool,
    speed: f32,
    error: Option<String>,
}

impl App {
    fn key(&mut self, event_loop: &ActiveEventLoop, key: Key) -> Result<(), String> {
        match key.as_ref() {
            Key::Named(NamedKey::Escape) => {
                event_loop.exit();
                return Ok(());
            }
            Key::Named(NamedKey::Space) => self.paused = !self.paused,
            Key::Named(NamedKey::ArrowUp) => self.speed = (self.speed + 0.25).min(4.0),
            Key::Named(NamedKey::ArrowDown) => self.speed = (self.speed - 0.25).max(0.25),
            key => {
                match key {
                    Key::Named(NamedKey::ArrowLeft) => self.scene.cycle_animation(false)?,
                    Key::Named(NamedKey::ArrowRight) => self.scene.cycle_animation(true)?,
                    Key::Character("s" | "S") => self.scene.cycle_skin()?,
                    Key::Character("r" | "R") => self.scene.restart()?,
                    Key::Character("p" | "P") => {
                        self.scene.physics = match self.scene.physics {
                            Physics::None => Physics::Reset,
                            Physics::Reset => Physics::Update,
                            Physics::Update => Physics::Pose,
                            Physics::Pose => Physics::None,
                        };
                        self.scene.advance(0.0);
                    }
                    Key::Character("f" | "F") => {}
                    _ => return Ok(()),
                }
                self.fit = None;
            }
        }
        self.last_frame = None;
        self.update_title();
        Ok(())
    }

    fn update_title(&self) {
        if let Some(graphics) = &self.graphics {
            let skin = self.scene.skin_name().unwrap_or("(none)");
            let animation = self.scene.animation();
            let animation = match &self.scene.animation2 {
                Some(layer) => format!("{animation} + {layer}"),
                None => animation.to_owned(),
            };
            let playback = if self.paused { "paused" } else { "playing" };
            graphics.window.set_title(&format!(
                "Spine 4.3 | {animation} | skin {skin} | {:.2}× {playback} | physics {}",
                self.speed,
                physics_name(self.scene.physics),
            ));
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.graphics.is_none() {
            match pollster::block_on(WindowGpu::new(event_loop, self.size, &self.scene)) {
                Ok(graphics) => {
                    self.graphics = Some(graphics);
                    self.update_title();
                }
                Err(error) => {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.graphics = None;
        self.last_frame = None;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(graphics) = &mut self.graphics else {
            return;
        };
        if graphics.window.id() != id {
            return;
        }
        let result = match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                Ok(())
            }
            WindowEvent::Resized(size) => {
                self.last_frame = None;
                graphics.resize(size);
                Ok(())
            }
            WindowEvent::Occluded(occluded) => {
                self.last_frame = None;
                graphics.window_occluded = occluded;
                if !occluded {
                    graphics.surface_occluded = false;
                }
                Ok(())
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && !event.repeat =>
            {
                self.key(event_loop, event.logical_key)
            }
            WindowEvent::RedrawRequested
                if !graphics.window_occluded
                    && graphics.config.width != 0
                    && graphics.config.height != 0 =>
            {
                let now = Instant::now();
                let dt = self
                    .last_frame
                    .replace(now)
                    .map_or(0.0, |previous| (now - previous).as_secs_f32().min(0.1));
                if !self.paused {
                    self.scene.advance(dt * self.speed);
                }
                self.scene.build_draw_list();
                if self.fit.is_none() {
                    self.fit = self.scene.bounds();
                }
                let result = graphics.draw(&self.scene, self.fit);
                if graphics.surface_occluded {
                    self.last_frame = None;
                }
                result
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.error = Some(error);
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(graphics) = &self.graphics
            && !graphics.window_occluded
            && !graphics.surface_occluded
            && graphics.config.width != 0
            && graphics.config.height != 0
        {
            graphics.window.request_redraw();
        }
    }
}

struct WindowGpu {
    window: Arc<Window>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: SpineRenderer,
    textures: AtlasTextureMap,
    window_occluded: bool,
    surface_occluded: bool,
}

impl WindowGpu {
    async fn new(
        event_loop: &ActiveEventLoop,
        size: PhysicalSize<u32>,
        scene: &Scene,
    ) -> Result<Self, String> {
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_inner_size(size))
                .map_err(|e| e.to_string())?,
        );
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(event_loop.owned_display_handle()),
            ));
        let surface = instance
            .create_surface(Arc::clone(&window))
            .map_err(|e| format!("Create window surface: {e}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Request window adapter: {e}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| format!("Request device: {e}"))?;
        let config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or("The GPU cannot present to this window")?;
        let renderer = SpineRenderer::new(&device, config.format);
        let textures = scene.textures(&device, &queue, &renderer)?;
        let size = window.inner_size();
        let mut graphics = Self {
            window,
            instance,
            adapter,
            surface,
            device,
            queue,
            config,
            renderer,
            textures,
            window_occluded: false,
            surface_occluded: false,
        };
        graphics.resize(size);
        Ok(graphics)
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        self.surface_occluded = false;
        let max_size = self.device.limits().max_texture_dimension_2d;
        self.config.width = size.width.min(max_size);
        self.config.height = size.height.min(max_size);
        if self.config.width != 0 && self.config.height != 0 {
            self.surface.configure(&self.device, &self.config);
        }
    }

    fn draw(&mut self, scene: &Scene, fit: Option<(f32, f32, f32, f32)>) -> Result<(), String> {
        self.surface_occluded = false;
        let (frame, reconfigure) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout => return Ok(()),
            wgpu::CurrentSurfaceTexture::Occluded => {
                self.surface_occluded = true;
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.recover_surface(scene)?;
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("Window surface validation failed".into());
            }
        };
        self.renderer.begin_frame();
        if let Some(bounds) = fit {
            self.renderer.update_globals_matrix(
                &self.queue,
                fit_matrix(bounds, self.config.width, self.config.height),
            );
        }
        let prepared = self
            .renderer
            .prepare(&self.device, &self.queue, &scene.draw_list)
            .map_err(|e| e.to_string())?;
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        draw_frame(
            &mut encoder,
            &view,
            &self.renderer,
            &prepared,
            &self.textures,
            self.config.format,
        );
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        if reconfigure {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(())
    }

    fn recover_surface(&mut self, scene: &Scene) -> Result<(), String> {
        let surface = self
            .instance
            .create_surface(Arc::clone(&self.window))
            .map_err(|e| format!("Recreate window surface: {e}"))?;
        let config = surface
            .get_default_config(&self.adapter, self.config.width, self.config.height)
            .ok_or("The GPU cannot present to the recovered window surface")?;
        if config.format != self.config.format {
            let renderer = SpineRenderer::new(&self.device, config.format);
            self.textures = scene.textures(&self.device, &self.queue, &renderer)?;
            self.renderer = renderer;
        }
        self.surface = surface;
        self.config = config;
        self.surface.configure(&self.device, &self.config);
        Ok(())
    }
}

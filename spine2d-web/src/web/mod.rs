mod assets;
mod gpu;
mod ui;

use std::cell::RefCell;
use std::rc::Rc;

use spine2d::{DrawList, SkeletonRenderer};
use spine2d_wgpu::AtlasTextureMap;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Document, Element, HtmlCanvasElement, Window};

use crate::viewer::{
    Backend, BundledExample, CameraView, ExampleSource, LoadGeneration, Manifest,
    connect_with_fallback, query_param, select_example,
};
use assets::{Bundle, Scene, fetch_manifest};
use gpu::{Background, Fault, Graphics, RenderError, backend_name};

const RENDERER_ERROR: &str = "Graphics renderer unavailable. Enable hardware acceleration or use a browser that supports WebGPU or WebGL2, then reload.";

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    let _ = console_log::init_with_level(log::Level::Info);
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("Missing document"))?;
    let canvas = ui::element_by_id(&document, "spine2d-canvas")?;
    let status: Element = ui::element_by_id(&document, "renderer-status")?;
    spawn_local(async move {
        if let Err(error) = run(window, document, canvas, status.clone()).await {
            log::error!("Start viewer: {error:?}");
            show_status(
                &status,
                Some("Viewer initialization failed. Check the browser console and reload."),
            );
        }
    });
    Ok(())
}

async fn run(
    window: Window,
    document: Document,
    canvas: HtmlCanvasElement,
    status: Element,
) -> Result<(), JsValue> {
    let search = window.location().search()?;
    let requested_example = query_value(&search, "example");
    let requested_anim = query_value(&search, "anim");
    let requested_skin = query_value(&search, "skin");
    let initial_bundled = requested_example
        .as_deref()
        .and_then(BundledExample::from_name)
        .unwrap_or(BundledExample::DEFAULT);
    let requested_is_initial =
        requested_example.is_none() || requested_example.as_deref() == Some(initial_bundled.name());
    let (init_anim, init_skin) = if requested_is_initial {
        (requested_anim.as_deref(), requested_skin.as_deref())
    } else {
        (None, None)
    };
    let scene = Bundle::bundled(initial_bundled)
        .and_then(|bundle| Scene::new(bundle, init_anim, init_skin))
        .map_err(|e| JsValue::from_str(&e))?;
    let mut load_generation = LoadGeneration::default();
    let startup_ticket = load_generation.begin();
    let state = Rc::new(RefCell::new(WebState {
        window: window.clone(),
        status,
        canvas,
        graphics: GraphicsState::Connecting,
        scene,
        manifest: None,
        load_generation,
        graphics_message: None,
        load_message: None,
        scene_message: None,
        frames: None,
        telemetry: ui::Telemetry::new(&document)?,
        renderer: SkeletonRenderer::new(),
        draw_list: DrawList::new(),
        camera: CameraView::default(),
        background: Background::default(),
        last_timestamp: None,
        paused: false,
        speed: 1.0,
    }));
    let selects = ui::install(&document, &state)?;
    ui::install_frames(&state);
    connect_graphics(&state, Backend::WebGpu, true);

    let manifest = match fetch_manifest(&window).await {
        Ok(manifest) => Some(manifest),
        Err(error) => {
            log::info!("Upstream example manifest unavailable: {error}");
            None
        }
    };
    let selection = {
        let mut viewer = state.borrow_mut();
        if let Some(manifest) = &manifest
            && let Err(error) = selects.add_examples(manifest)
        {
            log::warn!("Add manifest examples: {error:?}");
        }
        viewer.manifest = manifest;
        if !viewer.load_generation.is_current(startup_ticket) {
            return Ok(());
        }
        select_example(viewer.manifest.as_ref(), requested_example.as_deref())
    };
    if selection != Ok(ExampleSource::Bundled(initial_bundled)) {
        ui::load_example(&state, selects, selection, requested_anim, requested_skin);
    }
    Ok(())
}

fn query_value(search: &str, key: &str) -> Option<String> {
    let value = query_param(search, key)?.replace('+', " ");
    Some(
        js_sys::decode_uri_component(&value)
            .ok()
            .and_then(|decoded| decoded.as_string())
            .unwrap_or(value),
    )
}

fn show_status(element: &Element, message: Option<&str>) {
    let result = if let Some(message) = message {
        element.set_text_content(Some(message));
        element.remove_attribute("hidden")
    } else {
        element.set_attribute("hidden", "")
    };
    if let Err(error) = result {
        log::warn!("Update status: {error:?}");
    }
}

enum GraphicsState {
    Connecting,
    Ready(Box<ActiveGraphics>),
    Failed,
}

struct ActiveGraphics {
    gpu: Graphics,
    textures: Option<AtlasTextureMap>,
    can_retry: bool,
}

fn connect_graphics(state: &Rc<RefCell<WebState>>, first: Backend, can_retry: bool) {
    let state = Rc::clone(state);
    spawn_local(async move {
        let canvas = state.borrow().canvas.clone();
        let result = connect_with_fallback(first, async |backend| {
            {
                let mut state = state.borrow_mut();
                let action = if backend == first && first == Backend::WebGpu {
                    "Starting"
                } else {
                    "Connecting to"
                };
                state.graphics_message = Some(format!("{action} {}…", backend_name(backend)));
                state.update_status();
            }
            let result = Graphics::connect(&canvas, backend).await;
            if let Err(error) = &result {
                log::warn!("{} initialization: {error}", backend_name(backend));
            }
            result
        })
        .await;
        let (atlas, device, upload) = {
            let mut state = state.borrow_mut();
            if let Err(error) = result.and_then(|gpu| state.attach_graphics(gpu, can_retry)) {
                log::error!("Initialize graphics: {error}");
                state.graphics = GraphicsState::Failed;
                state.telemetry.update_backend(&state.graphics);
                state.graphics_message = Some(RENDERER_ERROR.into());
                state.update_status();
                ui::sync_frames(&mut state);
                return;
            }
            state.graphics_message = None;
            state.update_status();
            let GraphicsState::Ready(graphics) = &state.graphics else {
                return;
            };
            (
                state.scene.atlas().id(),
                graphics.gpu.device.clone(),
                state.scene.bundle.upload_textures(&graphics.gpu),
            )
        };
        let result = upload.await;
        let mut viewer = state.borrow_mut();
        if viewer.scene.atlas().id() != atlas {
            return;
        }
        if let GraphicsState::Ready(graphics) = &mut viewer.graphics
            && graphics.gpu.device == device
        {
            match result {
                Ok(textures) => {
                    graphics.textures = Some(textures);
                    viewer.scene_message = None;
                }
                Err(error) => {
                    log::warn!("Mount scene {:?}: {error}", viewer.scene.name());
                    viewer.scene_message =
                        Some(format!("{error}. Select another example to continue."));
                }
            }
            let retry = graphics_fault(&mut viewer);
            viewer.update_status();
            ui::sync_frames(&mut viewer);
            drop(viewer);
            if let Some((backend, can_retry)) = retry {
                connect_graphics(&state, backend, can_retry);
            }
        }
    });
}

fn graphics_fault(state: &mut WebState) -> Option<(Backend, bool)> {
    let GraphicsState::Ready(graphics) = &state.graphics else {
        return None;
    };
    graphics
        .gpu
        .take_fault()
        .and_then(|fault| state.handle_graphics_fault(fault))
}

struct WebState {
    window: Window,
    status: Element,
    canvas: HtmlCanvasElement,
    graphics: GraphicsState,
    scene: Scene,
    manifest: Option<Manifest>,
    load_generation: LoadGeneration,
    graphics_message: Option<String>,
    load_message: Option<String>,
    scene_message: Option<String>,
    frames: Option<ui::Frames>,
    telemetry: ui::Telemetry,
    renderer: SkeletonRenderer,
    draw_list: DrawList,
    camera: CameraView,
    background: Background,
    last_timestamp: Option<f64>,
    paused: bool,
    speed: f32,
}

impl WebState {
    fn update_status(&self) {
        show_status(
            &self.status,
            self.graphics_message
                .as_deref()
                .or(self.load_message.as_deref())
                .or(self.scene_message.as_deref()),
        );
    }

    fn refit(&mut self) {
        self.camera.reset();
        self.invalidate_fit();
    }

    fn invalidate_fit(&mut self) {
        self.camera.fit_bounds(None);
        self.last_timestamp = None;
    }

    fn attach_graphics(&mut self, gpu: Graphics, can_retry: bool) -> Result<(), String> {
        let parent = self
            .canvas
            .parent_node()
            .ok_or("The canvas is detached from the viewer")?;
        parent
            .replace_child(&gpu.canvas, &self.canvas)
            .map_err(|e| format!("Mount canvas: {e:?}"))?;
        self.canvas = gpu.canvas.clone();
        self.graphics = GraphicsState::Ready(Box::new(ActiveGraphics {
            gpu,
            textures: None,
            can_retry,
        }));
        self.telemetry.update_backend(&self.graphics);
        self.last_timestamp = None;
        Ok(())
    }

    fn set_scene(&mut self, mut scene: Scene) {
        scene.physics = self.scene.physics;
        self.scene = scene;
        self.scene_message = None;
        self.refit();
    }

    fn frame(&mut self, timestamp: f64) -> Option<(Backend, bool)> {
        let GraphicsState::Ready(graphics) = &mut self.graphics else {
            return None;
        };
        let fault = if let Some(fault) = graphics.gpu.take_fault() {
            fault
        } else {
            let textures = graphics.textures.as_ref()?;
            let Some((width, height)) = graphics.gpu.resize_to_canvas() else {
                self.last_timestamp = None;
                return None;
            };
            let dt = self.last_timestamp.replace(timestamp).map_or(0.0, |last| {
                ((timestamp - last) * 0.001).clamp(0.0, 0.1) as f32
            });
            self.scene
                .advance(if self.paused { 0.0 } else { dt * self.speed });
            self.renderer.render(
                &self.scene.skeleton,
                Some(self.scene.atlas()),
                &mut self.draw_list,
            );
            if !self.camera.has_bounds() {
                self.camera.fit_bounds(draw_bounds(&self.draw_list));
            }
            graphics
                .gpu
                .update_camera(self.camera.matrix(width as f32, height as f32));
            match graphics
                .gpu
                .render(&self.draw_list, textures, self.background)
            {
                Ok(presented) => {
                    if let Some(stats) = presented {
                        graphics.can_retry = true;
                        self.telemetry.record_frame(timestamp, stats);
                    }
                    return None;
                }
                Err(RenderError::Geometry(error)) => {
                    graphics.textures = None;
                    self.scene_message = Some(format!(
                        "Cannot render {:?}: {error}. Select another example to continue.",
                        self.scene.name()
                    ));
                    self.update_status();
                    return None;
                }
                Err(RenderError::Graphics(fault)) => fault,
            }
        };
        self.handle_graphics_fault(fault)
    }

    fn handle_graphics_fault(&mut self, fault: Fault) -> Option<(Backend, bool)> {
        let GraphicsState::Ready(graphics) = &self.graphics else {
            return None;
        };
        let backend = graphics.gpu.backend;
        log::warn!(
            "{} rendering: {}",
            backend_name(backend),
            fault.description()
        );
        let retry = backend
            .fallback()
            .map(|fallback| (fallback, true))
            .or_else(|| {
                (graphics.can_retry && matches!(fault, Fault::Lost(_))).then_some((backend, false))
            });
        self.graphics = if retry.is_some() {
            GraphicsState::Connecting
        } else {
            GraphicsState::Failed
        };
        self.telemetry.update_backend(&self.graphics);
        self.graphics_message = Some(
            if retry.is_some() {
                "Graphics connection interrupted. Reconnecting…"
            } else {
                RENDERER_ERROR
            }
            .into(),
        );
        self.update_status();
        retry
    }
}

fn draw_bounds(draw_list: &DrawList) -> Option<[f32; 4]> {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for vertex in &draw_list.vertices {
        let [x, y] = vertex.position;
        bounds[0] = bounds[0].min(x);
        bounds[1] = bounds[1].min(y);
        bounds[2] = bounds[2].max(x);
        bounds[3] = bounds[3].max(y);
    }
    bounds.into_iter().all(f32::is_finite).then_some(bounds)
}

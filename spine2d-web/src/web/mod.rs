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

use crate::viewer::{Backend, LoadGeneration, Manifest, connect_with_fallback};
use assets::{Bundle, Scene, fetch_manifest};
use gpu::{Fault, Graphics, backend_name};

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
    let manifest = match fetch_manifest(&window).await {
        Ok(manifest) => Some(manifest),
        Err(error) => {
            log::info!("Upstream example manifest unavailable: {error}");
            None
        }
    };
    let requested_example = query_param(&window, "example");
    let requested_anim = query_param(&window, "anim");
    let requested_skin = query_param(&window, "skin");
    let bundle = if let Some((manifest, entry)) = manifest.as_ref().and_then(|manifest| {
        let entry = requested_example
            .as_deref()
            .and_then(|name| manifest.find(name))
            .or_else(|| manifest.examples.first())?;
        Some((manifest, entry))
    }) {
        let (skeleton, atlas) = manifest.urls(entry);
        match Bundle::fetch(&window, entry.name.clone(), &skeleton, &atlas).await {
            Ok(bundle) => Some(bundle),
            Err(error) => {
                log::warn!("Load example {:?}: {error}", entry.name);
                None
            }
        }
    } else {
        None
    };
    let bundle = bundle
        .map_or_else(Bundle::demo, Ok)
        .map_err(|e| JsValue::from_str(&e))?;
    let scene = Scene::new(bundle, requested_anim.as_deref(), requested_skin.as_deref())
        .map_err(|e| JsValue::from_str(&e))?;
    let state = Rc::new(RefCell::new(WebState {
        window,
        status,
        canvas,
        graphics: GraphicsState::Connecting,
        scene,
        manifest,
        load_generation: LoadGeneration::default(),
        graphics_message: None,
        load_message: None,
        renderer: SkeletonRenderer::new(),
        draw_list: DrawList::new(),
        bounds: None,
        last_timestamp: None,
        paused: false,
        speed: 1.0,
    }));
    ui::install(&document, &state)?;
    ui::start_frames(&state)?;
    connect_graphics(&state, Backend::WebGpu, true);
    Ok(())
}

fn query_param(window: &Window, key: &str) -> Option<String> {
    let search = window.location().search().ok()?;
    for pair in search.trim_start_matches('?').split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key {
            let value = value.replace('+', " ");
            return Some(
                js_sys::decode_uri_component(&value)
                    .ok()
                    .and_then(|decoded| decoded.as_string())
                    .unwrap_or(value),
            );
        }
    }
    None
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
    textures: AtlasTextureMap,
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
        let mut state = state.borrow_mut();
        match result.and_then(|gpu| state.mount(gpu, can_retry)) {
            Ok(()) => state.graphics_message = None,
            Err(error) => {
                log::error!("Initialize graphics: {error}");
                state.graphics = GraphicsState::Failed;
                state.graphics_message = Some(RENDERER_ERROR.into());
            }
        }
        state.update_status();
    });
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
    renderer: SkeletonRenderer,
    draw_list: DrawList,
    bounds: Option<[f32; 4]>,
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
                .or(self.load_message.as_deref()),
        );
    }

    fn refit(&mut self) {
        self.bounds = None;
        self.last_timestamp = None;
    }

    fn mount(&mut self, gpu: Graphics, can_retry: bool) -> Result<(), String> {
        let textures = self.scene.bundle.textures(&gpu)?;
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
            textures,
            can_retry,
        }));
        self.refit();
        Ok(())
    }

    fn set_scene(&mut self, scene: Scene) -> Result<(), String> {
        if let GraphicsState::Ready(graphics) = &mut self.graphics {
            graphics.textures = scene.bundle.textures(&graphics.gpu)?;
        }
        self.scene = scene;
        self.refit();
        Ok(())
    }

    fn frame(&mut self, timestamp: f64) -> Option<(Backend, bool)> {
        let GraphicsState::Ready(graphics) = &mut self.graphics else {
            return None;
        };
        let fault = if let Some(fault) = graphics.gpu.take_fault() {
            fault
        } else {
            let Some((width, height, resized)) = graphics.gpu.resize_to_canvas() else {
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
            if resized || self.bounds.is_none() {
                let bounds = self.bounds.or_else(|| draw_bounds(&self.draw_list));
                self.bounds = bounds;
                if let Some(bounds) = bounds {
                    graphics.gpu.renderer.update_globals_matrix(
                        &graphics.gpu.queue,
                        fit_matrix(bounds, width, height),
                    );
                }
            }
            match graphics.gpu.render(&self.draw_list, &graphics.textures) {
                Ok(presented) => {
                    graphics.can_retry |= presented;
                    return None;
                }
                Err(fault) => fault,
            }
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

fn fit_matrix([min_x, min_y, max_x, max_y]: [f32; 4], width: u32, height: u32) -> [[f32; 4]; 4] {
    let width = width as f32;
    let height = height as f32;
    let scale = 0.90 * (width / (max_x - min_x).max(1.0)).min(height / (max_y - min_y).max(1.0));
    let sx = 2.0 * scale / width;
    let sy = 2.0 * scale / height;
    [
        [sx, 0.0, 0.0, 0.0],
        [0.0, sy, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [
            -0.5 * (min_x + max_x) * sx,
            -0.5 * (min_y + max_y) * sy,
            0.0,
            1.0,
        ],
    ]
}

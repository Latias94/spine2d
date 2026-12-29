mod input;

use std::cell::RefCell;
use std::rc::Rc;

use spine2d::Physics;
use wasm_bindgen::{JsCast, convert::FromWasmAbi, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Document, Element, Event, EventTarget, File, HtmlButtonElement, HtmlInputElement,
    HtmlOptionElement, HtmlSelectElement, HtmlSpanElement, KeyboardEvent,
};

use super::assets::{Bundle, Scene};
use super::gpu::{Background, FrameStats, backend_name};
use super::{GraphicsState, WebState, connect_graphics, show_status};
use crate::viewer::{Backend, BundledExample, ExampleSource, Manifest, select_example};

type Viewer = Rc<RefCell<WebState>>;

pub(super) fn element_by_id<T: JsCast>(document: &Document, id: &str) -> Result<T, JsValue> {
    document
        .get_element_by_id(id)
        .and_then(|element| element.dyn_into().ok())
        .ok_or_else(|| JsValue::from_str(&format!("Missing or invalid element #{id}")))
}

fn on<E: FromWasmAbi + 'static>(
    target: &EventTarget,
    event: &str,
    callback: impl FnMut(E) + 'static,
) -> Result<(), JsValue> {
    let handler = Closure::<dyn FnMut(E)>::new(callback);
    target.add_event_listener_with_callback(event, handler.into_js_value().unchecked_ref())
}

#[derive(Clone)]
pub(super) struct Selects {
    document: Document,
    example: HtmlSelectElement,
    local: HtmlOptionElement,
    animation: HtmlSelectElement,
    skin: HtmlSelectElement,
}

impl Selects {
    pub(super) fn add_examples(&self, manifest: &Manifest) -> Result<(), JsValue> {
        let before = self
            .local
            .parent_node()
            .is_some()
            .then_some(self.local.as_ref());
        for entry in &manifest.examples {
            let option = self.option(&entry.name, &entry.name)?;
            self.example.insert_before(&option, before)?;
        }
        Ok(())
    }

    fn show_local(&self, label: &str) -> Result<(), JsValue> {
        self.local.set_text(label);
        if self.local.parent_node().is_none() {
            self.example.append_child(&self.local)?;
        }
        self.example.set_value("");
        Ok(())
    }

    fn sync_example(&self, scene: &Scene) -> Result<(), JsValue> {
        if scene.is_local() {
            self.show_local(&format!("{} (local)", scene.name()))
        } else {
            self.local.remove();
            self.example.set_value(scene.name());
            Ok(())
        }
    }

    fn sync_scene(&self, scene: &Scene) -> Result<(), JsValue> {
        self.sync_example(scene)?;
        let data = scene.skeleton.data();
        self.populate(
            &self.animation,
            data.animations().iter().map(|a| (a.name(), a.name())),
            scene.animation.as_deref().unwrap_or(""),
        )?;
        let mut skins = data
            .skins()
            .iter()
            .map(|skin| skin.name())
            .collect::<Vec<_>>();
        skins.sort_unstable();
        let skins =
            std::iter::once(("", "(none)")).chain(skins.into_iter().map(|name| (name, name)));
        self.populate(
            &self.skin,
            skins,
            scene.skeleton.skin().map_or("", |skin| skin.name()),
        )
    }

    fn populate<'a>(
        &self,
        select: &HtmlSelectElement,
        choices: impl IntoIterator<Item = (&'a str, &'a str)>,
        selected: &str,
    ) -> Result<(), JsValue> {
        select.set_length(0);
        for (value, label) in choices {
            let option = self.option(value, label)?;
            select.append_child(&option)?;
        }
        select.set_value(selected);
        Ok(())
    }

    fn option(&self, value: &str, label: &str) -> Result<HtmlOptionElement, JsValue> {
        let option: HtmlOptionElement = self.document.create_element("option")?.dyn_into()?;
        option.set_value(value);
        option.set_text(label);
        Ok(option)
    }
}

pub(super) fn install(document: &Document, state: &Viewer) -> Result<Selects, JsValue> {
    let play: HtmlButtonElement = element_by_id(document, "btn-play")?;
    let restart: HtmlButtonElement = element_by_id(document, "btn-restart")?;
    let fit: HtmlButtonElement = element_by_id(document, "btn-fit")?;
    let speed: HtmlInputElement = element_by_id(document, "speed")?;
    let speed_value: HtmlSpanElement = element_by_id(document, "speed-value")?;
    let stage: Element = element_by_id(document, "stage")?;
    let physics: HtmlSelectElement = element_by_id(document, "physics")?;
    let background: HtmlSelectElement = element_by_id(document, "bg")?;
    let local: HtmlOptionElement = document.create_element("option")?.dyn_into()?;
    local.set_value("");
    let selects = Selects {
        document: document.clone(),
        example: element_by_id(document, "example")?,
        local,
        animation: element_by_id(document, "anim")?,
        skin: element_by_id(document, "skin")?,
    };
    let initial_name = state.borrow().scene.name().to_owned();
    selects.populate(
        &selects.example,
        BundledExample::ALL
            .into_iter()
            .map(|entry| (entry.name(), entry.label())),
        &initial_name,
    )?;
    selects.sync_scene(&state.borrow().scene)?;
    input::install_camera(&stage, state)?;
    input::install_files(document, state, &selects)?;
    install_keyboard(document, state, &play, &speed, &speed_value)?;

    let viewer = Rc::clone(state);
    let button = play.clone();
    on(&play, "click", move |_: Event| {
        toggle_playback(&viewer, &button)
    })?;
    let viewer = Rc::clone(state);
    on(&restart, "click", move |_: Event| {
        change_scene(&viewer, Scene::restart)
    })?;
    let viewer = Rc::clone(state);
    on(&fit, "click", move |_: Event| viewer.borrow_mut().refit())?;
    let viewer = Rc::clone(state);
    let input = speed.clone();
    on(&speed, "input", move |_: Event| {
        set_speed(&viewer, &input, &speed_value, input.value_as_number());
    })?;
    let viewer = Rc::clone(state);
    let select = physics.clone();
    on(&physics, "change", move |_: Event| {
        viewer.borrow_mut().scene.physics = match select.value().as_str() {
            "pose" => Physics::Pose,
            "reset" => Physics::Reset,
            "none" => Physics::None,
            _ => Physics::Update,
        };
    })?;
    let viewer = Rc::clone(state);
    let select = background.clone();
    on(&background, "change", move |_: Event| {
        let value = select.value();
        viewer.borrow_mut().background = match value.as_str() {
            "light" => Background::Light,
            "checker" => Background::Checker,
            _ => Background::Dark,
        };
        if let Err(error) = stage.set_attribute("data-bg", &value) {
            log::warn!("Set stage background: {error:?}");
        }
    })?;
    let viewer = Rc::clone(state);
    let select = selects.animation.clone();
    on(&selects.animation, "change", move |_: Event| {
        change_scene(&viewer, |scene| scene.set_animation(&select.value()))
    })?;
    let viewer = Rc::clone(state);
    let select = selects.skin.clone();
    on(&selects.skin, "change", move |_: Event| {
        change_scene(&viewer, |scene| scene.set_skin(&select.value()))
    })?;
    let select = selects.example.clone();
    let viewer = Rc::clone(state);
    let controls = selects.clone();
    on(&select, "change", move |_: Event| {
        let value = controls.example.value();
        if value.is_empty() {
            let mut viewer = viewer.borrow_mut();
            if viewer.scene.is_local() {
                viewer.load_generation.begin();
                viewer.load_message = None;
                viewer.update_status();
            }
            return;
        }
        let selected = select_example(viewer.borrow().manifest.as_ref(), Some(&value));
        load_example(&viewer, controls.clone(), selected, None, None);
    })?;
    Ok(selects)
}

fn install_keyboard(
    document: &Document,
    state: &Viewer,
    play: &HtmlButtonElement,
    speed: &HtmlInputElement,
    speed_value: &HtmlSpanElement,
) -> Result<(), JsValue> {
    let window = state.borrow().window.clone();
    let viewer = Rc::clone(state);
    let document = document.clone();
    let play = play.clone();
    let speed = speed.clone();
    let speed_value = speed_value.clone();
    on(&window, "keydown", move |event: KeyboardEvent| {
        if event.default_prevented()
            || event.ctrl_key()
            || event.meta_key()
            || event.alt_key()
            || document.active_element().is_some_and(|element| {
                matches!(element.tag_name().as_str(), "INPUT" | "SELECT" | "TEXTAREA")
            })
        {
            return;
        }
        let key = event.key();
        match key.as_str() {
            " " | "r" | "R" | "f" | "F" => {
                event.prevent_default();
                if !event.repeat() {
                    match key.as_str() {
                        " " => toggle_playback(&viewer, &play),
                        "r" | "R" => change_scene(&viewer, Scene::restart),
                        _ => viewer.borrow_mut().refit(),
                    }
                }
            }
            "[" | "]" | "-" | "=" => {
                event.prevent_default();
                let delta = if matches!(key.as_str(), "[" | "-") {
                    -0.1
                } else {
                    0.1
                };
                let value = (100.0 * (speed.value_as_number() + delta)).round() / 100.0;
                set_speed(&viewer, &speed, &speed_value, value);
            }
            _ => {}
        }
    })
}

fn toggle_playback(viewer: &Viewer, button: &HtmlButtonElement) {
    let mut state = viewer.borrow_mut();
    state.paused = !state.paused;
    state.last_timestamp = None;
    button.set_text_content(Some(if state.paused { "Play" } else { "Pause" }));
}

fn set_speed(viewer: &Viewer, input: &HtmlInputElement, label: &HtmlSpanElement, value: f64) {
    if value.is_finite() {
        let value = value.clamp(0.0, 2.0);
        input.set_value_as_number(value);
        label.set_text_content(Some(&format!("{value:.2}")));
        viewer.borrow_mut().speed = value as f32;
    }
}

fn change_scene(state: &Viewer, change: impl FnOnce(&mut Scene) -> Result<(), String>) {
    let mut state = state.borrow_mut();
    match change(&mut state.scene) {
        Ok(()) => state.invalidate_fit(),
        Err(error) => log::warn!("Change playback: {error}"),
    }
}

enum LoadSource {
    Example(ExampleSource),
    Local(Vec<File>),
}

pub(super) fn load_example(
    state: &Viewer,
    selects: Selects,
    selected: Result<ExampleSource, String>,
    requested_anim: Option<String>,
    requested_skin: Option<String>,
) {
    load_scene(
        state,
        selects,
        selected.map(LoadSource::Example),
        requested_anim,
        requested_skin,
    );
}

fn load_scene(
    state: &Viewer,
    selects: Selects,
    selected: Result<LoadSource, String>,
    requested_anim: Option<String>,
    requested_skin: Option<String>,
) {
    let mut viewer = state.borrow_mut();
    let ticket = viewer.load_generation.begin();
    let source = match selected {
        Ok(source) => source,
        Err(error) => {
            viewer.load_message = Some(error);
            viewer.update_status();
            if let Err(error) = selects.sync_example(&viewer.scene) {
                log::warn!("Restore example selection: {error:?}");
            }
            return;
        }
    };
    let name = match &source {
        LoadSource::Local(_) => {
            if let Err(error) = selects.show_local("Local files…") {
                log::warn!("Show local file selection: {error:?}");
            }
            "local files".to_owned()
        }
        LoadSource::Example(source) => {
            let name = match source {
                ExampleSource::Bundled(example) => example.name().to_owned(),
                ExampleSource::Export { name, .. } => name.clone(),
            };
            if let Err(error) = selects.sync_example(&viewer.scene) {
                log::warn!("Restore example option: {error:?}");
            }
            selects.example.set_value(&name);
            name
        }
    };
    viewer.load_message = Some(format!("Loading {name}…"));
    viewer.update_status();
    let window = viewer.window.clone();
    let state = Rc::clone(state);
    spawn_local(async move {
        let is_current = || state.borrow().load_generation.is_current(ticket);
        if !is_current() {
            return;
        }
        let result = match source {
            LoadSource::Example(ExampleSource::Bundled(example)) => Bundle::bundled(example),
            LoadSource::Example(ExampleSource::Export {
                name,
                skeleton,
                atlas,
            }) => Bundle::fetch(&window, name, &skeleton, &atlas, &is_current).await,
            LoadSource::Local(files) => Bundle::local(&files, &is_current).await,
        };
        if !is_current() {
            return;
        }
        let result = result.and_then(|bundle| {
            Scene::new(bundle, requested_anim.as_deref(), requested_skin.as_deref())
        });
        let result = match result {
            Ok(scene) => mount_scene(&state, ticket, scene).await,
            Err(error) => Err(error),
        };

        let mut state = state.borrow_mut();
        if !state.load_generation.is_current(ticket) {
            return;
        }
        match result {
            Ok(()) => {
                state.load_message = None;
                if let Err(error) = selects.sync_scene(&state.scene) {
                    log::warn!("Update playback controls: {error:?}");
                }
            }
            Err(error) => {
                log::warn!("Load {name:?}: {error}");
                state.load_message = Some(format!("Could not load {name}. {error}"));
                if let Err(error) = selects.sync_example(&state.scene) {
                    log::warn!("Restore example selection: {error:?}");
                }
            }
        }
        state.update_status();
        sync_frames(&mut state);
    });
}

async fn mount_scene(state: &Viewer, ticket: u64, scene: Scene) -> Result<(), String> {
    loop {
        let (device, upload) = {
            let mut state = state.borrow_mut();
            if !state.load_generation.is_current(ticket) {
                return Ok(());
            }
            let GraphicsState::Ready(graphics) = &state.graphics else {
                state.set_scene(scene);
                return Ok(());
            };
            (
                graphics.gpu.device.clone(),
                scene.bundle.upload_textures(&graphics.gpu),
            )
        };
        let textures = upload.await;
        let mut state = state.borrow_mut();
        if !state.load_generation.is_current(ticket) {
            return Ok(());
        }
        if let GraphicsState::Ready(graphics) = &mut state.graphics
            && graphics.gpu.device == device
        {
            // Keep both the previous scene and its bindings on any page failure.
            let textures = textures.map_err(|error| format!("Texture upload failed. {error}"))?;
            graphics.textures = Some(textures);
            state.set_scene(scene);
            return Ok(());
        }
    }
}

const EMPTY_METRICS: &str = "— FPS · — draws · — vertices";

pub(super) struct Telemetry {
    backend: Element,
    metrics: Element,
    last_frame: Option<f64>,
    frame_ms: Option<f64>,
    last_update: Option<f64>,
}

impl Telemetry {
    pub(super) fn new(document: &Document) -> Result<Self, JsValue> {
        Ok(Self {
            backend: element_by_id(document, "telemetry-backend")?,
            metrics: element_by_id(document, "telemetry-metrics")?,
            last_frame: None,
            frame_ms: None,
            last_update: None,
        })
    }

    pub(super) fn update_backend(&self, graphics: &GraphicsState) {
        let (label, style) = match graphics {
            GraphicsState::Connecting => ("Connecting…", "connecting"),
            GraphicsState::Failed => ("Unavailable", "unavailable"),
            GraphicsState::Ready(graphics) => (
                backend_name(graphics.gpu.backend),
                match graphics.gpu.backend {
                    Backend::WebGpu => "webgpu",
                    Backend::WebGl2 => "webgl2",
                },
            ),
        };
        self.backend.set_text_content(Some(label));
        if let Err(error) = self.backend.set_attribute("data-backend", style) {
            log::warn!("Set backend indicator: {error:?}");
        }
    }

    pub(super) fn record_frame(&mut self, timestamp: f64, stats: FrameStats) {
        if let Some(last) = self.last_frame.replace(timestamp) {
            let elapsed = timestamp - last;
            if elapsed > 0.0 && elapsed <= 1000.0 {
                self.frame_ms = Some(
                    self.frame_ms
                        .map_or(elapsed, |ms| ms + 0.15 * (elapsed - ms)),
                );
            } else if elapsed > 1000.0 {
                self.frame_ms = None;
            }
        }
        if self
            .last_update
            .is_none_or(|last| timestamp - last >= 250.0)
        {
            self.last_update = Some(timestamp);
            let fps = self
                .frame_ms
                .map_or_else(|| "—".to_owned(), |ms| format!("{:.0}", 1000.0 / ms));
            let draws = if stats.draw_calls == 1 {
                "draw"
            } else {
                "draws"
            };
            let vertices = if stats.vertices == 1 {
                "vertex"
            } else {
                "vertices"
            };
            self.metrics.set_text_content(Some(&format!(
                "{fps} FPS · {} {draws} · {} {vertices}",
                stats.draw_calls, stats.vertices,
            )));
        }
    }

    fn reset_metrics(&mut self) {
        self.last_frame = None;
        self.frame_ms = None;
        if self.last_update.take().is_some() {
            self.metrics.set_text_content(Some(EMPTY_METRICS));
        }
    }
}

pub(super) struct Frames {
    callback: Closure<dyn FnMut(f64)>,
    pending: Option<i32>,
}

pub(super) fn install_frames(state: &Viewer) {
    let viewer = Rc::downgrade(state);
    let callback = Closure::new(move |timestamp| {
        let Some(viewer) = viewer.upgrade() else {
            return;
        };
        let retry = {
            let mut state = viewer.borrow_mut();
            if let Some(frames) = &mut state.frames {
                frames.pending = None;
            }
            state.frame(timestamp)
        };
        if let Some((backend, can_retry)) = retry {
            connect_graphics(&viewer, backend, can_retry);
        }
        sync_frames(&mut viewer.borrow_mut());
    });
    state.borrow_mut().frames = Some(Frames {
        callback,
        pending: None,
    });
}

pub(super) fn sync_frames(state: &mut WebState) {
    let Some(frames) = &mut state.frames else {
        return;
    };
    if !matches!(&state.graphics, GraphicsState::Ready(graphics) if graphics.textures.is_some()) {
        state.telemetry.reset_metrics();
        if let Some(id) = frames.pending.take()
            && let Err(error) = state.window.cancel_animation_frame(id)
        {
            log::warn!("Cancel animation frame: {error:?}");
        }
    } else if frames.pending.is_none() {
        match state
            .window
            .request_animation_frame(frames.callback.as_ref().unchecked_ref())
        {
            Ok(id) => frames.pending = Some(id),
            Err(error) => {
                log::error!("Schedule animation frame: {error:?}");
                show_status(
                    &state.status,
                    Some("The browser stopped scheduling frames. Reload to resume."),
                );
            }
        }
    }
}

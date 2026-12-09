use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Document, Event, EventTarget, HtmlButtonElement, HtmlInputElement, HtmlOptionElement,
    HtmlSelectElement, HtmlSpanElement,
};

use super::assets::{Bundle, Scene};
use super::{GraphicsState, WebState, connect_graphics, show_status};
use crate::viewer::{DEMO_NAME, ExampleSource, select_example};

type Viewer = Rc<RefCell<WebState>>;

pub(super) fn element_by_id<T: JsCast>(document: &Document, id: &str) -> Result<T, JsValue> {
    document
        .get_element_by_id(id)
        .and_then(|element| element.dyn_into().ok())
        .ok_or_else(|| JsValue::from_str(&format!("Missing or invalid element #{id}")))
}

fn on(
    target: &EventTarget,
    event: &str,
    callback: impl FnMut(Event) + 'static,
) -> Result<(), JsValue> {
    let handler = Closure::new(callback);
    target.add_event_listener_with_callback(event, handler.as_ref().unchecked_ref())?;
    handler.forget();
    Ok(())
}

#[derive(Clone)]
pub(super) struct Selects {
    document: Document,
    example: HtmlSelectElement,
    animation: HtmlSelectElement,
    skin: HtmlSelectElement,
}

impl Selects {
    fn sync_scene(&self, scene: &Scene) -> Result<(), JsValue> {
        self.example.set_value(scene.name());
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
            let option: HtmlOptionElement = self.document.create_element("option")?.dyn_into()?;
            option.set_value(value);
            option.set_text(label);
            select.append_child(&option)?;
        }
        select.set_value(selected);
        Ok(())
    }
}

pub(super) fn install(document: &Document, state: &Viewer) -> Result<Selects, JsValue> {
    let play: HtmlButtonElement = element_by_id(document, "btn-play")?;
    let restart: HtmlButtonElement = element_by_id(document, "btn-restart")?;
    let fit: HtmlButtonElement = element_by_id(document, "btn-fit")?;
    let speed: HtmlInputElement = element_by_id(document, "speed")?;
    let speed_value: HtmlSpanElement = element_by_id(document, "speed-value")?;
    let selects = Selects {
        document: document.clone(),
        example: element_by_id(document, "example")?,
        animation: element_by_id(document, "anim")?,
        skin: element_by_id(document, "skin")?,
    };
    {
        let state = state.borrow();
        let entries = state
            .manifest
            .as_ref()
            .map_or(&[][..], |manifest| &manifest.examples);
        let entries = entries
            .iter()
            .map(|entry| (entry.name.as_str(), entry.name.as_str()));
        selects.populate(
            &selects.example,
            std::iter::once((DEMO_NAME, DEMO_NAME)).chain(entries),
            state.scene.name(),
        )?;
        selects.sync_scene(&state.scene)?;
    }
    let viewer = Rc::clone(state);
    let button = play.clone();
    on(&play, "click", move |_| {
        let mut state = viewer.borrow_mut();
        state.paused = !state.paused;
        state.last_timestamp = None;
        button.set_inner_text(if state.paused { "Play" } else { "Pause" });
    })?;
    let viewer = Rc::clone(state);
    on(&restart, "click", move |_| {
        change_scene(&viewer, Scene::restart)
    })?;
    let viewer = Rc::clone(state);
    on(&fit, "click", move |_| viewer.borrow_mut().refit())?;
    let viewer = Rc::clone(state);
    let input = speed.clone();
    on(&speed, "input", move |_| {
        let value = input.value_as_number().clamp(0.0, 2.0);
        if value.is_finite() {
            speed_value.set_inner_text(&format!("{value:.2}"));
            viewer.borrow_mut().speed = value as f32;
        }
    })?;
    let viewer = Rc::clone(state);
    let select = selects.animation.clone();
    on(&selects.animation, "change", move |_| {
        change_scene(&viewer, |scene| scene.set_animation(&select.value()))
    })?;
    let viewer = Rc::clone(state);
    let select = selects.skin.clone();
    on(&selects.skin, "change", move |_| {
        change_scene(&viewer, |scene| scene.set_skin(&select.value()))
    })?;
    let select = selects.example.clone();
    let viewer = Rc::clone(state);
    let controls = selects.clone();
    on(&select, "change", move |_| {
        let selected = select_example(
            viewer.borrow().manifest.as_ref(),
            Some(&controls.example.value()),
        );
        load_example(&viewer, controls.clone(), selected, None, None);
    })?;
    Ok(selects)
}

fn change_scene(state: &Viewer, change: impl FnOnce(&mut Scene) -> Result<(), String>) {
    let mut state = state.borrow_mut();
    match change(&mut state.scene) {
        Ok(()) => state.refit(),
        Err(error) => log::warn!("Change playback: {error}"),
    }
}

pub(super) fn load_example(
    state: &Viewer,
    selects: Selects,
    selected: Result<ExampleSource, String>,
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
            selects.example.set_value(viewer.scene.name());
            return;
        }
    };
    let name = match &source {
        ExampleSource::Demo => DEMO_NAME.to_owned(),
        ExampleSource::Export { name, .. } => name.clone(),
    };
    selects.example.set_value(&name);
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
            ExampleSource::Demo => Bundle::demo(),
            ExampleSource::Export {
                name,
                skeleton,
                atlas,
            } => Bundle::fetch(&window, name, &skeleton, &atlas, &is_current).await,
        };
        if !is_current() {
            return;
        }
        let result = result.and_then(|bundle| {
            Scene::new(bundle, requested_anim.as_deref(), requested_skin.as_deref())
        });
        let result = match result {
            Ok(scene) => mount_example(&state, ticket, scene).await,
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
                log::warn!("Load example {name:?}: {error}");
                state.load_message = Some(format!(
                    "Could not load {name:?}: {error}. Select an example to try again."
                ));
                selects.example.set_value(state.scene.name());
            }
        }
        state.update_status();
        sync_frames(&mut state);
    });
}

async fn mount_example(state: &Viewer, ticket: u64, scene: Scene) -> Result<(), String> {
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
            graphics.textures = Some(textures?);
            state.set_scene(scene);
            return Ok(());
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

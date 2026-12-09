use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Document, Event, EventTarget, HtmlButtonElement, HtmlInputElement, HtmlOptionElement,
    HtmlSelectElement, HtmlSpanElement,
};

use super::assets::{Bundle, DEMO_NAME, Scene};
use super::{WebState, connect_graphics, show_status};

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
struct Selects {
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

pub(super) fn install(document: &Document, state: &Viewer) -> Result<(), JsValue> {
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
        let include_demo = state
            .manifest
            .as_ref()
            .is_none_or(|manifest| manifest.find(DEMO_NAME).is_none());
        selects.populate(
            &selects.example,
            entries.chain(include_demo.then_some((DEMO_NAME, DEMO_NAME))),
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
    on(&select, "change", move |_| {
        load_example(&viewer, selects.clone())
    })?;
    Ok(())
}

fn change_scene(state: &Viewer, change: impl FnOnce(&mut Scene) -> Result<(), String>) {
    let mut state = state.borrow_mut();
    match change(&mut state.scene) {
        Ok(()) => state.refit(),
        Err(error) => log::warn!("Change playback: {error}"),
    }
}

fn load_example(state: &Viewer, selects: Selects) {
    let name = selects.example.value();
    let mut viewer = state.borrow_mut();
    let urls = viewer
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.find(&name).map(|entry| manifest.urls(entry)));
    let ticket = viewer.load_generation.begin();
    viewer.load_message = Some(format!("Loading {name}…"));
    viewer.update_status();
    let window = viewer.window.clone();
    let state = Rc::clone(state);
    spawn_local(async move {
        let result = if let Some((skeleton, atlas)) = urls {
            Bundle::fetch(&window, name.clone(), &skeleton, &atlas).await
        } else {
            Bundle::demo()
        }
        .and_then(|bundle| Scene::new(bundle, None, None));

        let mut state = state.borrow_mut();
        if !state.load_generation.is_current(ticket) {
            return;
        }
        match result.and_then(|scene| state.set_scene(scene)) {
            Ok(()) => {
                state.load_message = None;
                if let Err(error) = selects.sync_scene(&state.scene) {
                    log::warn!("Update playback controls: {error:?}");
                }
            }
            Err(error) => {
                log::warn!("Load example {name:?}: {error}");
                state.load_message = Some(format!(
                    "Could not load {name}. Select an example to try again."
                ));
                selects.example.set_value(state.scene.name());
            }
        }
        state.update_status();
    });
}

pub(super) fn start_frames(state: &Viewer) -> Result<(), JsValue> {
    type AnimationFrame = Closure<dyn FnMut(f64)>;
    let callback = Rc::new(RefCell::new(None::<AnimationFrame>));
    let next_frame = Rc::clone(&callback);
    let viewer = Rc::clone(state);
    let window = state.borrow().window.clone();
    let next_window = window.clone();
    *callback.borrow_mut() = Some(Closure::new(move |timestamp| {
        let retry = viewer.borrow_mut().frame(timestamp);
        if let Some((backend, can_retry)) = retry {
            connect_graphics(&viewer, backend, can_retry);
        }
        if let Some(callback) = next_frame.borrow().as_ref()
            && let Err(error) =
                next_window.request_animation_frame(callback.as_ref().unchecked_ref())
        {
            log::error!("Schedule animation frame: {error:?}");
            show_status(
                &viewer.borrow().status,
                Some("The browser stopped scheduling frames. Reload to resume."),
            );
        }
    }));
    let callback = callback.borrow();
    if let Some(callback) = callback.as_ref() {
        window.request_animation_frame(callback.as_ref().unchecked_ref())?;
    }
    Ok(())
}

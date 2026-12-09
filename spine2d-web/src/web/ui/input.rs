use std::cell::Cell;
use std::rc::Rc;

use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{
    AddEventListenerOptions, DataTransfer, Document, DragEvent, Element, Event, File, FileList,
    HtmlButtonElement, HtmlInputElement, PointerEvent, WheelEvent,
};

use super::{LoadSource, Selects, Viewer, element_by_id, load_scene, on};

#[derive(Clone, Copy)]
struct PanDrag {
    pointer: i32,
    x: f32,
    y: f32,
}

pub(super) fn install_camera(stage: &Element, state: &Viewer) -> Result<(), JsValue> {
    // The stage and its pointer capture survive canvas replacement during graphics recovery.
    let drag = Rc::new(Cell::new(None::<PanDrag>));
    let active = Rc::clone(&drag);
    let capture = stage.clone();
    on(stage, "pointerdown", move |event: PointerEvent| {
        if event.button() != 0 || !event.is_primary() || active.get().is_some() {
            return;
        }
        let pointer = event.pointer_id();
        if let Err(error) = capture.set_pointer_capture(pointer) {
            log::warn!("Capture camera pointer: {error:?}");
            return;
        }
        active.set(Some(PanDrag {
            pointer,
            x: event.client_x() as f32,
            y: event.client_y() as f32,
        }));
        if let Err(error) = capture.set_attribute("data-panning", "") {
            log::warn!("Set pan cursor: {error:?}");
        }
    })?;

    let active = Rc::clone(&drag);
    let viewport = stage.clone();
    let viewer = Rc::clone(state);
    on(stage, "pointermove", move |event: PointerEvent| {
        let Some(previous) = active
            .get()
            .filter(|drag| drag.pointer == event.pointer_id())
        else {
            return;
        };
        let x = event.client_x() as f32;
        let y = event.client_y() as f32;
        active.set(Some(PanDrag { x, y, ..previous }));
        viewer.borrow_mut().camera.pan_by_pixels(
            x - previous.x,
            y - previous.y,
            viewport.client_width() as f32,
            viewport.client_height() as f32,
        );
    })?;

    for event in ["pointerup", "pointercancel", "lostpointercapture"] {
        let active = Rc::clone(&drag);
        let viewport = stage.clone();
        on(stage, event, move |event: PointerEvent| {
            if active
                .get()
                .is_some_and(|drag| drag.pointer == event.pointer_id())
            {
                active.set(None);
                if let Err(error) = viewport.remove_attribute("data-panning") {
                    log::warn!("Restore pan cursor: {error:?}");
                }
            }
        })?;
    }

    let viewport = stage.clone();
    let viewer = Rc::clone(state);
    let wheel = Closure::<dyn FnMut(WheelEvent)>::new(move |event: WheelEvent| {
        event.prevent_default();
        let rect = viewport.get_bounding_client_rect();
        let unit = match event.delta_mode() {
            WheelEvent::DOM_DELTA_LINE => 16.0,
            WheelEvent::DOM_DELTA_PAGE => rect.height(),
            _ => 1.0,
        };
        let factor = (-0.0015 * event.delta_y() * unit).clamp(-4.0, 4.0).exp();
        viewer.borrow_mut().camera.zoom_at(
            (f64::from(event.client_x()) - rect.left()) as f32,
            (f64::from(event.client_y()) - rect.top()) as f32,
            rect.width() as f32,
            rect.height() as f32,
            factor as f32,
        );
    });
    let options = AddEventListenerOptions::new();
    options.set_passive(false);
    stage.add_event_listener_with_callback_and_add_event_listener_options(
        "wheel",
        wheel.into_js_value().unchecked_ref(),
        &options,
    )?;

    let viewer = Rc::clone(state);
    on(stage, "dblclick", move |_: Event| {
        viewer.borrow_mut().refit()
    })
}

pub(super) fn install_files(
    document: &Document,
    state: &Viewer,
    selects: &Selects,
) -> Result<(), JsValue> {
    let open: HtmlButtonElement = element_by_id(document, "btn-open")?;
    let input: HtmlInputElement = element_by_id(document, "file-input")?;
    let overlay: Element = element_by_id(document, "drop-overlay")?;
    let window = state.borrow().window.clone();

    let picker = input.clone();
    on(&open, "click", move |_: Event| picker.click())?;
    let picker = input.clone();
    let viewer = Rc::clone(state);
    let controls = selects.clone();
    on(&input, "change", move |_: Event| {
        let files = selected_files(picker.files());
        // Let the picker emit change again if the same files are edited and reopened.
        picker.set_value("");
        if !files.is_empty() {
            load_scene(
                &viewer,
                controls.clone(),
                Ok(LoadSource::Local(files)),
                None,
                None,
            );
        }
    })?;

    // Moving between DOM descendants produces nested enter/leave events.
    let depth = Rc::new(Cell::new(0_u32));
    let enters = Rc::clone(&depth);
    let drop_overlay = overlay.clone();
    on(&window, "dragenter", move |event: DragEvent| {
        if file_transfer(&event).is_some() {
            event.prevent_default();
            let previous = enters.get();
            enters.set(previous.saturating_add(1));
            if previous == 0 {
                show_drop_overlay(&drop_overlay, true);
            }
        }
    })?;
    on(&window, "dragover", move |event: DragEvent| {
        if let Some(transfer) = file_transfer(&event) {
            event.prevent_default();
            transfer.set_drop_effect("copy");
        }
    })?;
    let leaves = Rc::clone(&depth);
    let drop_overlay = overlay.clone();
    on(&window, "dragleave", move |_: DragEvent| {
        let previous = leaves.get();
        if previous > 0 {
            leaves.set(previous - 1);
            if previous == 1 {
                show_drop_overlay(&drop_overlay, false);
            }
        }
    })?;
    let viewer = Rc::clone(state);
    let controls = selects.clone();
    on(&window, "drop", move |event: DragEvent| {
        let was_dragging_files = depth.replace(0) > 0;
        if was_dragging_files || file_transfer(&event).is_some() {
            event.prevent_default();
            show_drop_overlay(&overlay, false);
            let files = selected_files(event.data_transfer().and_then(|transfer| transfer.files()));
            load_scene(
                &viewer,
                controls.clone(),
                Ok(LoadSource::Local(files)),
                None,
                None,
            );
        }
    })
}

fn file_transfer(event: &DragEvent) -> Option<DataTransfer> {
    event.data_transfer().filter(|transfer| {
        transfer
            .types()
            .iter()
            .any(|kind| kind.as_string().as_deref() == Some("Files"))
    })
}

fn selected_files(list: Option<FileList>) -> Vec<File> {
    list.map_or_else(Vec::new, |list| {
        (0..list.length())
            .filter_map(|index| list.get(index))
            .collect()
    })
}

fn show_drop_overlay(overlay: &Element, visible: bool) {
    if let Err(error) = overlay.toggle_attribute_with_force("hidden", !visible) {
        log::warn!("Update drop overlay: {error:?}");
    }
}

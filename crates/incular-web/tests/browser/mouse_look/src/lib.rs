use incular_core::{Color, Size};
use incular_platform::CursorGrabMode;
use incular_runtime::{Application, Runtime, WindowHandle};
use incular_widgets::{Listener, Widget};
use serde_json::json;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static HANDLE: RefCell<Option<WindowHandle>> = const { RefCell::new(None) };
    static REQUEST: RefCell<Option<CursorGrabMode>> = const { RefCell::new(None) };
}
fn trace(row: serde_json::Value) {
    let trace = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("trace")
        .unwrap();
    trace.set_text_content(Some(&format!(
        "{}{}\n",
        trace.text_content().unwrap_or_default(),
        row
    )));
}
fn request(mode: CursorGrabMode) {
    HANDLE.with_borrow(|slot| {
        let handle = slot.as_ref().unwrap();
        match handle.set_cursor_grab(mode) {
            Ok(request) => wasm_bindgen_futures::spawn_local(async move {
                let result = request.await;
                trace(json!({"kind":"result","mode":format!("{mode:?}"),"ok":result.is_ok(),"error":result.err().map(|e|format!("{:?}",e.kind()))}));
            }),
            Err(error) => trace(json!({"kind":"enqueue-error","error":format!("{error:?}")})),
        }
    });
}
#[wasm_bindgen]
pub fn lock_without_gesture() {
    request(CursorGrabMode::Locked);
}
#[wasm_bindgen]
pub fn arm_lock() {
    REQUEST.with_borrow_mut(|slot| *slot = Some(CursorGrabMode::Locked));
}
#[wasm_bindgen]
pub fn unlock() {
    request(CursorGrabMode::None);
}
#[wasm_bindgen]
pub fn close_window() {
    HANDLE.with_borrow(|slot| {
        let _ = slot.as_ref().unwrap().close();
    });
}

#[wasm_bindgen(start)]
pub fn start() {
    let listener = Listener::new(Widget::box_(
        Size::new(600., 450.),
        Color::rgba(30, 150, 74, 255),
    ))
    .on_pointer_down(|event| trace(json!({"kind":"down","pointerKind":format!("{:?}",event.kind)})))
    .on_pointer_up(|event| {
        trace(json!({"kind":"up","pointerKind":format!("{:?}",event.kind)}));
        if event.kind == incular_core::PointerDeviceKind::Mouse {
            if let Some(mode) = REQUEST.with_borrow_mut(|slot| slot.take()) {
                request(mode);
            }
        }
    })
    .on_pointer_move(|event| {
        trace(json!({"kind":"ordinary","pointerKind":format!("{:?}",event.kind)}))
    })
    .on_pointer_hover(|event| {
        trace(json!({"kind":"ordinary","pointerKind":format!("{:?}",event.kind)}))
    });
    let runtime = Runtime::new(listener.into()).unwrap();
    let mut application = Application::from_runtime(runtime, |_| {});
    let handle = application
        .window_handle(application.primary_window())
        .unwrap();
    HANDLE.with_borrow_mut(|slot| *slot = Some(handle));
    application.on_relative_mouse_motion(|window,motion| trace(json!({"kind":"relative","window":window.to_string(),"device":motion.device,"x":motion.delta_x,"y":motion.delta_y})));
    incular_web::run_application_in(
        application,
        incular_web::CanvasTarget::Element("app".into()),
    )
    .unwrap();
}

// Runs the same production DOM adapter with a real textarea, using Runtime
// to settle frames without creating a GPU surface in headless Chromium.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::{Runtime, Signal};
use incular_semantics::{SemanticAction, SemanticActionKind};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Builder, Column, ContextMenuButtonType, EditableText, FocusNode, SizedBox, Widget,
};
use wasm_bindgen::prelude::*;
use winit::window::WindowId;

#[allow(dead_code)] // No Winit surface/event loop in this fixture.
#[path = "../../../../crates/incular-web/src/text_input.rs"]
mod text_input;

#[allow(dead_code)] // Only the production clipboard backend is needed here.
#[path = "../../../../crates/incular-web/src/clipboard.rs"]
mod clipboard;

struct CustomMenuEnabled;

impl incular_platform::BrowserSelection for CustomMenuEnabled {
    fn menu_enabled(&self) -> bool {
        false
    }
    fn select_text(&mut self, _: &str, _: Offset) {}
    fn clear(&mut self) {}
}

fn wake_host() {} // The test pumps the UI turn after each real DOM event.
mod page_events {
    pub(super) fn forward_traversal_key(
        _: &web_sys::KeyboardEvent,
        _: &web_sys::HtmlCanvasElement,
    ) -> bool {
        false // This probe exercises the text-input adapter, not Tab handoff.
    }
}

mod semantics {
    pub(super) fn is_semantics_element(_: &web_sys::EventTarget) -> bool {
        false // The fixture has no separate accessibility DOM.
    }
}

struct Fixture {
    runtime: Runtime,
    canvas: web_sys::HtmlCanvasElement,
    text: TextEditingController,
    focus: FocusNode,
    other_text: TextEditingController,
    other_focus: FocusNode,
    read_only: Signal<bool>,
    obscure: Signal<bool>,
    menu_has_paste: Rc<Cell<bool>>,
}

thread_local! {
    static FIXTURE: RefCell<Option<Fixture>> = const { RefCell::new(None) };
}

#[wasm_bindgen]
pub fn mount() -> Result<(), JsValue> {
    let text = TextEditingController::with_text("Lorem ipsum dolor sit amet");
    let focus = FocusNode::new();
    let other_text = TextEditingController::with_text("Second");
    let other_focus = FocusNode::new();
    let read_only = Signal::new(true);
    let obscure = Signal::new(false);
    let menu_has_paste = Rc::new(Cell::new(false));
    let root = Builder::new({
        let (text, focus, read_only, obscure) = (
            text.clone(),
            focus.clone(),
            read_only.clone(),
            obscure.clone(),
        );
        let menu_has_paste = menu_has_paste.clone();
        move |_| {
            let menu_has_paste = menu_has_paste.clone();
            Widget::from(
                EditableText::new(text.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .size(Size::new(320., 40.))
                    .context_menu_builder(move |_, menu| {
                        menu_has_paste.set(
                            menu.button_items
                                .iter()
                                .any(|item| item.button_type() == ContextMenuButtonType::Paste),
                        );
                        SizedBox::shrink().into()
                    })
                    .read_only(read_only.get())
                    .obscure_text(obscure.get()),
            )
        }
    });
    let second = EditableText::new(other_text.clone())
        .focus_node(other_focus.clone())
        .text_direction(TextDirection::Ltr)
        .size(Size::new(320., 40.));
    let scene = Column::new([Widget::from(root), Widget::from(second)]);
    let mut runtime =
        Runtime::new(scene.into()).map_err(|error| JsValue::from_str(&error.to_string()))?;
    runtime.set_clipboard(Box::new(clipboard::PageClipboard));
    let canvas = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("surface")
        .unwrap()
        .dyn_into::<web_sys::HtmlCanvasElement>()?;
    FIXTURE.set(Some(Fixture {
        runtime,
        canvas,
        text,
        focus,
        other_text,
        other_focus,
        read_only,
        obscure,
        menu_has_paste,
    }));
    pump()
}

#[wasm_bindgen]
pub fn pump() -> Result<(), JsValue> {
    FIXTURE.with_borrow_mut(|fixture| {
        let fixture = fixture.as_mut().unwrap();
        for (_, event) in text_input::take_events() {
            let _ = fixture.runtime.handle_platform_event(event);
        }
        fixture
            .runtime
            .run_frame(Constraints::tight(Size::new(320., 200.)))
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        for command in fixture.runtime.take_text_input_commands() {
            text_input::apply_to_canvas(WindowId::dummy(), fixture.canvas.clone(), &command);
        }
        Ok(())
    })
}

#[wasm_bindgen]
pub fn click() {
    FIXTURE.with_borrow_mut(|fixture| {
        let runtime = &mut fixture.as_mut().unwrap().runtime;
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(4., 8.),
            });
        }
    });
}

#[wasm_bindgen]
pub fn snapshot() -> String {
    FIXTURE.with_borrow(|fixture| {
        let current = fixture.as_ref().unwrap();
        let selection = current.text.selection();
        format!(
            "{}|{}:{}|{}",
            current.text.text(),
            selection.base,
            selection.extent,
            current.focus.has_primary_focus()
        )
    })
}

#[wasm_bindgen]
pub fn select_first_five() {
    FIXTURE.with_borrow(|current| {
        current
            .as_ref()
            .unwrap()
            .text
            .set_selection(TextSelection::new(0, 5))
    });
}

#[wasm_bindgen]
pub fn set_read_only(read_only: bool) {
    FIXTURE.with_borrow(|current| current.as_ref().unwrap().read_only.set(read_only));
}

#[wasm_bindgen]
pub fn obscure_read_only() {
    FIXTURE.with_borrow(|current| {
        let current = current.as_ref().unwrap();
        current.read_only.set(true);
        current.obscure.set(true);
    });
}

#[wasm_bindgen]
pub fn offers_semantic_paste() -> bool {
    FIXTURE.with_borrow(|current| {
        let runtime = &current.as_ref().unwrap().runtime;
        runtime
            .focused_element()
            .and_then(|field| runtime.tree().semantic_node_for_element(field))
            .and_then(|node| runtime.tree().semantics().node(node))
            .is_some_and(|node| node.actions.contains(&SemanticActionKind::Paste))
    })
}

#[wasm_bindgen]
pub fn show_custom_toolbar() -> bool {
    FIXTURE.with_borrow_mut(|current| {
        let runtime = &mut current.as_mut().unwrap().runtime;
        runtime.set_browser_selection(Box::new(CustomMenuEnabled));
        runtime
            .focused_element()
            .is_some_and(|field| runtime.show_editable_text_toolbar(field))
    })
}

#[wasm_bindgen]
pub fn toolbar_has_paste() -> bool {
    FIXTURE.with_borrow(|current| current.as_ref().unwrap().menu_has_paste.get())
}

#[wasm_bindgen]
pub fn semantic_paste() -> bool {
    FIXTURE.with_borrow_mut(|current| {
        let runtime = &mut current.as_mut().unwrap().runtime;
        runtime
            .focused_element()
            .and_then(|field| runtime.tree().semantic_node_for_element(field))
            .is_some_and(|node| runtime.dispatch_semantic_action(node, SemanticAction::Paste))
    })
}

#[wasm_bindgen]
pub fn focus_other_before_draining() -> Result<(), JsValue> {
    FIXTURE.with_borrow_mut(|fixture| {
        let fixture = fixture.as_mut().unwrap();
        fixture.other_focus.request_focus();
        fixture
            .runtime
            .run_frame(Constraints::tight(Size::new(320., 200.)))
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        assert!(fixture.other_focus.has_primary_focus());
        Ok(())
    })
}

#[wasm_bindgen]
pub fn other_snapshot() -> String {
    FIXTURE.with_borrow(|fixture| {
        let fixture = fixture.as_ref().unwrap();
        format!(
            "{}|{}",
            fixture.other_text.text(),
            fixture.other_focus.has_primary_focus()
        )
    })
}

/// The browser host must not send a UIKit menu request, even if a mounted
/// widget advertises iOS and a system-menu capability in its media data.
#[wasm_bindgen]
pub fn rejects_ios_system_menu() -> Result<(), JsValue> {
    use incular_config::{RuntimeEnvironment, TargetPlatform};
    use incular_platform::CheckedSystemContextMenuError;
    use incular_widgets::MediaQuery;

    let text = TextEditingController::with_text("one two three");
    let editor = EditableText::new(text.clone()).text_direction(TextDirection::Ltr);
    let mut runtime = Runtime::new(
        MediaQuery::new(
            RuntimeEnvironment {
                supports_showing_system_context_menu: true,
                ..Default::default()
            },
            editor,
        )
        .into(),
    )
    .map_err(|error| JsValue::from_str(&error.to_string()))?;
    runtime.set_text_target_platform(TargetPlatform::Ios);
    let constraints = Constraints::tight(Size::new(320., 40.));
    runtime
        .run_frame(constraints)
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(8., 8.),
        });
    }
    runtime
        .run_frame(constraints)
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
    let focus = runtime
        .focused_element()
        .ok_or_else(|| JsValue::from_str("the browser probe must focus its mounted editor"))?;
    let client = runtime
        .flutter_text_input_configuration()
        .ok_or_else(|| JsValue::from_str("the focused browser editor must have an input client"))?
        .0;
    let selection = TextSelection::new(0, 3);
    text.set_selection(selection);
    if !matches!(
        runtime.show_mounted_system_context_menu(),
        Err(CheckedSystemContextMenuError::Unsupported)
    ) || !runtime.take_system_context_menu_commands().is_empty()
        || runtime.focused_element() != Some(focus)
        || runtime
            .flutter_text_input_configuration()
            .map(|value| value.0)
            != Some(client)
        || text.selection() != selection
    {
        return Err(JsValue::from_str(
            "the browser menu guard must leave selection, focus and input intact and send no command",
        ));
    }
    Ok(())
}

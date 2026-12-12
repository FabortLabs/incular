use std::{
    cell::RefCell,
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_config::Constraints;
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, Offset, PointerDeviceKind,
    PointerPhase, SECONDARY_POINTER_BUTTON, Size,
};
use incular_platform::{
    BrowserContextMenu, ClipboardError, DomBrowserSelection, DomContextMenuMessenger,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{SelectionChangedCause, TextEditingController, TextSelection};
use incular_widgets::{
    ContextMenuButtonItem, ContextMenuButtonType, EditableText, SizedBox, TextDirection, Widget,
    internal::Key,
};
use wasm_bindgen::prelude::*;

#[path = "../../../../crates/incular-web/src/clipboard.rs"]
mod clipboard;

#[wasm_bindgen]
pub struct EditorClipboardProbe {
    runtime: Runtime,
    browser_menu: BrowserContextMenu<DomContextMenuMessenger>,
    editor: TextEditingController,
    paste: Rc<RefCell<Option<ContextMenuButtonItem>>>,
    paste_error: Rc<RefCell<Option<String>>>,
}

#[wasm_bindgen]
impl EditorClipboardProbe {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: web_sys::Element) -> Self {
        clipboard::install();
        let editor = TextEditingController::with_text("page-old");
        let paste = Rc::new(RefCell::new(None));
        let widget = Widget::from(
            EditableText::new(editor.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(300., 40.))
                .context_menu_builder({
                    let paste = paste.clone();
                    move |_, menu| {
                        *paste.borrow_mut() = menu
                            .button_items
                            .iter()
                            .find(|item| item.button_type() == ContextMenuButtonType::Paste)
                            .cloned();
                        Widget::from(SizedBox::square(8.)).with_key("editor toolbar")
                    }
                }),
        );
        let paste_error = Rc::new(RefCell::new(None));
        let mut this = Self {
            runtime: Runtime::new(widget).unwrap(),
            browser_menu: BrowserContextMenu::new(DomContextMenuMessenger::new(
                canvas.clone().into(),
            )),
            editor,
            paste,
            paste_error: paste_error.clone(),
        };
        this.runtime.observe_editor_clipboard_error(move |report| {
            if let ClipboardError::Platform { code, .. } = &report.error {
                *paste_error.borrow_mut() = Some(code.clone());
            }
        });
        this.runtime
            .set_browser_selection(Box::new(DomBrowserSelection::new(canvas)));
        this.runtime
            .set_clipboard(Box::new(clipboard::PageClipboard));
        this.runtime
            .set_text_shortcut_platform(TextShortcutPlatform::Windows);
        this.frame();
        this
    }

    pub fn set_browser_menu_enabled(&mut self, enabled: bool) {
        fn finish<T>(task: impl Future<Output = T>) -> T {
            match pin!(task).poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(value) => value,
                Poll::Pending => panic!("the DOM channel should reply immediately"),
            }
        }
        if enabled {
            finish(self.browser_menu.enable_context_menu()).unwrap();
        } else {
            finish(self.browser_menu.disable_context_menu()).unwrap();
        }
    }

    pub fn focus_editor(&mut self) {
        let field = self.runtime.tree().text_field_elements().next().unwrap();
        if self.runtime.focused_element() != Some(field) {
            assert!(self.runtime.request_text_input_focus_for(field));
        }
        self.frame();
    }

    pub fn set_text(&mut self, text: String) {
        self.editor.set_text(text);
        self.editor
            .set_selection(TextSelection::collapsed(self.editor.text().len()));
        self.frame();
    }

    pub fn show_programmatic_toolbar(&mut self) -> bool {
        let field = self.runtime.tree().text_field_elements().next().unwrap();
        let shown = self.runtime.show_editable_text_toolbar(field);
        self.frame();
        shown
    }

    pub fn hide_programmatic_toolbar(&mut self) {
        let field = self.runtime.tree().text_field_elements().next().unwrap();
        self.runtime.hide_editable_text_toolbar(field, true);
        self.paste.borrow_mut().take();
        self.frame();
    }

    pub fn frame(&mut self) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(300., 40.)))
            .unwrap();
    }

    pub fn copy_seed(&mut self) {
        self.editor.set_text("page-old");
        let field = self.runtime.focused_element().unwrap();
        self.editor.set_selection(TextSelection::new(0, 8));
        assert!(
            self.runtime
                .copy_text_selection(field, SelectionChangedCause::Toolbar)
        );
        self.reset();
    }

    pub fn reset(&mut self) {
        self.editor.set_text(">");
        self.editor.set_selection(TextSelection::collapsed(1));
        self.frame();
    }

    pub fn open_menu(&mut self) -> bool {
        self.paste.borrow_mut().take();
        for (phase, buttons) in [
            (PointerPhase::Down, SECONDARY_POINTER_BUTTON),
            (PointerPhase::Up, 0),
        ] {
            let _ = self.runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 2,
                kind: PointerDeviceKind::Mouse,
                buttons,
                button: Some(SECONDARY_POINTER_BUTTON),
                sample: Default::default(),
                phase,
                position: Offset::new(10., 10.),
            });
        }
        self.frame();
        self.runtime
            .tree()
            .element_with_key(&Key::from("editor toolbar"))
            .is_some()
    }

    pub fn has_paste(&self) -> bool {
        self.paste.borrow().is_some()
    }

    pub fn press_paste(&mut self) -> bool {
        let Some(paste) = self.paste.borrow_mut().take() else {
            return false;
        };
        paste.press();
        self.frame();
        true
    }

    pub fn hold_key(&self, event: web_sys::KeyboardEvent, target: web_sys::EventTarget) -> bool {
        clipboard::hold_paste_chord(&event, target)
    }

    pub fn replay_paste(&mut self) {
        let key = KeyboardKey::Character("v".to_owned());
        let mut down = KeyboardEvent::key_down(key.clone(), Code::KeyV);
        down.modifiers = Modifiers::CONTROL;
        let mut up = KeyboardEvent::key_up(key, Code::KeyV);
        up.modifiers = Modifiers::CONTROL;
        self.runtime.dispatch_keyboard_event(down);
        self.runtime.dispatch_keyboard_event(up);
        self.frame();
    }

    pub fn error_code(&self) -> Option<String> {
        self.paste_error.borrow().clone()
    }

    pub fn text(&self) -> String {
        self.editor.text()
    }
}

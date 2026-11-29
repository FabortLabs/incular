use incular_config::Constraints;
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{
    FlutterTextSelection, TextEditingController, TextEditingValue, TextRange, TextSelection,
    TextStyle,
};
use incular_widgets::{EditableText, FocusNode, TextDirection};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct EditorArrowProbe {
    runtime: Runtime,
    controller: TextEditingController,
    focus: FocusNode,
}

#[wasm_bindgen]
impl EditorArrowProbe {
    #[wasm_bindgen(constructor)]
    pub fn new(platform: &str, text: String, interactive: bool, font_size: f32) -> Self {
        thread_local! {
            static FONT: std::cell::OnceCell<()> = const { std::cell::OnceCell::new() };
        }
        // Match the normal web host's startup before shaping line edges.
        FONT.with(|font| {
            font.get_or_init(|| {
                incular_text::register_application_font(include_bytes!(
                    "../../../../crates/incular-web/fonts/Inter-Regular.ttf"
                ));
            });
        });
        let platform = match platform {
            "linux" => TextShortcutPlatform::Linux,
            "macOS" => TextShortcutPlatform::MacOs,
            "windows" => TextShortcutPlatform::Windows,
            _ => panic!("unexpected target platform"),
        };
        let controller = TextEditingController::with_text(text);
        assert!(controller.set_flutter_selection_utf16(FlutterTextSelection::new(5, 5)));
        let focus = FocusNode::new();
        let editor = EditableText::new(controller.clone())
            .focus_node(focus.clone())
            .autofocus(true)
            .multiline(true)
            .cursor_width(0.)
            .style(TextStyle::new().font_size(font_size))
            .text_direction(TextDirection::Ltr)
            .enable_interactive_selection(interactive);
        let mut runtime = Runtime::new(editor.into()).unwrap();
        runtime.set_text_shortcut_platform(platform);
        Self::frame_runtime(&mut runtime);
        assert!(focus.has_primary_focus());
        Self {
            runtime,
            controller,
            focus,
        }
    }

    pub fn key(&mut self, key: &str, code: &str, down: bool, shift: bool, alt: bool, meta: bool) {
        assert_eq!(key, code);
        let (key, code) = match code {
            "ArrowUp" => (NamedKey::ArrowUp, Code::ArrowUp),
            "ArrowDown" => (NamedKey::ArrowDown, Code::ArrowDown),
            "ArrowLeft" => (NamedKey::ArrowLeft, Code::ArrowLeft),
            "ArrowRight" => (NamedKey::ArrowRight, Code::ArrowRight),
            "Home" => (NamedKey::Home, Code::Home),
            "End" => (NamedKey::End, Code::End),
            _ => panic!("unexpected key"),
        };
        let mut event = if down {
            KeyboardEvent::key_down(KeyboardKey::Named(key), code)
        } else {
            KeyboardEvent::key_up(KeyboardKey::Named(key), code)
        };
        if shift {
            event.modifiers |= Modifiers::SHIFT;
        }
        if alt {
            event.modifiers |= Modifiers::ALT;
        }
        if meta {
            event.modifiers |= Modifiers::META;
        }
        let _ = self.runtime.handle_input(InputEvent::Key(event));
        Self::frame_runtime(&mut self.runtime);
    }

    pub fn start_composing(&mut self) {
        self.controller.set_value(
            TextEditingValue::new(self.controller.text())
                .with_selection(TextSelection::new(0, 3))
                .with_composing(Some(TextRange::new(0, 3))),
        );
        Self::frame_runtime(&mut self.runtime);
    }

    pub fn composing_unchanged(&self) -> bool {
        self.controller
            .with_value(|value| value.composing == Some(TextRange::new(0, 3)))
    }

    pub fn offsets(&self) -> String {
        let selection = self.controller.flutter_selection();
        format!("{}:{}", selection.base_offset, selection.extent_offset)
    }

    pub fn text(&self) -> String {
        self.controller.text()
    }

    pub fn focused(&self) -> bool {
        self.focus.has_primary_focus()
    }

    fn frame_runtime(runtime: &mut Runtime) {
        runtime
            .run_frame(Constraints::tight(Size::new(201., 200.)))
            .unwrap();
    }
}

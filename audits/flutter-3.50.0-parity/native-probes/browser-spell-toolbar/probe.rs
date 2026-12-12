use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, Locale, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection, TextStyle};
use incular_widgets::{
    EditableText, FocusNode, SizedBox, SpellCheckCallback, SpellCheckConfiguration,
    SpellCheckService, SuggestionSpan,
};
use wasm_bindgen::prelude::*;

struct Checker;

impl SpellCheckService for Checker {
    fn fetch_spell_check_suggestions(&self, _: &Locale, text: &str, done: SpellCheckCallback) {
        assert_eq!(text, "tset test test");
        done(Some(vec![SuggestionSpan::new(
            0..4,
            ["test", "sets", "set"],
        )]));
    }
}

#[wasm_bindgen]
pub fn toolbar_is_absent_for_active_web_results() {
    let controller = TextEditingController::with_text("tset test tes");
    let focus = FocusNode::new();
    let built = Rc::new(Cell::new(0));
    let widget = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .focus_node(focus.clone())
        .spell_check_configuration(
            SpellCheckConfiguration::new()
                .spell_check_service(Checker)
                .misspelled_text_style(TextStyle::new())
                .spell_check_suggestions_toolbar_builder({
                    let built = built.clone();
                    move |_, _| {
                        built.set(built.get() + 1);
                        SizedBox::shrink().into()
                    }
                }),
        );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    let constraints = Constraints::tight(Size::new(500., 80.));
    runtime.run_frame(constraints).unwrap();
    let editor = runtime.tree().text_field_elements().next().unwrap();
    assert!(!runtime.show_spell_check_suggestions_toolbar(editor));

    focus.request_focus();
    runtime.run_frame(constraints).unwrap();
    assert_eq!(runtime.focused_element(), Some(editor));
    assert!(!runtime.show_spell_check_suggestions_toolbar(editor));

    controller.move_end(false);
    controller.insert_text("t");
    controller.set_selection(TextSelection::new(0, 4));
    runtime.run_frame(constraints).unwrap();
    let result = runtime
        .tree()
        .text_field_suggestion_span_at_cursor_index(editor, 2)
        .expect("the real checker stored a current span");
    assert_eq!(result.range, 0..4);
    assert_eq!(result.suggestions, ["test", "sets", "set"]);
    assert!(!runtime.show_spell_check_suggestions_toolbar(editor));
    runtime.run_frame(constraints).unwrap();
    assert_eq!(built.get(), 0);
}

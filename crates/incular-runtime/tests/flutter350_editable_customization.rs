//! Neutral editable appearance and extended grapheme reads.

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Size};
use incular_runtime::Runtime;
use incular_text::{FontStyle, TextEditingController, TextStyle, grapheme_count};
use incular_widgets::{Builder, EditableText, Widget};
use std::{cell::RefCell, rc::Rc};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn a_custom_editor_can_override_the_retained_rendered_font_style() {
    let editor = |controller| {
        EditableText::new(controller)
            .style(TextStyle::new().italic())
            .text_direction(TextDirection::Ltr)
    };
    let mut runtime =
        Runtime::new(editor(TextEditingController::with_text("Hello World")).into()).unwrap();
    frame(&mut runtime);
    let id = runtime.tree().text_field_elements().next().unwrap();
    let (style, _) = runtime.tree().editable_resolved_typography(id).unwrap();
    assert_eq!(style.style, FontStyle::Italic);
    assert_eq!(
        runtime.tree().text_controller(id).unwrap().text(),
        "Hello World"
    );
}

#[derive(Clone)]
struct Accent(Color);

#[test]
fn a_context_built_editor_resolves_and_paints_the_ambient_accent_color() {
    use incular_rendering::PaintCommand;

    let controller = TextEditingController::with_text("a");
    let color = Color::rgba(1, 2, 3, 255);
    let builder = Builder::new(move |context| {
        let accent = context.depend_on::<Accent>().unwrap();
        EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().color(accent.0))
            .into()
    });
    let mut runtime =
        Runtime::new(Widget::environment_scope(Accent(color), builder.into())).unwrap();
    frame(&mut runtime);
    let paint = runtime.tree_mut().paint();
    assert!(paint.commands().iter().any(|command| matches!(
        command, PaintCommand::GlyphRun { color: actual, .. } if *actual == color
    )));
}

#[test]
fn editable_change_callback_counts_a_family_emoji_as_one_character() {
    let controller = TextEditingController::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let field = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .autofocus(true)
        .on_changed({
            let seen = seen.clone();
            move |value| {
                seen.borrow_mut()
                    .push((value.to_owned(), grapheme_count(value)))
            }
        });
    let mut runtime = Runtime::new(field.into()).unwrap();
    frame(&mut runtime);
    assert!(runtime.focused_element().is_some());
    let _ = runtime.handle_input(InputEvent::Text("👨‍👩‍👦".into()));
    assert_eq!(controller.text(), "👨‍👩‍👦");
    assert_eq!(*seen.borrow(), [("👨‍👩‍👦".to_owned(), 1)]);
    assert_eq!(grapheme_count(""), 0);
    assert_eq!(grapheme_count("éa"), 2);
}

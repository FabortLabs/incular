//! Neutral editable appearance and extended grapheme reads.

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Size};
use incular_runtime::Runtime;
use incular_text::{FontStyle, TextEditingController, TextStyle, grapheme_count};
use incular_widgets::{Builder, EditableText, Widget};
use std::{cell::RefCell, rc::Rc};

type VisitLog = Rc<RefCell<Vec<(String, Option<Color>, bool)>>>;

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
    assert!(paint.expanded().commands().iter().any(|command| matches!(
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

struct AccentController {
    inner: TextEditingController,
    visits: VisitLog,
}

impl incular_widgets::EditableTextController for AccentController {
    fn editing_controller(&self) -> &TextEditingController {
        &self.inner
    }

    fn build_text_span(
        &self,
        context: &incular_widgets::BuildContext<'_>,
        value: &incular_text::TextEditingValue,
        style: &TextStyle,
        with_composing: bool,
    ) -> incular_text::TextSpan {
        let accent = context.depend_on::<Accent>().map(|accent| accent.0);
        self.visits
            .borrow_mut()
            .push((value.text.clone(), accent, with_composing));
        let style = accent.map_or_else(|| style.clone(), |accent| style.clone().color(accent));
        incular_text::TextSpan::new(&value.text).style(style)
    }
}

#[test]
fn the_controller_span_callback_receives_inherited_context_and_paints_its_color() {
    use incular_rendering::PaintCommand;

    let controller = TextEditingController::with_text("a");
    let visits = Rc::new(RefCell::new(Vec::new()));
    let first = Color::rgba(1, 2, 3, 255);
    let second = Color::rgba(4, 5, 6, 255);
    let field: Widget = EditableText::with_controller(AccentController {
        inner: controller.clone(),
        visits: visits.clone(),
    })
    .text_direction(TextDirection::Ltr)
    .into();
    let wrap = |color| Widget::environment_scope(Accent(color), field.clone());
    let mut runtime = Runtime::new(wrap(first)).unwrap();
    frame(&mut runtime);
    let check = |runtime: &mut Runtime, color| {
        let paint = runtime.tree_mut().paint();
        assert!(paint.expanded().commands().iter().any(|command| matches!(
            command, PaintCommand::GlyphRun { color: actual, .. } if *actual == color
        )));
    };
    check(&mut runtime, first);
    assert_eq!(
        visits.borrow().last().unwrap(),
        &("a".into(), Some(first), false)
    );

    let root = runtime.tree().root().unwrap();
    let leaf = runtime.tree().text_field_elements().next().unwrap();
    runtime.tree_mut().update(root, wrap(second)).unwrap();
    controller.set_text("b");
    frame(&mut runtime);
    assert_eq!(runtime.tree().text_field_elements().next().unwrap(), leaf);
    assert_eq!(runtime.tree().text_field_plain_text(leaf).unwrap(), "b");
    check(&mut runtime, second);
    assert_eq!(
        visits.borrow().last().unwrap(),
        &("b".into(), Some(second), false)
    );
}

struct DelegatingController(TextEditingController);

impl incular_widgets::EditableTextController for DelegatingController {
    fn editing_controller(&self) -> &TextEditingController {
        &self.0
    }
}

#[test]
fn an_application_controller_adapter_can_mount_autofocus_and_receive_edits() {
    let controller = TextEditingController::new();
    let field = EditableText::with_controller(DelegatingController(controller.clone()))
        .text_direction(TextDirection::Ltr)
        .autofocus(true);
    let mut runtime = Runtime::new(field.into()).unwrap();
    frame(&mut runtime);
    let id = runtime.focused_element().unwrap();
    assert_eq!(runtime.tree().text_controller(id).unwrap(), controller);
    assert!(runtime.flutter_text_input_configuration().is_some());
    let _ = runtime.handle_input(InputEvent::Text("x".into()));
    frame(&mut runtime);
    assert_eq!(controller.text(), "x");
    assert_eq!(runtime.tree().text_field_plain_text(id).unwrap(), "x");
}

#[test]
fn an_obscured_editor_never_passes_its_plaintext_to_the_span_builder() {
    let visits = Rc::new(RefCell::new(Vec::new()));
    let field = EditableText::with_controller(AccentController {
        inner: TextEditingController::with_text("abc"),
        visits: visits.clone(),
    })
    .text_direction(TextDirection::Ltr)
    .autofocus(true)
    .obscure_text(true);
    let mut runtime = Runtime::new(field.into()).unwrap();
    frame(&mut runtime);
    let id = runtime.focused_element().unwrap();
    assert_eq!(runtime.tree().text_field_plain_text(id).unwrap(), "•••");
    assert!(visits.borrow().is_empty());
}

#[test]
fn a_uniform_literal_span_keeps_its_foreground_when_shaping_omits_color_ranges() {
    use incular_rendering::PaintCommand;

    let color = Color::rgba(6, 7, 8, 255);
    let mut runtime = Runtime::new(
        EditableText::new(TextEditingController::with_text("a"))
            .text_direction(TextDirection::Ltr)
            .literal_text_spans(
                incular_text::TextSpan::new("")
                    .child(incular_text::TextSpan::new("a").style(TextStyle::new().color(color))),
            )
            .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let paint = runtime.tree_mut().paint();
    assert!(paint.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::GlyphRun { color: actual, .. } if *actual == color
    )));
}

#[test]
fn changing_obscuring_keeps_the_custom_editor_mounted_and_never_calls_it_while_hidden() {
    let controller = TextEditingController::with_text("abc");
    let visits = Rc::new(RefCell::new(Vec::new()));
    let field = |obscure| {
        EditableText::with_controller(AccentController {
            inner: controller.clone(),
            visits: visits.clone(),
        })
        .text_direction(TextDirection::Ltr)
        .autofocus(true)
        .obscure_text(obscure)
        .into()
    };
    let mut runtime = Runtime::new(field(false)).unwrap();
    frame(&mut runtime);
    let id = runtime.focused_element().unwrap();
    let root = runtime.tree().root().unwrap();
    let callbacks = visits.borrow().len();
    assert_ne!(callbacks, 0);
    runtime.schedule_update(root, field(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.focused_element(), Some(id));
    assert_eq!(runtime.tree().text_field_plain_text(id).unwrap(), "•••");
    assert_eq!(visits.borrow().len(), callbacks);
}

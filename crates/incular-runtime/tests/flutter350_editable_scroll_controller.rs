//! Runtime tests for Flutter 3.50.0 EditableText's owned scroll position.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_text::{TextAffinity, TextEditingController, TextStyle};
use incular_widgets::{
    Align, EditableText, FocusNode, ScrollController, ScrollPhysics, SizedBox, Widget,
    internal::Key,
};

const SHORT: &str = "XXXXX\nXXXXX\nXXXXX";
const LONG: &str = "XXXXX\nXXXXX\nXXXXX\nXXXXX\nXXXXX";

struct Fixture {
    text: TextEditingController,
    focus: FocusNode,
    style: TextStyle,
}

impl Fixture {
    fn new(text: &str) -> Option<Self> {
        let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
        const FONT: &str = "FlutterTest editable scroll position";
        incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
        Some(Self {
            text: TextEditingController::with_text(text),
            focus: FocusNode::new(),
            style: TextStyle::new().font_size(14.).font_family(FONT),
        })
    }

    fn build(
        &self,
        scroll: Option<ScrollController>,
        physics: Option<ScrollPhysics>,
        autofocus: bool,
    ) -> Widget {
        let mut field = EditableText::new(self.text.clone())
            .focus_node(self.focus.clone())
            .autofocus(autofocus)
            .max_lines(Some(2))
            .text_direction(TextDirection::Ltr)
            .style(self.style.clone())
            .scroll_controller(scroll);
        if let Some(physics) = physics {
            field = field.scroll_physics(physics);
        }
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::new()
                .width(100.)
                .child(Widget::from(field).with_key(Key::from("editor"))),
        )
        .into()
    }
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
}

#[test]
fn changing_the_controller_keeps_a_focused_existing_scroll_position() {
    let Some(fixture) = Fixture::new(LONG) else {
        return;
    };
    let first = ScrollController::new();
    let second = ScrollController::new().with_initial_scroll_offset(3.);
    let mut runtime = Runtime::new(fixture.build(Some(first.clone()), None, true)).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    let root = runtime.tree().root().unwrap();
    let editor = runtime
        .tree()
        .element_with_key(&Key::from("editor"))
        .unwrap();
    let selection = fixture.text.selection();
    assert!(fixture.focus.has_primary_focus());
    assert!(first.has_clients());
    assert_eq!(first.viewport_extent(), 28.);
    let initial_offset = first.offset();
    let leading_y = runtime
        .tree()
        .text_field_offset_rect(editor, 0, TextAffinity::Downstream)
        .unwrap()
        .origin
        .y;
    assert!(first.jump_to(28.));
    assert!(runtime.frame_requested());
    frame(&mut runtime, now);
    assert_eq!(
        runtime
            .tree()
            .text_field_offset_rect(editor, 0, TextAffinity::Downstream,)
            .unwrap()
            .origin
            .y,
        leading_y + initial_offset - 28.
    );

    runtime
        .schedule_update(root, fixture.build(Some(second.clone()), None, true))
        .unwrap();
    frame(&mut runtime, now);
    assert_eq!(
        runtime.tree().element_with_key(&Key::from("editor")),
        Some(editor)
    );
    assert!(!first.has_clients());
    assert!(second.has_clients());
    assert_eq!(second.offset(), 28.);

    runtime
        .schedule_update(root, fixture.build(None, None, true))
        .unwrap();
    frame(&mut runtime, now);
    assert!(!second.has_clients());
    assert_eq!(
        runtime.tree().text_field_scroll_offset(editor).unwrap().y,
        28.
    );

    runtime
        .schedule_update(root, fixture.build(Some(second.clone()), None, true))
        .unwrap();
    frame(&mut runtime, now);
    assert_eq!(second.offset(), 28.);
    assert!(fixture.focus.has_primary_focus());
    assert_eq!(fixture.text.selection(), selection);
}

#[test]
fn explicit_caret_reveal_clamps_an_overscrolled_editor_to_its_actual_extent() {
    let Some(fixture) = Fixture::new(SHORT) else {
        return;
    };
    let scroll = ScrollController::new();
    let mut runtime = Runtime::new(fixture.build(Some(scroll.clone()), None, false)).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    let editor = runtime
        .tree()
        .element_with_key(&Key::from("editor"))
        .unwrap();
    assert_eq!(scroll.viewport_extent(), 28.);
    assert_eq!(scroll.max_offset(), 14.);
    assert_eq!(scroll.offset(), 0.);

    assert!(scroll.jump_to(20.));
    frame(&mut runtime, now);
    assert_eq!(scroll.offset(), 20.);
    assert!(runtime.tree_mut().text_field_bring_position_into_view(
        editor,
        0,
        TextAffinity::Downstream
    ));
    frame(&mut runtime, now);
    assert_eq!(scroll.offset(), 0.);
    assert!(runtime.tree_mut().text_field_bring_position_into_view(
        editor,
        13,
        TextAffinity::Downstream
    ));
    frame(&mut runtime, now);
    assert_eq!(scroll.offset(), 14.);
}

#[test]
fn editor_scroll_physics_can_disable_implicit_reveal_without_disabling_jumps() {
    let text =
        "Now is the time for\nall good people\nto come to the aid\nof their country.".repeat(20);
    let Some(fixture) = Fixture::new(&text) else {
        return;
    };
    let scroll = ScrollController::new();
    let build = |physics| {
        let mut field = EditableText::new(fixture.text.clone())
            .focus_node(fixture.focus.clone())
            .max_lines(None)
            .text_direction(TextDirection::Ltr)
            .style(fixture.style.clone())
            .scroll_controller(scroll.clone());
        if let Some(physics) = physics {
            field = field.scroll_physics(physics);
        }
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::square(200.).child(Widget::from(field).with_key(Key::from("editor"))),
        )
        .into()
    };
    let mut runtime = Runtime::new(build(None)).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    let root = runtime.tree().root().unwrap();
    let editor = runtime
        .tree()
        .element_with_key(&Key::from("editor"))
        .unwrap();
    let reveal_end = |runtime: &mut Runtime| {
        runtime.tree_mut().text_field_bring_position_into_view(
            editor,
            text.len(),
            TextAffinity::Downstream,
        )
    };
    assert_eq!(scroll.offset(), 0.);
    assert!(scroll.max_offset() > 0.);
    assert!(reveal_end(&mut runtime));
    frame(&mut runtime, now);
    assert_eq!(scroll.offset(), scroll.max_offset());

    assert!(scroll.jump_to(0.));
    runtime
        .schedule_update(
            root,
            build(Some(
                ScrollPhysics::clamping().with_implicit_scrolling(false),
            )),
        )
        .unwrap();
    frame(&mut runtime, now);
    assert_eq!(
        runtime.tree().element_with_key(&Key::from("editor")),
        Some(editor)
    );
    assert!(!reveal_end(&mut runtime));
    frame(&mut runtime, now);
    assert_eq!(scroll.offset(), 0.);
    assert!(scroll.jump_to(17.));
    frame(&mut runtime, now);
    assert_eq!(scroll.offset(), 17.);
    assert!(!fixture.focus.has_focus());
}

#[test]
fn a_retained_single_line_editor_accepts_replaced_removed_and_reused_controllers() {
    let Some(fixture) = Fixture::new(&"A".repeat(1000)) else {
        return;
    };
    let first = ScrollController::new();
    let second = ScrollController::new();
    let build = |controller: Option<ScrollController>| -> Widget {
        let field = EditableText::new(fixture.text.clone())
            .focus_node(fixture.focus.clone())
            .text_direction(TextDirection::Ltr)
            .style(fixture.style.clone())
            .scroll_controller(controller.clone());
        assert_eq!(field.get_scroll_controller(), controller.as_ref());
        field.into()
    };
    let now = Instant::now();
    let mut runtime = Runtime::new(build(Some(first.clone()))).unwrap();
    frame(&mut runtime, now);
    let editor = runtime.tree().root().unwrap();
    assert!(first.has_clients());
    assert!(first.max_offset() > 0.);
    for requested in [Some(second.clone()), None, Some(second.clone())] {
        runtime
            .schedule_update(editor, build(requested.clone()))
            .unwrap();
        frame(&mut runtime, now);
        assert_eq!(runtime.tree().root(), Some(editor));
        assert!(!first.has_clients());
        assert_eq!(second.has_clients(), requested.is_some());
    }
}

#[test]
fn a_failed_controller_claim_cannot_steal_an_existing_editor_viewport() {
    use incular_widgets::internal::TreeError;
    let Some(first) = Fixture::new(LONG) else {
        return;
    };
    let Some(second) = Fixture::new(SHORT) else {
        return;
    };
    let scroll = ScrollController::new();
    let now = Instant::now();
    let mut owner = Runtime::new(first.build(Some(scroll.clone()), None, false)).unwrap();
    frame(&mut owner, now);
    assert_eq!(scroll.max_offset(), 42.);
    let expected_lease = scroll.attachment_id();

    let mut contender = Runtime::new(second.build(Some(scroll.clone()), None, false)).unwrap();
    let outcome = contender.run_frame_at(Constraints::tight(Size::new(800., 600.)), now);
    assert!(matches!(
        outcome,
        Err(TreeError::DuplicateScrollAttachment { .. })
    ));
    assert_eq!(scroll.attachment_id(), expected_lease);
    assert_eq!(scroll.max_offset(), 42.);
    drop(contender);
    assert_eq!(scroll.attachment_id(), expected_lease);
}

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_rendering::SelectionResult;
use incular_runtime::Runtime;
use incular_text::TextStyle;
use incular_widgets::{
    Center, Directionality, SelectableRegion, SelectedContentRange, SelectionAreaController,
    SelectionEvent, Text, Widget, internal::Key,
};

#[test]
fn direct_word_events_are_consumed_without_overwriting_a_range() {
    let area = SelectionAreaController::new();
    let child = Widget::from(Text::new("Hello world").style(TextStyle::new().font_size(30.)))
        .with_key("direct word");
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(SelectableRegion::new(child).controller(area.clone())),
        )
        .into(),
    )
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let label = runtime
        .tree()
        .element_with_key(&Key::from("direct word"))
        .unwrap();
    let rect = runtime.tree().element_bounds(label).unwrap();
    let position = rect.origin + Offset::new(rect.size.width / 5., rect.size.height / 2.);
    let event = SelectionEvent::SelectWord { position };
    let exec = |runtime: &mut Runtime, event| {
        runtime
            .tree_mut()
            .dispatch_paragraph_selection_event(label, event)
    };
    assert_eq!(
        exec(&mut runtime, SelectionEvent::SelectAll),
        Some(SelectionResult::None)
    );
    assert_eq!(
        area.selection().range,
        Some(SelectedContentRange::new(0, 11))
    );
    assert_eq!(exec(&mut runtime, event), Some(SelectionResult::End));
    assert_eq!(area.selected_text(), "Hello world");
    assert_eq!(
        area.selection().range,
        Some(SelectedContentRange::new(0, 11))
    );
    assert_eq!(
        exec(&mut runtime, SelectionEvent::Clear),
        Some(SelectionResult::None)
    );
    assert_eq!(exec(&mut runtime, event), Some(SelectionResult::End));
    assert_eq!(area.selected_text(), "Hello");
}

#[test]
fn word_requests_for_a_different_inline_fragment_do_not_mutate_selection() {
    use incular_text::{RichText, TextRange, TextSpan};
    use incular_widgets::{RichParagraph, SizedBox, WidgetSpan};

    let area = SelectionAreaController::new();
    let text = TextSpan::new("")
        .style(TextStyle::new().font_size(30.))
        .child(TextSpan::new("Hello"))
        .child(WidgetSpan::new(7))
        .child(TextSpan::new("World"));
    let child = Widget::from(
        RichParagraph::new(RichText::new(text)).child(7, SizedBox::new().width(20.).height(20.)),
    )
    .with_key("fragments");
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(SelectableRegion::new(child).controller(area.clone())),
        )
        .into(),
    )
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let label = runtime
        .tree()
        .element_with_key(&Key::from("fragments"))
        .unwrap();
    let fragments = runtime.tree().paragraph_selection_fragments(label).unwrap();
    assert_eq!(fragments, [TextRange::new(0, 5), TextRange::new(8, 13)]);
    let origin = runtime.tree().element_bounds(label).unwrap().origin;
    let event = |range| {
        let local = runtime
            .tree()
            .paragraph_selection_boxes(label, range)
            .unwrap()[0]
            .rect;
        SelectionEvent::SelectWord {
            position: origin
                + local.origin
                + Offset::new(local.size.width / 2., local.size.height / 2.),
        }
    };
    let left = event(fragments[0]);
    let right = event(fragments[1]);
    let dispatch = |runtime: &mut Runtime, fragment, event| {
        runtime
            .tree_mut()
            .dispatch_paragraph_fragment_selection_event(label, fragment, event)
    };
    assert_eq!(dispatch(&mut runtime, 0, left), Some(SelectionResult::End));
    assert_eq!(area.selected_text(), "Hello");
    assert_eq!(
        dispatch(&mut runtime, 0, right),
        Some(SelectionResult::Next)
    );
    assert_eq!(
        dispatch(&mut runtime, 1, left),
        Some(SelectionResult::Previous)
    );
    assert_eq!(area.selected_text(), "Hello");
    assert_eq!(dispatch(&mut runtime, 1, right), Some(SelectionResult::End));
    assert_eq!(area.selected_text(), "World");
}

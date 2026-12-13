use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_rendering::SelectionResult;
use incular_runtime::Runtime;
use incular_text::{RichText, TextRange, TextSpan, TextStyle};
use incular_widgets::{
    Center, Directionality, RichParagraph, SelectableRegion, SelectedContentRange,
    SelectionAreaController, SelectionEvent, SizedBox, Text, Widget, WidgetSpan, internal::Key,
};

fn mount(child: Widget) -> (Runtime, SelectionAreaController) {
    let area = SelectionAreaController::new();
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(
                SelectableRegion::new(child.with_key("direct selection")).controller(area.clone()),
            ),
        )
        .into(),
    )
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    (runtime, area)
}

#[test]
fn direct_paragraph_command_replaces_a_larger_range_and_includes_the_break() {
    let (mut runtime, area) = mount(
        Text::new("Alpha\nBeta")
            .style(TextStyle::new().font_size(30.))
            .into(),
    );
    let label = runtime
        .tree()
        .element_with_key(&Key::from("direct selection"))
        .unwrap();
    let origin = runtime.tree().element_bounds(label).unwrap().origin;
    let rect = runtime
        .tree()
        .paragraph_selection_boxes(label, TextRange::new(1, 2))
        .unwrap()[0]
        .rect;
    let position = origin + rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    let dispatch = |runtime: &mut Runtime, event| {
        runtime
            .tree_mut()
            .dispatch_paragraph_selection_event(label, event)
    };
    assert_eq!(
        dispatch(&mut runtime, SelectionEvent::SelectAll),
        Some(SelectionResult::None)
    );
    assert_eq!(area.selected_text(), "Alpha\nBeta");
    assert_eq!(
        dispatch(
            &mut runtime,
            SelectionEvent::SelectParagraph {
                position,
                absorb: false,
            },
        ),
        Some(SelectionResult::End)
    );
    assert_eq!(area.selected_text(), "Alpha\n");
    assert_eq!(
        area.selection().range,
        Some(SelectedContentRange::new(0, 6))
    );
}

#[test]
fn direct_paragraph_command_clips_to_inline_fragments_and_absorb_ignores_point() {
    let text = TextSpan::new("")
        .style(TextStyle::new().font_size(30.))
        .child(TextSpan::new("Before\nHello"))
        .child(WidgetSpan::new(7))
        .child(TextSpan::new("World\nAfter"));
    let (mut runtime, area) = mount(
        RichParagraph::new(RichText::new(text))
            .child(7, SizedBox::new().width(20.).height(20.))
            .into(),
    );
    let label = runtime
        .tree()
        .element_with_key(&Key::from("direct selection"))
        .unwrap();
    assert_eq!(
        runtime.tree().paragraph_selection_fragments(label).unwrap(),
        [TextRange::new(0, 12), TextRange::new(15, 26)]
    );
    let origin = runtime.tree().element_bounds(label).unwrap().origin;
    let event = |index, absorb| {
        let rect = runtime
            .tree()
            .paragraph_selection_boxes(label, TextRange::new(index, index + 1))
            .unwrap()[0]
            .rect;
        SelectionEvent::SelectParagraph {
            position: origin
                + rect.origin
                + Offset::new(rect.size.width / 2., rect.size.height / 2.),
            absorb,
        }
    };
    let same_paragraph = event(17, false);
    let before = event(1, false);
    let after = event(23, false);
    let absorb = event(1, true);
    let dispatch = |runtime: &mut Runtime, fragment, event| {
        runtime
            .tree_mut()
            .dispatch_paragraph_fragment_selection_event(label, fragment, event)
    };

    assert_eq!(
        dispatch(&mut runtime, 0, same_paragraph),
        Some(SelectionResult::Next)
    );
    assert_eq!(area.selected_text(), "Hello");
    assert_eq!(
        dispatch(&mut runtime, 0, after),
        Some(SelectionResult::Next)
    );
    assert_eq!(area.selected_text(), "Hello");
    assert_eq!(
        dispatch(&mut runtime, 1, same_paragraph),
        Some(SelectionResult::End)
    );
    // Incular exposes one active region range; a fragment command does not
    // synthesize an aggregate range containing an unaddressed WidgetSpan.
    assert_eq!(area.selected_text(), "World\n");
    assert_eq!(
        dispatch(&mut runtime, 1, before),
        Some(SelectionResult::Previous)
    );
    assert_eq!(area.selected_text(), "World\n");
    assert_eq!(
        dispatch(&mut runtime, 1, absorb),
        Some(SelectionResult::Next)
    );
    assert_eq!(area.selected_text(), "World\nAfter");
}

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_text::TextStyle;
use incular_widgets::{
    Center, Directionality, SelectableRegion, SelectedContentRange, SelectionAreaController, Text,
    Widget, internal::Key,
};

#[test]
fn long_press_keeps_an_existing_range_but_selects_one_word_after_clearing_it() {
    let controller = SelectionAreaController::new();
    let changes = Rc::new(RefCell::new(Vec::new()));
    controller.set_selection_changed_listener({
        let changes = changes.clone();
        move |content| {
            changes
                .borrow_mut()
                .push(content.map(|content| content.plain_text))
        }
    });
    let label = Widget::from(Text::new("Hello world").style(TextStyle::new().font_size(30.)))
        .with_key("held label");
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(SelectableRegion::new(label).controller(controller.clone())),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Android);
    let constraints = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(constraints, now + Duration::from_millis(millis))
            .unwrap();
    };
    frame(&mut runtime, 0);
    let label = runtime
        .tree()
        .element_with_key(&Key::from("held label"))
        .unwrap();
    let rect = runtime.tree().element_bounds(label).unwrap();
    let position = rect.origin + Offset::new(rect.size.width / 5., rect.size.height / 2.);
    let touch = |runtime: &mut Runtime, pointer, phase, position, millis| {
        runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 4,
                kind: PointerDeviceKind::Touch,
                position,
                phase,
                buttons: if matches!(phase, PointerPhase::Down | PointerPhase::Move) {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            now + Duration::from_millis(millis),
        );
    };

    assert!(runtime.tree_mut().selectable_text_select_all(label));
    assert_eq!(&*changes.borrow(), &[Some("Hello world".to_owned())]);
    changes.borrow_mut().clear();
    touch(&mut runtime, 1, PointerPhase::Down, position, 1);
    frame(&mut runtime, 502);
    assert_eq!(
        controller.selection().range,
        Some(SelectedContentRange::new(0, 11))
    );
    assert!(changes.borrow().is_empty());
    let inside_first_word = rect.origin + Offset::new(rect.size.width / 10., rect.size.height / 2.);
    touch(&mut runtime, 1, PointerPhase::Move, inside_first_word, 510);
    assert_eq!(
        controller.selection().range,
        Some(SelectedContentRange::new(0, 5))
    );
    assert_eq!(&*changes.borrow(), &[Some("Hello".to_owned())]);
    touch(&mut runtime, 1, PointerPhase::Up, inside_first_word, 511);
    frame(&mut runtime, 920);
    assert_eq!(controller.selected_text(), "Hello");
    changes.borrow_mut().clear();

    assert!(runtime.tree_mut().selectable_text_clear_selection(label));
    assert_eq!(&*changes.borrow(), &[None]);
    changes.borrow_mut().clear();
    touch(&mut runtime, 2, PointerPhase::Down, position, 921);
    frame(&mut runtime, 1422);
    assert_eq!(&*changes.borrow(), &[Some("Hello".to_owned())]);
    assert_eq!(
        controller.selection().range,
        Some(SelectedContentRange::new(0, 5))
    );
    touch(&mut runtime, 2, PointerPhase::Up, position, 1423);
}

#[test]
fn moving_the_extent_of_a_held_range_keeps_its_anchor_in_another_paragraph() {
    use incular_widgets::Column;
    let controller = SelectionAreaController::new();
    let label = |text, key| {
        Widget::from(Text::new(text).style(TextStyle::new().font_size(30.))).with_key(key)
    };
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(
                SelectableRegion::new(Column::new([
                    label("first line", "first"),
                    label("Happy world", "second"),
                ]))
                .controller(controller.clone()),
            ),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Android);
    let now = Instant::now();
    let viewport = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame_at(viewport, now).unwrap();
    let first = runtime
        .tree()
        .element_with_key(&Key::from("first"))
        .unwrap();
    let second = runtime
        .tree()
        .element_with_key(&Key::from("second"))
        .unwrap();
    let rect = runtime.tree().element_bounds(second).unwrap();
    let at = rect.origin + Offset::new(rect.size.width * 0.2, rect.size.height / 2.);
    let moved = rect.origin + Offset::new(rect.size.width * 0.1, rect.size.height / 2.);
    let input = |runtime: &mut Runtime, phase, position, millis| {
        runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 3,
                kind: PointerDeviceKind::Touch,
                position,
                phase,
                buttons: if matches!(phase, PointerPhase::Down | PointerPhase::Move) {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            now + Duration::from_millis(millis),
        );
    };
    assert!(runtime.tree_mut().selectable_text_select_all(second));
    let all = controller.selection().range.unwrap();
    assert_eq!(all.start_offset, 0);
    let first_range = runtime.tree().retained_paragraph_selections(first);
    assert_eq!(first_range, [incular_text::TextSelection::new(0, 10)]);
    input(&mut runtime, PointerPhase::Down, at, 1);
    runtime
        .run_frame_at(viewport, now + Duration::from_millis(502))
        .unwrap();
    assert_eq!(controller.selection().range, Some(all));
    input(&mut runtime, PointerPhase::Move, moved, 512);
    assert_eq!(
        runtime.tree().retained_paragraph_selections(first),
        first_range
    );
    assert_eq!(
        runtime.tree().retained_paragraph_selections(second),
        [incular_text::TextSelection::new(0, 5)]
    );
    let extended = controller.selection().range.unwrap();
    assert_eq!(extended.start_offset, all.start_offset);
    assert!(extended.end_offset < all.end_offset);
    input(&mut runtime, PointerPhase::Up, moved, 513);
}

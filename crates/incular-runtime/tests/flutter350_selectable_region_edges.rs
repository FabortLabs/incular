//! Flutter 3.50.0 selectable-region mouse cursor and trailing newline behavior.
use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata, Size,
};
use incular_runtime::Runtime;
use incular_text::TextStyle;
use incular_widgets::{
    Border, BoxDecoration, Center, Container, Directionality, MouseCursor, MouseRegion, Padding,
    SelectableRegion, SelectedContentRange, SelectionAreaController, SelectionStatus, SizedBox,
    Text, Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn mounted(scene: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    runtime
}

#[test]
fn an_empty_region_defers_to_ancestor_and_child_cursors() {
    let inner = Widget::from(
        MouseRegion::new(SizedBox::new().width(200.).height(50.)).cursor(MouseCursor::NotAllowed),
    )
    .with_key(1_u64);
    let bordered = Container::with_child(SelectableRegion::new(Padding::all(40., inner)))
        .decoration(BoxDecoration::new().border(Border::new(1., Color::BLACK)));
    let mut runtime = mounted(MouseRegion::new(Center::new(bordered)).cursor(MouseCursor::Grab));
    let element = runtime.tree().element_with_key(&Key::from(1_u64)).unwrap();
    let rect = runtime.tree().element_bounds(element).unwrap();
    let outer = Offset::new(10., 10.);
    let empty = rect.origin - Offset::new(3., 3.);
    let inner = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    for (index, (position, expected)) in [
        (outer, MouseCursor::Grab),
        (empty, MouseCursor::Grab),
        (inner, MouseCursor::NotAllowed),
        (empty, MouseCursor::Grab),
    ]
    .into_iter()
    .enumerate()
    {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Mouse,
            position,
            phase: if index == 0 {
                PointerPhase::Down
            } else {
                PointerPhase::Move
            },
            buttons: 1,
            button: (index == 0).then_some(1),
            sample: PointerSampleMetadata::default(),
        });
        assert_eq!(runtime.mouse_cursor_for_device(1, 1), Some(expected));
    }
}

#[test]
fn a_drag_to_the_bottom_right_includes_the_final_newline() {
    const TEXT: &str = "Hello world\n";
    let controller = SelectionAreaController::new();
    let label = Widget::from(Text::new(TEXT).style(TextStyle::new().line_height_multiplier(1.4)))
        .with_key(1_u64);
    let mut runtime = mounted(Directionality::new(
        TextDirection::Ltr,
        Widget::selection_area(controller.clone(), Center::new(label).into()),
    ));
    let element = runtime.tree().element_with_key(&Key::from(1_u64)).unwrap();
    let rect = runtime.tree().element_bounds(element).unwrap();
    let bottom_right = rect.origin + Offset::new(rect.size.width, rect.size.height);
    for (phase, position) in [
        (PointerPhase::Down, rect.origin),
        (PointerPhase::Move, bottom_right),
        (PointerPhase::Up, bottom_right),
    ] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    assert_eq!(controller.selection().status, SelectionStatus::Uncollapsed);
    assert_eq!(
        controller.selection().range,
        Some(SelectedContentRange::new(0, 12))
    );
    assert_eq!(controller.selected_text(), TEXT);
}

#[test]
fn scrolling_a_parent_does_not_clear_a_retained_touch_selection() {
    use incular_config::TargetPlatform;
    use incular_core::{PRIMARY_POINTER_BUTTON, time::Instant};
    use incular_scroll::ScrollController;
    use incular_widgets::{Align, Alignment, Column, SingleChildScrollView};
    use std::time::Duration;

    let area = SelectionAreaController::new();
    let scroll = ScrollController::new();
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            SingleChildScrollView::new(Column::new([
                Widget::from(
                    SelectableRegion::new(Align::new(
                        Alignment::TOP_LEFT,
                        Widget::from(Text::new("are").style(TextStyle::new().font_size(48.)))
                            .with_key("scroll selection"),
                    ))
                    .controller(area.clone()),
                ),
                Widget::from(SizedBox::new().height(2000.)),
            ]))
            .controller(scroll.clone()),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Android);
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, elapsed| {
        runtime
            .run_frame_at(
                Constraints::tight(VIEW),
                now + Duration::from_millis(elapsed),
            )
            .unwrap();
    };
    frame(&mut runtime, 0);
    let tree = runtime.tree();
    let label = tree.element_with_key(&"scroll selection".into()).unwrap();
    let bounds = tree.element_bounds(label).unwrap();
    let at = bounds.origin + Offset::new(bounds.size.width * 0.5, bounds.size.height * 0.5);
    let contact = |runtime: &mut Runtime, phase, millis| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 9,
                kind: PointerDeviceKind::Touch,
                position: at,
                phase,
                buttons: if phase == PointerPhase::Down {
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
    contact(&mut runtime, PointerPhase::Down, 1);
    frame(&mut runtime, 502);
    contact(&mut runtime, PointerPhase::Up, 503);
    frame(&mut runtime, 520);
    assert_eq!(area.selected_text(), "are");
    let _ = runtime.handle_input_at(
        InputEvent::ScrollAt {
            position: Offset::new(200., 300.),
            delta: Offset::new(0., 90.),
        },
        now + Duration::from_millis(530),
    );
    frame(&mut runtime, 546);
    assert_eq!(scroll.offset(), 90.);
    assert_eq!(area.selected_text(), "are");
    assert_eq!(
        area.selection().range,
        Some(SelectedContentRange::new(0, 3))
    );
}

#[test]
fn mounting_a_selectable_region_at_zero_area_is_safe() {
    let region = Widget::from(SelectableRegion::new(SizedBox::shrink())).with_key("empty region");
    let runtime = mounted(Center::new(SizedBox::square(0.).child(region)));
    let tree = runtime.tree();
    let element = tree.element_with_key(&"empty region".into()).unwrap();
    assert_eq!(tree.element_layout_size(element), Some(Size::ZERO));
}

#[test]
fn a_declarative_page_can_cover_a_selectable_region_without_layout_errors() {
    use incular_core::time::Instant;
    use incular_navigation::{Navigator, Page, PageKey};
    use incular_runtime::RouteOutlet;
    use incular_widgets::{Column, SelectionEvent};
    use std::{cell::RefCell, rc::Rc, time::Duration};

    let navigator = Navigator::new();
    navigator.set_on_did_remove_page(|_| {});
    let selection = SelectionAreaController::new();
    let covered = Widget::from(Text::new("selectable")).with_key("covered text");
    let background = Page::new(
        "background",
        Column::new([
            Widget::from(Text::new("How are you?")),
            Widget::from(
                SelectableRegion::new(SizedBox::square(100.).child(covered))
                    .controller(selection.clone()),
            ),
            Widget::from(Text::new("Fine, thank you.")),
        ]),
    )
    .key(PageKey::new("background").unwrap());
    let foreground = Page::new(
        "foreground",
        Widget::from(Text::new("Foreground Page")).with_key("foreground label"),
    )
    .key(PageKey::new("foreground").unwrap());
    navigator.set_declarative_pages([background.clone()]).unwrap();

    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into(),
        )
        .unwrap();
    let now = Instant::now();
    runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let label = runtime.tree().element_with_key(&"covered text".into()).unwrap();
    runtime
        .tree_mut()
        .dispatch_paragraph_selection_event(label, SelectionEvent::SelectAll)
        .unwrap();
    assert_eq!(selection.selected_text(), "selectable");

    navigator
        .set_declarative_pages([background, foreground])
        .unwrap();
    for millis in [1, 17, 350] {
        RouteOutlet::present_frame_at(
            &outlet,
            &mut runtime,
            Constraints::tight(VIEW),
            now + Duration::from_millis(millis),
        )
        .unwrap();
    }
    assert!(
        runtime
            .tree()
            .element_with_key(&"foreground label".into())
            .is_some()
    );
    runtime.tree().verify_invariants().unwrap();
}

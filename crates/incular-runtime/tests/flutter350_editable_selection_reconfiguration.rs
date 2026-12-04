//! Editable selection controls and scrollable route editing.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PRIMARY_POINTER_BUTTON,
    PointerDeviceKind, PointerPhase, PointerSampleMetadata, Size,
};
use incular_navigation::{Navigator, Page};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime, TextShortcutPlatform};
use incular_scroll::ScrollController;
use incular_text::{TextAffinity, TextAlign, TextEditingController, TextSelection};
use incular_widgets::{
    Align, Center, EditableText, FocusNode, GestureDetector, SizedBox, TextSelectionHandleLayout,
    Widget,
    internal::{ElementId, Key},
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

fn touch(runtime: &mut Runtime, point: Offset, phase: PointerPhase, time: Instant) {
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 5,
            kind: PointerDeviceKind::Touch,
            buttons: if phase == PointerPhase::Down {
                PRIMARY_POINTER_BUTTON
            } else {
                0
            },
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
            phase,
            position: point,
        },
        time,
    );
}

fn caret(runtime: &Runtime, editor: ElementId, index: usize) -> Offset {
    let rect = runtime
        .tree()
        .editable_local_caret_rect(editor, index, TextAffinity::Downstream)
        .unwrap();
    let (to_view, _) = runtime.tree().element_geometry(editor).unwrap();
    to_view.transform_point(rect.origin + Offset::new(0.5, rect.size.height / 2.))
}

#[test]
fn replacing_handle_controls_repaints_the_existing_selection_without_losing_focus() {
    let first = Color::rgba(210, 21, 30, 255);
    let second = Color::rgba(25, 78, 210, 255);
    let editor = TextEditingController::with_text("test");
    editor.set_selection(TextSelection::collapsed(4));
    let node = FocusNode::new();
    let key = Key::from("switchable-editor");
    let collapsed = TextSelectionHandleLayout::new(Size::new(10., 10.), Offset::new(5., -48.));
    let view = |color| {
        Widget::from(Align::new(
            Alignment::TOP_LEFT,
            SizedBox::new().width(400.).height(100.).child(
                Widget::from(
                    EditableText::new(editor.clone())
                        .autofocus(true)
                        .focus_node(node.clone())
                        .show_selection_handles(true)
                        .platform_tap_selection(true)
                        .select_all_on_focus(false)
                        .text_direction(TextDirection::Ltr)
                        .text_align(TextAlign::Right)
                        .max_lines(Some(10))
                        .context_menu_builder(|_, _| SizedBox::shrink().into())
                        .collapsed_selection_handle_layout(collapsed)
                        .selection_handles_builder(move |_, handles| {
                            let draw = |handle: incular_widgets::TextSelectionHandle, caret| {
                                let rect = if caret {
                                    collapsed.rect(handle.anchor)
                                } else {
                                    handle.rect()
                                };
                                Widget::from(
                                    incular_widgets::Positioned::builder()
                                        .left(rect.origin.x)
                                        .top(rect.origin.y)
                                        .width(10.)
                                        .height(10.)
                                        .child(Widget::box_(Size::new(10., 10.), color))
                                        .build(),
                                )
                            };
                            let first = draw(handles.start, handles.end.is_none());
                            let second = handles.end.map(|handle| draw(handle, false));
                            let overlay =
                                incular_widgets::Stack::new(std::iter::once(first).chain(second));
                            incular_widgets::IgnorePointer::new(overlay).into()
                        }),
                )
                .with_key(key.clone()),
            ),
        ))
    };
    let mut runtime = Runtime::new(view(first)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let size = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(size, now + Duration::from_millis(ms))
            .unwrap()
            .0
    };
    let _ = frame(&mut runtime, 0);
    let initial = frame(&mut runtime, 250);
    let id = runtime.focused_element().unwrap();
    let count = |display: &DisplayList, tint| {
        display
            .expanded()
            .commands()
            .iter()
            .filter(|cmd| matches!(cmd, PaintCommand::Rect { color, .. } if *color == tint))
            .count()
    };
    assert_eq!(count(&initial, first), 1);
    assert_eq!(count(&initial, second), 0);
    let point = caret(&runtime, id, 1);
    assert_eq!(
        runtime.tree().text_field_at(point),
        Some(id),
        "point={point:?}"
    );
    assert_eq!(
        runtime.tree().text_field_position_at(id, point).unwrap().0,
        1,
        "point={point:?}"
    );
    touch(
        &mut runtime,
        point,
        PointerPhase::Down,
        now + Duration::from_millis(280),
    );
    frame(&mut runtime, 790);
    touch(
        &mut runtime,
        point,
        PointerPhase::Up,
        now + Duration::from_millis(800),
    );
    let selected = frame(&mut runtime, 1100);
    assert_eq!(editor.selection(), TextSelection::new(0, 4));
    assert_eq!(count(&selected, first), 2);
    assert_eq!(count(&selected, second), 0);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, view(second)).unwrap();
    frame(&mut runtime, 1130);
    let updated = frame(&mut runtime, 1330);
    assert_eq!(runtime.focused_element(), Some(id));
    assert_eq!(editor.selection(), TextSelection::new(0, 4));
    assert_eq!(count(&updated, first), 0);
    assert_eq!(count(&updated, second), 2);
}

#[test]
fn backspace_on_a_scrolled_route_dismisses_the_toolbar_and_preserves_focus() {
    const SAMPLE: &str =
        "Now is the time for\nall good people\nto come to the aid\nof their country.";
    let text = TextEditingController::with_text(SAMPLE.repeat(20));
    let scroll = ScrollController::new();
    let editor = Widget::from(
        EditableText::new(text.clone())
            .size(Size::new(200., 200.))
            .text_direction(TextDirection::Ltr)
            .scroll_controller(scroll.clone())
            .max_lines(None)
            .show_selection_handles(true)
            .select_all_on_focus(false)
            .selection_handle_builder(|_, _| SizedBox::square(10.).into())
            .context_menu_builder(|_, _| {
                Widget::from(SizedBox::square(12.)).with_key("route-toolbar")
            }),
    )
    .with_key("route-editor");
    let navigator = Navigator::new();
    let push = {
        let navigator = navigator.clone();
        move || {
            navigator.push_page(Page::new(
                "/scrolled-editor",
                Align::new(
                    Alignment::TOP_LEFT,
                    SizedBox::square(200.).child(editor.clone()),
                ),
            ));
        }
    };
    navigator.push_page(Page::new(
        "/",
        Center::new(
            GestureDetector::new(Widget::box_(Size::new(70., 40.), Color::WHITE)).on_tap(push),
        ),
    ));
    let viewport = Size::new(800., 600.);
    let mut runtime = Runtime::new(SizedBox::expand().into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || SizedBox::expand().child(outlet.borrow().widget()).into()
        })
        .unwrap();
    let size = Constraints::tight(viewport);
    runtime.run_frame(size).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let settle = |runtime: &mut Runtime| {
        for _ in 0..4 {
            RouteOutlet::present_frame(&outlet, runtime, size).unwrap();
        }
    };
    settle(&mut runtime);
    let tap = |runtime: &mut Runtime, position| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
        }
    };
    tap(&mut runtime, Offset::new(400., 300.));
    settle(&mut runtime);
    let field = runtime
        .tree()
        .text_field_elements()
        .next()
        .expect("pushed editor");
    assert_eq!(scroll.offset(), 0.);
    let length = text.text().len();
    assert!(runtime.tree_mut().text_field_bring_position_into_view(
        field,
        length,
        TextAffinity::Downstream
    ));
    settle(&mut runtime);
    assert!(scroll.max_offset() > 0.);
    assert!((scroll.offset() - scroll.max_offset()).abs() < 0.01);

    let point = caret(&runtime, field, length - 10);
    tap(&mut runtime, point);
    assert_eq!(runtime.focused_element(), Some(field));
    let _ = runtime.select_editable_words_in_range(field, point, point);
    let before = text.selection();
    assert_eq!(before, TextSelection::new(1426, 1431));
    assert!(runtime.show_editable_text_toolbar(field));
    settle(&mut runtime);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("route-toolbar"))
            .is_some()
    );

    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace,
    )));
    settle(&mut runtime);
    assert_eq!(text.selection(), TextSelection::collapsed(1426));
    assert_eq!(text.text().len(), length - 5);
    assert_eq!(runtime.focused_element(), Some(field));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("route-toolbar"))
            .is_none()
    );
}

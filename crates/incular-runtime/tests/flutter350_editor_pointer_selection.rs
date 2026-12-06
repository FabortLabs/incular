use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{
    SelectionChangedCause, TextEditingController, TextSelection, TextStyle,
    register_application_font_as,
};
use incular_widgets::{EditableText, RawPointerEvent, SizedBox};

fn ahem_style() -> Option<TextStyle> {
    const AHEM: &str = "Pinned pointer editing Ahem";
    let path = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-runtime"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    if !path.is_file() {
        eprintln!("Pinned Ahem unavailable; pointer geometry not run");
        return None;
    }
    register_application_font_as(AHEM, std::fs::read(path).unwrap());
    Some(TextStyle::new().font_family(AHEM).font_size(14.))
}

#[test]
fn physical_taps_drags_and_long_press_report_their_selection_causes() {
    use PointerDeviceKind::{Mouse, Touch};
    use PointerPhase::{Down, Move, Up};
    use SelectionChangedCause::{DoubleTap, Drag, LongPress, Tap};

    let Some(style) = ahem_style() else {
        return;
    };
    let controller = TextEditingController::with_text("alpha beta gamma");
    controller.set_selection(TextSelection::collapsed(0));
    let changes = Rc::new(RefCell::new(Vec::new()));
    let editor = EditableText::new(controller.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .style(style)
        .context_menu_builder(|_, _| SizedBox::square(10.).into())
        .on_selection_changed({
            let changes = changes.clone();
            move |selection, cause| changes.borrow_mut().push((selection, cause))
        });
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let constraints = Constraints::loose(Size::new(800., 100.));
    let base = Instant::now();
    runtime.run_frame_at(constraints, base).unwrap();
    assert!(runtime.focused_element().is_some());
    assert!(changes.borrow().is_empty());

    let send = |runtime: &mut Runtime, time, pointer, kind, phase, x| {
        let event = RawPointerEvent::new(
            pointer,
            if kind == Mouse { 7 } else { 8 },
            kind,
            u32::from(phase != Up),
            Offset::new(x, 7.),
            phase,
            base + Duration::from_millis(time),
        )
        .with_button(matches!(phase, Down | Up).then_some(PRIMARY_POINTER_BUTTON));
        let _ = runtime.handle_raw_pointer_event(event);
    };
    let check = |selection, cause| {
        assert_eq!(controller.selection(), selection);
        assert_eq!(changes.borrow().last(), Some(&(selection, cause)));
    };

    send(&mut runtime, 0, 1, Touch, Down, 30.);
    send(&mut runtime, 50, 1, Touch, Up, 30.);
    check(TextSelection::collapsed(2), Tap);
    send(&mut runtime, 60, 2, Touch, Down, 30.);
    send(&mut runtime, 110, 2, Touch, Up, 30.);
    check(TextSelection::new(0, 5), DoubleTap);
    let field = runtime.focused_element().unwrap();
    let menu = runtime.tree().text_field_context_menu(field).unwrap();
    assert!(
        menu.is_showing(),
        "a touch double tap opens the selection toolbar"
    );
    menu.hide();

    send(&mut runtime, 710, 3, Mouse, Down, 16.);
    send(&mut runtime, 725, 3, Mouse, Move, 48.);
    send(&mut runtime, 740, 3, Mouse, Move, 114.);
    send(&mut runtime, 750, 3, Mouse, Up, 114.);
    check(TextSelection::new(1, 8), Drag);

    send(&mut runtime, 1350, 4, Touch, Down, 100.);
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(1900))
        .unwrap();
    send(&mut runtime, 1910, 4, Touch, Up, 100.);
    check(TextSelection::new(6, 10), LongPress);
}

#[test]
fn the_renderer_can_leave_pointer_selection_and_focus_to_its_caller() {
    use incular_core::InputEvent;
    use incular_widgets::FocusNode;

    let Some(style) = ahem_style() else {
        return;
    };
    let controller = TextEditingController::with_text("alpha beta gamma");
    controller.set_selection(TextSelection::collapsed(1));
    let focus = FocusNode::new();
    let causes = Rc::new(RefCell::new(Vec::new()));
    let build = |ignore| {
        EditableText::new(controller.clone())
            .focus_node(focus.clone())
            .autofocus(true)
            .text_direction(TextDirection::Ltr)
            .renderer_ignores_pointer(ignore)
            .style(style.clone())
            .on_selection_changed({
                let causes = causes.clone();
                move |_, cause| causes.borrow_mut().push(cause)
            })
    };
    let mut runtime = Runtime::new(build(true).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let constraints = Constraints::loose(Size::new(800., 100.));
    let base = Instant::now();
    runtime.run_frame_at(constraints, base).unwrap();
    let field = runtime.focused_element().unwrap();
    let render = runtime.tree().render_id(field).unwrap();
    assert!(focus.has_primary_focus());

    let tap = |runtime: &mut Runtime, position: Offset, milliseconds: u64| {
        for (phase, duration) in [(PointerPhase::Down, 0), (PointerPhase::Up, 20)] {
            let _ = runtime.handle_input_at(
                InputEvent::Pointer { phase, position },
                base + Duration::from_millis(milliseconds + duration),
            );
        }
    };
    let point = Offset::new(58., 7.);
    assert_eq!(
        runtime
            .tree()
            .text_field_position_at(field, point)
            .unwrap()
            .0,
        4
    );
    tap(&mut runtime, point, 100);
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert!(causes.borrow().is_empty());
    assert!(focus.has_primary_focus());

    focus.unfocus();
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(150))
        .unwrap();
    tap(&mut runtime, point, 200);
    assert!(runtime.focused_element().is_none());
    assert_eq!(controller.selection(), TextSelection::collapsed(1));

    focus.request_focus();
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(250))
        .unwrap();
    assert!(runtime.select_editable_position_at_with_cause(
        field,
        point,
        None,
        SelectionChangedCause::Tap
    ));
    assert_eq!(controller.selection(), TextSelection::collapsed(4));
    assert_eq!(causes.borrow().as_slice(), &[SelectionChangedCause::Tap]);

    runtime.schedule_update(field, build(false).into()).unwrap();
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(300))
        .unwrap();
    assert_eq!(runtime.tree().render_id(field), Some(render));
    assert!(focus.has_primary_focus());
    tap(&mut runtime, Offset::new(30., 7.), 350);
    assert_eq!(controller.selection(), TextSelection::collapsed(2));
    assert_eq!(
        causes.borrow().as_slice(),
        &[SelectionChangedCause::Tap, SelectionChangedCause::Tap]
    );
}

#[test]
fn an_android_finger_does_not_move_a_focused_caret_until_the_tap_is_released() {
    let Some(style) = ahem_style() else {
        return;
    };
    let controller = TextEditingController::with_text("alpha beta gamma");
    controller.set_selection(TextSelection::collapsed(1));
    let causes = Rc::new(RefCell::new(Vec::new()));
    let focus = incular_widgets::FocusNode::new();
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .style(style)
        .on_selection_changed({
            let causes = causes.clone();
            move |selection, cause| causes.borrow_mut().push((selection, cause))
        });
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let constraints = Constraints::loose(Size::new(800., 100.));
    let base = Instant::now();
    runtime.run_frame_at(constraints, base).unwrap();
    let field = runtime.focused_element().unwrap();
    let point = Offset::new(58., 7.);
    let send = |runtime: &mut Runtime, id, at, phase| {
        let changed_button = matches!(phase, PointerPhase::Down | PointerPhase::Up)
            .then_some(PRIMARY_POINTER_BUTTON);
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                id,
                3,
                PointerDeviceKind::Touch,
                u32::from(phase == PointerPhase::Down),
                point,
                phase,
                base + Duration::from_millis(at),
            )
            .with_button(changed_button),
        );
    };
    send(&mut runtime, 1, 0, PointerPhase::Down);
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(100))
        .unwrap();
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert!(causes.borrow().is_empty());
    send(&mut runtime, 1, 110, PointerPhase::Cancel);
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert!(causes.borrow().is_empty());
    assert_eq!(runtime.focused_element(), Some(field));

    send(&mut runtime, 2, 700, PointerPhase::Down);
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(800))
        .unwrap();
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert!(causes.borrow().is_empty());
    send(&mut runtime, 2, 810, PointerPhase::Up);
    assert_eq!(controller.selection(), TextSelection::collapsed(4));
    assert_eq!(
        causes.borrow().as_slice(),
        &[(TextSelection::collapsed(4), SelectionChangedCause::Tap)]
    );
    assert_eq!(runtime.focused_element(), Some(field));

    controller.set_selection(TextSelection::collapsed(1));
    causes.borrow_mut().clear();
    send(&mut runtime, 3, 1400, PointerPhase::Down);
    focus.unfocus();
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(1450))
        .unwrap();
    send(&mut runtime, 3, 1490, PointerPhase::Up);
    assert!(runtime.focused_element().is_none());
    assert_eq!(controller.selection(), TextSelection::collapsed(1));
    assert!(causes.borrow().is_empty());
}

#[test]
fn ios_touch_taps_keep_a_selected_range_or_place_the_caret_at_a_word_edge() {
    let Some(style) = ahem_style() else {
        return;
    };
    let controller = TextEditingController::with_text("alpha beta gamma");
    let selected = TextSelection::new(1, 4);
    controller.set_selection(selected);
    let causes = Rc::new(RefCell::new(Vec::new()));
    let editor = EditableText::new(controller.clone())
        .platform_tap_selection(true)
        .text_direction(TextDirection::Ltr)
        .autofocus(true)
        .style(style)
        .context_menu_builder(|_, _| {
            incular_widgets::IgnorePointer::new(SizedBox::square(10.)).into()
        })
        .on_selection_changed({
            let causes = causes.clone();
            move |_, cause| causes.borrow_mut().push(cause)
        });
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    let constraints = Constraints::loose(Size::new(800., 100.));
    let base = Instant::now();
    runtime.run_frame_at(constraints, base).unwrap();
    let field = runtime.focused_element().unwrap();
    let menu = runtime.tree().text_field_context_menu(field).unwrap();
    let tap = |runtime: &mut Runtime, id: u64, milliseconds: u64, x: f32| {
        for (phase, offset) in [(PointerPhase::Down, 0), (PointerPhase::Up, 50)] {
            let _ = runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    id,
                    2,
                    PointerDeviceKind::Touch,
                    u32::from(phase == PointerPhase::Down),
                    Offset::new(x, 7.),
                    phase,
                    base + Duration::from_millis(milliseconds + offset),
                )
                .with_button(Some(PRIMARY_POINTER_BUTTON)),
            );
        }
        runtime
            .run_frame_at(constraints, base + Duration::from_millis(milliseconds + 60))
            .unwrap();
    };
    tap(&mut runtime, 1, 0, 30.);
    assert_eq!(controller.selection(), selected);
    assert!(menu.is_showing());
    assert!(causes.borrow().is_empty());

    tap(&mut runtime, 2, 700, 30.);
    assert_eq!(controller.selection(), selected);
    assert!(!menu.is_showing());
    assert!(causes.borrow().is_empty());

    controller.set_selection(TextSelection::collapsed(0));
    runtime
        .run_frame_at(constraints, base + Duration::from_millis(800))
        .unwrap();
    tap(&mut runtime, 3, 1400, 100.);
    assert_eq!(controller.selection(), TextSelection::collapsed(10));
    assert_eq!(
        controller.caret_affinity(),
        incular_text::TextAffinity::Upstream
    );
    assert_eq!(causes.borrow().as_slice(), &[SelectionChangedCause::Tap]);
    assert_eq!(runtime.focused_element(), Some(field));
}

#[test]
fn non_ios_platforms_tap_to_a_precise_caret_instead_of_toggling_the_toolbar() {
    let Some(style) = ahem_style() else {
        return;
    };
    // Android and Fuchsia use the same caret policy in the runtime.
    for platform in [
        TextShortcutPlatform::Android,
        TextShortcutPlatform::Linux,
        TextShortcutPlatform::MacOs,
        TextShortcutPlatform::Windows,
    ] {
        let controller = TextEditingController::with_text("alpha beta gamma");
        let changes = Rc::new(RefCell::new(Vec::new()));
        let editor = EditableText::new(controller.clone())
            .autofocus(true)
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .context_menu_builder(|_, _| SizedBox::square(10.).into())
            .on_selection_changed({
                let changes = changes.clone();
                move |selection, cause| changes.borrow_mut().push((selection, cause))
            });
        let mut runtime = Runtime::new(editor.into()).unwrap();
        runtime.set_text_shortcut_platform(platform);
        let constraints = Constraints::loose(Size::new(800., 100.));
        let base = Instant::now();
        runtime.run_frame_at(constraints, base).unwrap();
        let field = runtime.focused_element().unwrap();
        let toolbar = runtime.tree().text_field_context_menu(field).unwrap();
        for (index, initial, x, expected) in [
            (0, TextSelection::collapsed(0), 100., 7),
            (1, TextSelection::new(1, 4), 30., 2),
        ] {
            let at = base + Duration::from_millis(600 * index);
            controller.set_selection(initial);
            runtime.run_frame_at(constraints, at).unwrap();
            changes.borrow_mut().clear();

            for (phase, advance) in [(PointerPhase::Down, 0), (PointerPhase::Up, 50)] {
                runtime.handle_raw_pointer_event(
                    RawPointerEvent::new(
                        index + 1,
                        2,
                        PointerDeviceKind::Touch,
                        u32::from(phase == PointerPhase::Down),
                        Offset::new(x, 7.),
                        phase,
                        at + Duration::from_millis(advance),
                    )
                    .with_button(Some(PRIMARY_POINTER_BUTTON)),
                );
            }
            runtime
                .run_frame_at(constraints, at + Duration::from_millis(60))
                .unwrap();

            let expected = TextSelection::collapsed(expected);
            assert_eq!(controller.selection(), expected, "{platform:?}");
            assert_eq!(
                changes.borrow().as_slice(),
                &[(expected, SelectionChangedCause::Tap)],
                "{platform:?}",
            );
            assert!(!toolbar.is_showing(), "{platform:?}");
            assert_eq!(runtime.focused_element(), Some(field), "{platform:?}");
        }
    }
}

#[test]
fn a_mobile_shift_tap_uses_the_modifiers_captured_at_press() {
    use incular_core::{Code, InputEvent, KeyState, KeyboardEvent, KeyboardKey, NamedKey};

    let Some(style) = ahem_style() else {
        return;
    };
    for (platform, anchor) in [
        (TextShortcutPlatform::Android, 2),
        (TextShortcutPlatform::Ios, 5),
    ] {
        let initial = TextSelection::new(2, 5);
        let controller = TextEditingController::with_text("alpha beta gamma");
        controller.set_selection(initial);
        let changes = Rc::new(RefCell::new(Vec::new()));
        let editor = EditableText::new(controller.clone())
            .autofocus(true)
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .on_selection_changed({
                let changes = changes.clone();
                move |selection, cause| changes.borrow_mut().push((selection, cause))
            });
        let mut runtime = Runtime::new(editor.into()).unwrap();
        runtime.set_text_shortcut_platform(platform);
        let now = Instant::now();
        runtime
            .run_frame_at(Constraints::loose(Size::new(800., 100.)), now)
            .unwrap();
        let mut shift =
            KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Shift), Code::ShiftLeft);
        let _ = runtime.handle_input_at(InputEvent::Key(shift.clone()), now);

        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                1,
                2,
                PointerDeviceKind::Touch,
                PRIMARY_POINTER_BUTTON,
                Offset::new(16., 7.),
                PointerPhase::Down,
                now,
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON)),
        );
        assert_eq!(controller.selection(), initial, "{platform:?} pressed");
        assert!(changes.borrow().is_empty(), "{platform:?} pressed");

        shift.state = KeyState::Up;
        let _ = runtime.handle_input_at(InputEvent::Key(shift), now + Duration::from_millis(60));
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                1,
                2,
                PointerDeviceKind::Touch,
                0,
                Offset::new(16., 7.),
                PointerPhase::Up,
                now + Duration::from_millis(80),
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON)),
        );
        let expected = TextSelection::new(anchor, 1);
        assert_eq!(controller.selection(), expected, "{platform:?} released");
        assert_eq!(
            changes.borrow().as_slice(),
            &[(expected, SelectionChangedCause::Tap)],
            "{platform:?} released",
        );
    }
}

#[test]
fn ios_mouse_places_a_precise_caret_only_after_a_confirmed_tap() {
    let Some(style) = ahem_style() else {
        return;
    };
    let initial = TextSelection::new(2, 5);
    let controller = TextEditingController::with_text("alpha beta gamma");
    controller.set_selection(initial);
    let changes = Rc::new(RefCell::new(Vec::new()));
    let editor = EditableText::new(controller.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .style(style)
        .on_selection_changed({
            let changes = changes.clone();
            move |selection, cause| changes.borrow_mut().push((selection, cause))
        });
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    let now = Instant::now();
    runtime
        .run_frame_at(Constraints::loose(Size::new(800., 100.)), now)
        .unwrap();
    let mut button = |id, phase, ms| {
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                id,
                3,
                PointerDeviceKind::Mouse,
                u32::from(phase == PointerPhase::Down),
                Offset::new(58., 7.),
                phase,
                now + Duration::from_millis(ms),
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON)),
        );
    };
    button(1, PointerPhase::Down, 0);
    assert_eq!(controller.selection(), initial);
    assert!(changes.borrow().is_empty());
    button(1, PointerPhase::Cancel, 100);
    assert_eq!(controller.selection(), initial);
    assert!(changes.borrow().is_empty());

    button(2, PointerPhase::Down, 700);
    assert_eq!(controller.selection(), initial);
    button(2, PointerPhase::Up, 780);
    let caret = TextSelection::collapsed(4);
    assert_eq!(controller.selection(), caret);
    assert_eq!(
        changes.borrow().as_slice(),
        &[(caret, SelectionChangedCause::Tap)]
    );
}

#[test]
fn long_press_uses_platform_focus_and_opens_the_toolbar_only_on_release() {
    use SelectionChangedCause::{LongPress, Tap};
    use incular_config::TargetPlatform;

    let Some(style) = ahem_style() else {
        return;
    };
    let constraints = Constraints::tight(Size::new(300., 50.));
    for (platform, initially_focused) in [
        (TargetPlatform::Ios, true),
        (TargetPlatform::MacOs, true),
        (TargetPlatform::Ios, false),
        (TargetPlatform::Android, false),
        (TargetPlatform::Fuchsia, false),
        (TargetPlatform::Linux, false),
        (TargetPlatform::Windows, false),
    ] {
        let controller = TextEditingController::with_text("alpha beta gamma");
        let changes = Rc::new(RefCell::new(Vec::new()));
        let editor = EditableText::new(controller.clone())
            .platform_tap_selection(true)
            .autofocus(initially_focused)
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .context_menu_builder(|_, _| SizedBox::square(10.).into())
            .on_selection_changed({
                let changes = changes.clone();
                move |selection, cause| changes.borrow_mut().push((selection, cause))
            });
        let mut runtime = Runtime::new(editor.into()).unwrap();
        runtime.set_text_target_platform(platform);
        let start = Instant::now();
        runtime.run_frame_at(constraints, start).unwrap();
        controller.set_selection(TextSelection::collapsed(0));
        runtime
            .run_frame_at(constraints, start + Duration::from_millis(1))
            .unwrap();
        assert_eq!(
            runtime.focused_element().is_some(),
            initially_focused,
            "{platform:?}"
        );
        changes.borrow_mut().clear();

        let send = |runtime: &mut Runtime, phase, milliseconds| {
            let _ = runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    1,
                    1,
                    PointerDeviceKind::Touch,
                    u32::from(phase == PointerPhase::Down),
                    Offset::new(100., 7.),
                    phase,
                    start + Duration::from_millis(milliseconds),
                )
                .with_button(Some(PRIMARY_POINTER_BUTTON)),
            );
        };
        send(&mut runtime, PointerPhase::Down, 10);
        runtime
            .run_frame_at(constraints, start + Duration::from_millis(509))
            .unwrap();
        let caret_at_press = TextSelection::collapsed(7);
        let desktop = matches!(
            platform,
            TargetPlatform::MacOs | TargetPlatform::Linux | TargetPlatform::Windows
        );
        if desktop {
            // The desktop builder places a precise caret via tap-down.
            assert_eq!(*changes.borrow(), [(caret_at_press, Tap)], "{platform:?}");
        } else {
            assert!(changes.borrow().is_empty(), "{platform:?}");
        }
        if platform == TargetPlatform::MacOs {
            // Move the caret before the long-press deadline so the subsequent
            // selectPositionAt is observable even though it uses the same point.
            controller.set_selection(TextSelection::collapsed(0));
        }
        changes.borrow_mut().clear();
        runtime
            .run_frame_at(constraints, start + Duration::from_millis(510))
            .unwrap();
        let field = runtime.focused_element().unwrap();
        let menu = runtime.tree().text_field_context_menu(field).unwrap();
        assert!(!menu.is_showing(), "{platform:?}");
        let selection = if initially_focused {
            TextSelection::collapsed(7)
        } else {
            TextSelection::new(6, 10)
        };
        assert_eq!(controller.selection(), selection, "{platform:?}");
        assert_eq!(*changes.borrow(), [(selection, LongPress)], "{platform:?}");
        send(&mut runtime, PointerPhase::Up, 2010);
        assert!(menu.is_showing(), "{platform:?}");
        assert_eq!(*changes.borrow(), [(selection, LongPress)], "{platform:?}");
    }
}

#[test]
fn scrolling_out_a_pending_ios_long_press_disposes_its_editor() {
    use incular_widgets::{Directionality, ListView, ScrollController, Widget, internal::Key};

    let scroll = ScrollController::new();
    let key = Key::from(501_u64);
    let controller = TextEditingController::with_text("alpha beta gamma");
    let view = ListView::builder(200, {
        let key = key.clone();
        let controller = controller.clone();
        move |index| {
            if index == 0 {
                Widget::from(
                    EditableText::new(controller.clone())
                        .platform_tap_selection(true)
                        .text_direction(TextDirection::Ltr)
                        .context_menu_builder(|_, _| SizedBox::square(12.).into()),
                )
                .with_key(key.clone())
            } else {
                SizedBox::new().height(50.).into()
            }
        }
    })
    .add_automatic_keep_alives(false)
    .cache_extent(0.)
    .item_extent(50.)
    .controller(scroll.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    let bounds = Constraints::tight(Size::new(300., 120.));
    let start = Instant::now();
    runtime.run_frame_at(bounds, start).unwrap();
    let field = runtime
        .tree()
        .text_field_at(Offset::new(100., 25.))
        .unwrap();
    let row = runtime.tree().element_with_key(&key).unwrap();
    let menu = runtime.tree().text_field_context_menu(field).unwrap();
    let initial = controller.selection();
    let send = |runtime: &mut Runtime, phase, milliseconds| {
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                1,
                1,
                PointerDeviceKind::Touch,
                u32::from(phase == PointerPhase::Down),
                Offset::new(100., 25.),
                phase,
                start + Duration::from_millis(milliseconds),
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON)),
        );
    };
    send(&mut runtime, PointerPhase::Down, 1);
    runtime
        .run_frame_at(bounds, start + Duration::from_millis(201))
        .unwrap();
    assert_eq!(controller.selection(), initial);
    assert!(scroll.jump_to(8000.));
    runtime
        .run_frame_at(bounds, start + Duration::from_millis(202))
        .unwrap();
    assert!(!runtime.tree().element_exists(row));
    assert!(!runtime.tree().element_exists(field));
    runtime
        .run_frame_at(bounds, start + Duration::from_millis(601))
        .unwrap();
    send(&mut runtime, PointerPhase::Up, 602);
    assert!(runtime.focused_element().is_none());
    assert_eq!(controller.selection(), initial);
    assert!(!menu.is_showing());
}

#[test]
fn drag_keeps_the_document_anchor_when_the_editor_viewport_scrolls() {
    for word_drag in [false, true] {
        check_drag_anchor_across_editor_scroll(word_drag);
    }
}

fn check_drag_anchor_across_editor_scroll(word_drag: bool) {
    use incular_widgets::TextSelectionGestureDetectorBuilder;

    let Some(style) = ahem_style() else {
        return;
    };
    let text = (0..45)
        .map(|row| format!("{row:02} alpha beta gamma"))
        .collect::<Vec<_>>()
        .join("\n");
    let controller = TextEditingController::with_text(text);
    let build = |scroll| {
        let editor = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .max_lines(None)
            .renderer_ignores_pointer(word_drag)
            .fixed_scroll_offset(scroll);
        TextSelectionGestureDetectorBuilder::new().build_gesture_detector(editor)
    };
    let mut runtime = Runtime::new(build(20.).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let constraints = Constraints::tight(Size::new(400., 450.));
    let start = Instant::now();
    let tick = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(constraints, start + Duration::from_millis(ms))
            .unwrap();
    };
    tick(&mut runtime, 0);
    let origin = Offset::new(82., 200.);
    let first = Offset::new(224., 200.);
    let last = Offset::new(224., 400.);
    let editor = runtime.tree().text_field_at(origin).unwrap();
    let position = |runtime: &Runtime, point| {
        runtime
            .tree()
            .text_field_position_at(editor, point)
            .unwrap()
            .0
    };
    assert_eq!(
        runtime.tree().text_field_scroll_offset(editor),
        Some(Offset::new(0., 20.))
    );
    let anchor = position(&runtime, origin);

    let send = |runtime: &mut Runtime, phase, point, ms| {
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                1,
                1,
                PointerDeviceKind::Mouse,
                if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                point,
                phase,
                start + Duration::from_millis(ms),
            )
            .with_button((phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON)),
        );
        tick(runtime, ms);
    };
    let expected = |end| {
        if word_drag {
            controller.with_value(|value| {
                let start = incular_text::word_boundary_at(&value.text, anchor).0;
                let end = incular_text::word_boundary_at(&value.text, end).1;
                TextSelection::new(start, end)
            })
        } else {
            TextSelection::new(anchor, end)
        }
    };
    if word_drag {
        send(&mut runtime, PointerPhase::Down, origin, 2);
        send(&mut runtime, PointerPhase::Up, origin, 6);
    }
    send(&mut runtime, PointerPhase::Down, origin, 10);
    send(&mut runtime, PointerPhase::Move, first, 30);
    assert_eq!(controller.selection(), expected(position(&runtime, first)));

    runtime.schedule_update(editor, build(150.).into()).unwrap();
    tick(&mut runtime, 50);
    assert_eq!(
        runtime.tree().text_field_scroll_offset(editor),
        Some(Offset::new(0., 150.))
    );
    assert_eq!(position(&runtime, origin - Offset::new(0., 130.)), anchor);
    assert_ne!(position(&runtime, origin), anchor);
    let expected = expected(position(&runtime, last));
    send(&mut runtime, PointerPhase::Move, last, 80);
    send(&mut runtime, PointerPhase::Up, last, 90);
    assert_eq!(controller.selection(), expected, "word_drag={word_drag}");
}

#[test]
fn mouse_selection_reaches_document_end_and_reveals_outer_and_private_viewports() {
    use incular_text::TextAffinity;
    use incular_widgets::{
        ScrollController, SingleChildScrollView, TextSelectionGestureDetectorBuilder,
    };

    let Some(style) = ahem_style() else {
        return;
    };
    let text = "I love flutter!\n".repeat(8);
    for capped in [false, true] {
        let controller = TextEditingController::with_text(text.clone());
        let scroll = ScrollController::new();
        let editor = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .style(style.clone().font_size(16.).height(Some(1.)))
            .max_lines(capped.then_some(6));
        let editor = TextSelectionGestureDetectorBuilder::new().build_gesture_detector(editor);
        let view = SingleChildScrollView::new(editor).controller(scroll.clone());
        let mut runtime = Runtime::new(view.into()).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
        let constraints = Constraints::tight(Size::new(400., 64.));
        let start = Instant::now();
        let run = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(constraints, start + Duration::from_millis(ms))
                .unwrap();
        };
        run(&mut runtime, 0);
        assert!(controller.selection_if_set().is_none(), "capped={capped}");
        assert_eq!(scroll.offset(), 0.);
        let editor = runtime.tree().text_field_at(Offset::new(10., 7.)).unwrap();
        let point = |runtime: &Runtime, offset| {
            let caret = runtime
                .tree()
                .text_field_offset_rect(editor, offset, TextAffinity::Downstream)
                .unwrap();
            Offset::new(caret.origin.x, caret.origin.y + caret.size.height / 2.)
        };
        let send = |runtime: &mut Runtime, kind, phase, at, ms| {
            let _ = runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    1,
                    1,
                    kind,
                    if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    at,
                    phase,
                    start + Duration::from_millis(ms),
                )
                .with_button((phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON)),
            );
            run(runtime, ms);
        };
        let origin = point(&runtime, 4);
        assert_eq!(
            runtime
                .tree()
                .text_field_position_at(editor, origin)
                .unwrap()
                .0,
            4,
            "capped={capped}, origin={origin:?}, inner={:?}",
            runtime.tree().text_field_scroll_offset(editor)
        );
        send(
            &mut runtime,
            PointerDeviceKind::Touch,
            PointerPhase::Down,
            origin,
            10,
        );
        send(
            &mut runtime,
            PointerDeviceKind::Touch,
            PointerPhase::Up,
            origin,
            50,
        );
        assert_eq!(
            controller.selection(),
            TextSelection::collapsed(4),
            "capped={capped}, origin={origin:?}, focused={:?}, editor={editor:?}, outer={}, inner={:?}, current hit={:?}",
            runtime.focused_element(),
            scroll.offset(),
            runtime.tree().text_field_scroll_offset(editor),
            runtime.tree().text_field_position_at(editor, origin)
        );
        send(
            &mut runtime,
            PointerDeviceKind::Mouse,
            PointerPhase::Down,
            origin,
            65,
        );
        let middle = point(&runtime, text.len() / 2);
        send(
            &mut runtime,
            PointerDeviceKind::Mouse,
            PointerPhase::Move,
            middle,
            82,
        );
        let end = point(&runtime, text.len());
        send(
            &mut runtime,
            PointerDeviceKind::Mouse,
            PointerPhase::Move,
            end,
            100,
        );
        send(
            &mut runtime,
            PointerDeviceKind::Mouse,
            PointerPhase::Up,
            end,
            116,
        );
        run(&mut runtime, 316);
        assert_eq!(
            controller.selection(),
            TextSelection::new(4, text.len()),
            "capped={capped}"
        );
        assert!(scroll.max_offset() > 0., "capped={capped}");
        assert_eq!(scroll.offset(), scroll.max_offset(), "capped={capped}");
        let private = runtime.tree().text_field_scroll_offset(editor).unwrap().y;
        assert_eq!(private > 0., capped, "capped={capped}");
    }
}

#[test]
fn editor_force_selection_is_opt_in_and_release_uses_the_last_pressure_sample() {
    use SelectionChangedCause::{ForcePress, LongPress, Tap};
    use incular_core::{PointerContactMetadata, PointerSampleMetadata};
    use incular_widgets::TextSelectionGestureDetectorBuilder;

    let Some(style) = ahem_style() else {
        return;
    };
    let constraints = Constraints::tight(Size::new(400., 50.));
    for (enabled, raw_maximum, press, hold_before_pressure, raise_before_timeout) in [
        (true, 6., 3., false, false),
        (false, 6., 3., false, false),
        (true, 1., 0.8, false, false),
        (true, 6., 1., false, false),
        (true, 6., 1., false, true),
        (true, 6., 0.2, true, false),
    ] {
        let controller = TextEditingController::with_text("alpha beta gamma");
        let causes = Rc::new(RefCell::new(Vec::new()));
        let editor = EditableText::new(controller.clone())
            .renderer_ignores_pointer(true)
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .context_menu_builder(|_, _| SizedBox::square(12.).into())
            .on_selection_changed({
                let causes = causes.clone();
                move |selection, cause| causes.borrow_mut().push((selection, cause))
            });
        let editor = TextSelectionGestureDetectorBuilder::new()
            .force_press_enabled(enabled)
            .build_gesture_detector(editor);
        let mut runtime = Runtime::new(editor.into()).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
        let start = Instant::now();
        let tick = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(constraints, start + Duration::from_millis(ms))
                .unwrap();
        };
        tick(&mut runtime, 0);
        let first = Offset::new(28., 7.);
        let second = Offset::new(112., 7.);
        let third = Offset::new(182., 7.);
        let field = runtime.tree().text_field_at(first).unwrap();
        let menu = runtime.tree().text_field_context_menu(field).unwrap();
        let send = |runtime: &mut Runtime, phase, point, raw_pressure, ms| {
            let _ = runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    1,
                    1,
                    PointerDeviceKind::Touch,
                    if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    point,
                    phase,
                    start + Duration::from_millis(ms),
                )
                .with_button((phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON))
                .with_sample(PointerSampleMetadata {
                    contact: PointerContactMetadata {
                        raw_pressure: Some(raw_pressure),
                        pressure_min: 0.,
                        pressure_max: raw_maximum,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            );
            tick(runtime, ms);
        };
        send(&mut runtime, PointerPhase::Down, first, press, 1);
        if hold_before_pressure {
            tick(&mut runtime, 502);
            assert_eq!(*causes.borrow(), [(TextSelection::new(0, 5), LongPress)]);
            send(&mut runtime, PointerPhase::Move, second, 3.4, 520);
            send(&mut runtime, PointerPhase::Up, second, 0., 540);
            assert!(
                !causes
                    .borrow()
                    .iter()
                    .any(|(_, cause)| *cause == ForcePress)
            );
        } else if enabled && raw_maximum > 1. && (press / raw_maximum > 0.4 || raise_before_timeout)
        {
            if raise_before_timeout {
                assert!(causes.borrow().is_empty());
                assert!(runtime.focused_element().is_none());
                send(&mut runtime, PointerPhase::Move, first, 3., 15);
            }
            assert_eq!(runtime.focused_element(), Some(field));
            assert_eq!(*causes.borrow(), [(TextSelection::new(0, 5), ForcePress)]);
            assert!(menu.is_showing());
            send(&mut runtime, PointerPhase::Move, second, 3.4, 25);
            assert_eq!(controller.selection(), TextSelection::new(0, 5));
            send(&mut runtime, PointerPhase::Up, third, 0., 50);
            assert_eq!(controller.selection(), TextSelection::new(6, 10));
            assert_eq!(
                *causes.borrow(),
                [
                    (TextSelection::new(0, 5), ForcePress),
                    (TextSelection::new(6, 10), ForcePress),
                ]
            );
            assert!(menu.is_showing());
        } else {
            assert!(causes.borrow().is_empty());
            assert!(!menu.is_showing());
            send(&mut runtime, PointerPhase::Up, first, 0., 50);
            assert_eq!(*causes.borrow(), [(TextSelection::collapsed(2), Tap)]);
            assert!(!menu.is_showing());
        }
    }
}

#[test]
fn selection_disabled_builder_ignores_drag_and_shows_toolbar_only_after_a_held_touch() {
    use PointerDeviceKind::{Mouse, Touch};
    use PointerPhase::{Cancel, Down, Move, Up};
    use incular_widgets::TextSelectionGestureDetectorBuilder;

    let Some(style) = ahem_style() else {
        return;
    };
    for overlay_preexists in [false, true] {
        let controller = TextEditingController::with_text("alpha beta gamma");
        if !overlay_preexists {
            // A valid initial value means focus need not create an overlay.
            controller.set_selection(TextSelection::collapsed(1));
        }
        let changes = Rc::new(RefCell::new(Vec::new()));
        let editor = EditableText::new(controller.clone())
            .autofocus(true)
            .renderer_ignores_pointer(true)
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .context_menu_builder(|_, _| SizedBox::square(12.).into())
            .on_selection_changed({
                let changes = changes.clone();
                move |selection, cause| changes.borrow_mut().push((selection, cause))
            });
        let editor = TextSelectionGestureDetectorBuilder::new()
            .selection_enabled(false)
            .build_gesture_detector(editor);
        let mut runtime = Runtime::new(editor.into()).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
        let base = Instant::now();
        let constraints = Constraints::tight(Size::new(400., 50.));
        let tick = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(constraints, base + Duration::from_millis(ms))
                .unwrap();
        };
        let send = |runtime: &mut Runtime, ms, pointer, kind, phase, x| {
            let _ = runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    pointer,
                    if kind == Mouse { 7 } else { 8 },
                    kind,
                    u32::from(matches!(phase, Down | Move)),
                    Offset::new(x, 7.),
                    phase,
                    base + Duration::from_millis(ms),
                )
                .with_button(matches!(phase, Down | Up).then_some(PRIMARY_POINTER_BUTTON)),
            );
            tick(runtime, ms);
        };
        tick(&mut runtime, 0);
        let field = runtime.focused_element().unwrap();
        let initial = TextSelection::collapsed(if overlay_preexists {
            "alpha beta gamma".len()
        } else {
            1
        });
        assert_eq!(controller.selection(), initial);
        changes.borrow_mut().clear();
        assert!(runtime.tree().text_field_keyboard_selection_enabled(field));
        let menu = runtime.tree().text_field_context_menu(field).unwrap();

        send(&mut runtime, 10, 1, Mouse, Down, 28.);
        send(&mut runtime, 20, 1, Mouse, Move, 112.);
        send(&mut runtime, 30, 1, Mouse, Up, 112.);
        assert_eq!(controller.selection(), initial);
        assert!(!menu.is_showing());

        send(&mut runtime, 600, 2, Touch, Down, 112.);
        tick(&mut runtime, 1110);
        assert!(!menu.is_showing());
        assert_eq!(controller.selection(), initial);
        send(&mut runtime, 1120, 2, Touch, Cancel, 112.);
        assert!(!menu.is_showing());

        send(&mut runtime, 1200, 3, Touch, Down, 112.);
        tick(&mut runtime, 1710);
        assert!(!menu.is_showing());
        assert_eq!(controller.selection(), initial);
        send(&mut runtime, 1720, 3, Touch, Up, 112.);
        assert_eq!(menu.is_showing(), overlay_preexists);
        assert_eq!(runtime.focused_element(), Some(field));
        assert_eq!(controller.selection(), initial);
        assert!(changes.borrow().is_empty());
    }
}

#[test]
fn removing_a_pressed_editor_releases_its_selection_route_before_pointer_up() {
    use incular_widgets::{Stack, StackFit, Widget};

    let Some(style) = ahem_style() else {
        return;
    };
    let old_value = TextEditingController::with_text("old text");
    let new_value = TextEditingController::with_text("new text");
    old_value.set_selection(TextSelection::new(0, 3));
    new_value.set_selection(TextSelection::collapsed(3));
    let events = Rc::new(RefCell::new(Vec::new()));
    let child = |mounted_old: bool| {
        let model = if mounted_old { &old_value } else { &new_value };
        Widget::from(
            EditableText::new(model.clone())
                .text_direction(TextDirection::Ltr)
                .platform_tap_selection(true)
                .style(style.clone())
                .on_selection_changed({
                    let events = events.clone();
                    move |selection, cause| {
                        events.borrow_mut().push((mounted_old, selection, cause))
                    }
                }),
        )
        .with_key(if mounted_old {
            "pressed"
        } else {
            "replacement"
        })
    };
    let scene = |mounted_old| {
        Stack::new([child(mounted_old)])
            .fit(StackFit::Expand)
            .into()
    };
    let bounds = Constraints::tight(Size::new(240., 40.));
    let origin = Instant::now();
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime.run_frame_at(bounds, origin).unwrap();
    let root = runtime.tree().root().unwrap();
    let hit = Offset::new(10., 10.);
    let old = runtime.tree().text_field_at(hit).unwrap();
    let send = |runtime: &mut Runtime, phase, x, ms| {
        let event = RawPointerEvent::new(
            1,
            91,
            PointerDeviceKind::Mouse,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            Offset::new(x, 10.),
            phase,
            origin + Duration::from_millis(ms),
        )
        .with_button(Some(PRIMARY_POINTER_BUTTON));
        runtime.handle_raw_pointer_event(event)
    };
    let _ = send(&mut runtime, PointerPhase::Down, 10., 1);
    assert_eq!(runtime.focus_diagnostics().text_pointer_capture, Some(old));
    let detached_selection = old_value.selection();
    let arbitrary_replacement_selection = new_value.selection();
    events.borrow_mut().clear();

    runtime.schedule_update(root, scene(false)).unwrap();
    runtime
        .run_frame_at(bounds, origin + Duration::from_millis(2))
        .unwrap();
    assert_eq!(runtime.focus_diagnostics().text_pointer_capture, None);
    assert!(!runtime.tree().is_text_field(old));
    let replacement = runtime.tree().text_field_at(hit).unwrap();
    assert_ne!(replacement, old);

    let (_, idle) = runtime
        .run_frame_at(bounds, origin + Duration::from_millis(50))
        .unwrap();
    assert!(
        !idle.requested_another_frame,
        "detaching should cancel the pressed editor's hold deadline"
    );
    let _ = send(&mut runtime, PointerPhase::Move, 50., 80);
    let _ = send(&mut runtime, PointerPhase::Up, 50., 100);
    runtime
        .run_frame_at(bounds, origin + Duration::from_millis(600))
        .unwrap();
    assert_eq!(old_value.selection(), detached_selection);
    assert_eq!(new_value.selection(), arbitrary_replacement_selection);
    assert!(events.borrow().is_empty());
    assert_eq!(runtime.focused_element(), None);

    let _ = send(&mut runtime, PointerPhase::Down, 40., 620);
    assert_eq!(
        runtime.focus_diagnostics().text_pointer_capture,
        Some(replacement)
    );
    let _ = send(&mut runtime, PointerPhase::Up, 40., 630);
    assert_eq!(runtime.focused_element(), Some(replacement));
}

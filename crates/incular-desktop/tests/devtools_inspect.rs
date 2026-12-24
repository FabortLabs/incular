#![cfg(feature = "devtools")]

//! Select Widget capture rules and flash/performance overlay behavior of the
//! DevTools runner, driven against a real retained window.

use incular_config::Constraints;
use incular_core::{Color, Offset, Size};
use incular_desktop::devtools_overlay::FrameSample;
use incular_desktop::devtools_runner::{DevToolsState, InspectInput};
use incular_devtools_protocol::{DebugOption, DebugValue, DevWindowId, TreeDelta};
use incular_platform::WindowId;
use incular_rendering::DisplayList;
use incular_runtime::Application;
use incular_widgets::Widget;
use std::time::{Duration, Instant};

fn application() -> (Application, WindowId) {
    let application = Application::new(|_| {
        Widget::from(incular_widgets::Padding::all(
            10.,
            Widget::box_(Size::new(40., 40.), Color::WHITE),
        ))
    })
    .unwrap();
    let window = application.primary_window();
    (application, window)
}

fn frame(application: &mut Application, window: WindowId) {
    application
        .run_window_frame_at(
            window,
            Constraints::tight(Size::new(200., 120.)),
            Instant::now(),
        )
        .unwrap();
}

fn protocol_window(window: WindowId) -> DevWindowId {
    DevWindowId::new(
        u64::from(window.index()) + 1,
        u64::from(window.generation()),
    )
}

fn root_id(application: &Application, window: WindowId) -> incular_devtools_protocol::DevWidgetId {
    let snapshot = application
        .devtools_widget_tree(protocol_window(window))
        .unwrap();
    let TreeDelta::Snapshot { root, .. } = &snapshot[0] else {
        panic!("snapshot");
    };
    root.id
}

fn padding_id(app: &Application, window: WindowId) -> incular_devtools_protocol::DevWidgetId {
    let snapshot = app.devtools_widget_tree(protocol_window(window)).unwrap();
    let TreeDelta::Snapshot { root, nodes, .. } = &snapshot[0] else {
        panic!("live snapshot");
    };
    std::iter::once(root.as_ref())
        .chain(nodes)
        .find(|node| node.type_name == "Padding")
        .expect("the editable mounted padding")
        .id
}

const PRESS: InspectInput = InspectInput {
    moved: false,
    pressed: true,
    released: false,
};
const RELEASE: InspectInput = InspectInput {
    moved: false,
    pressed: false,
    released: true,
};
const MOVE: InspectInput = InspectInput {
    moved: true,
    pressed: false,
    released: false,
};

#[test]
fn idle_state_never_captures_pointer_input() {
    let (application, window) = application();
    let mut state = DevToolsState::new(None);
    assert!(!state.captures_pointer(window));
    assert!(!state.inspect_pointer(&application, window, Offset::new(5., 5.), PRESS));
    assert!(!state.inspect_pointer(&application, window, Offset::new(5., 5.), RELEASE));
}

#[test]
fn press_over_empty_space_keeps_selecting_and_swallows_the_release() {
    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    state.begin_inspection(window);
    // Far outside the 200x120 window: nothing to hit.
    let nowhere = Offset::new(9_000., 9_000.);
    assert!(state.inspect_pointer(&application, window, nowhere, PRESS));
    assert!(
        state.is_selecting(window),
        "an empty press must not end the mode"
    );
    assert!(state.inspect_pointer(&application, window, nowhere, RELEASE));
    assert!(state.is_selecting(window));
    assert!(state.captures_pointer(window));
}

#[test]
fn a_pick_ends_the_mode_but_captures_until_the_matching_release() {
    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    state.begin_inspection(window);
    let inside = Offset::new(20., 20.);
    assert!(state.inspect_pointer(&application, window, inside, MOVE));
    assert!(state.is_selecting(window));
    assert!(state.inspect_pointer(&application, window, inside, PRESS));
    assert!(
        !state.is_selecting(window),
        "the pick ends Select Widget mode"
    );
    assert!(state.captures_pointer(window), "the gesture stays captured");
    // Drag moves of the consumed gesture never reach the app.
    assert!(state.inspect_pointer(&application, window, inside, MOVE));
    assert!(state.inspect_pointer(&application, window, inside, RELEASE));
    assert!(!state.captures_pointer(window));
    // The next gesture belongs to the application again.
    assert!(!state.inspect_pointer(&application, window, inside, PRESS));
    assert!(!state.inspect_pointer(&application, window, inside, RELEASE));
}

#[test]
fn stopping_inspection_does_not_leak_the_release_of_a_consumed_press() {
    use incular_core::PointerPhase::{Down, Up};

    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    for (i, (point, active_after_press)) in [
        (Offset::new(20., 20.), false),
        (Offset::new(250., 20.), true),
    ]
    .into_iter()
    .enumerate()
    {
        let start = Instant::now() + Duration::from_millis(i as u64 * 100);
        state.begin_inspection(window);
        assert!(dispatch_inspected_touch(
            &mut state,
            &mut application,
            window,
            Down,
            point,
            start
        ));
        assert_eq!(state.is_selecting(window), active_after_press);
        assert_eq!(state.cancel_inspection(window), active_after_press);
        assert!(!state.is_selecting(window));
        assert!(dispatch_inspected_touch(
            &mut state,
            &mut application,
            window,
            Up,
            point,
            start + Duration::from_millis(16),
        ));
        assert!(!state.captures_pointer(window));
    }
    state.begin_inspection(window);
    assert!(state.cancel_inspection(window));
    assert!(!state.captures_pointer(window));
    let t = Instant::now() + Duration::from_millis(250);
    let point = Offset::new(20., 20.);
    assert!(!dispatch_inspected_touch(
        &mut state,
        &mut application,
        window,
        Down,
        point,
        t
    ));
    assert!(!dispatch_inspected_touch(
        &mut state,
        &mut application,
        window,
        Up,
        point,
        t + Duration::from_millis(16),
    ));
}

#[test]
fn inspect_mode_draws_a_window_border_only_while_active() {
    let (_application, window) = application();
    let mut state = DevToolsState::new(None);
    let size = Size::new(200., 120.);
    let mut idle = DisplayList::new();
    state.paint_overlay(window, size, &mut idle);
    assert!(idle.is_empty());
    state.begin_inspection(window);
    let mut active = DisplayList::new();
    state.paint_overlay(window, size, &mut active);
    assert!(active.len() >= 8, "two stacked frames of four edges");
}

#[test]
fn flashes_fade_out_and_request_redraws_until_done() {
    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    state.set_option(DebugOption::HighlightBuild, true);
    state.set_option(DebugOption::HighlightLayout, true);
    state.frame_update(&application, window);
    assert!(!state.wants_redraw(window), "nothing changed yet");

    let id = padding_id(&application, window);
    assert!(application.devtools_edit_property(id, "padding", &DebugValue::Insets([30.; 4])));
    frame(&mut application, window);
    state.frame_update(&application, window);
    assert!(state.wants_redraw(window), "a fresh flash keeps redrawing");

    let size = Size::new(200., 120.);
    let mut fresh = DisplayList::new();
    state.paint_overlay(window, size, &mut fresh);
    assert!(!fresh.is_empty(), "the flash is painted");

    std::thread::sleep(Duration::from_millis(560));
    assert!(!state.wants_redraw(window), "the fade finished");
    let mut faded = DisplayList::new();
    state.paint_overlay(window, size, &mut faded);
    assert!(faded.is_empty(), "expired flashes draw nothing");
    state.frame_update(&application, window);
    assert!(!state.wants_redraw(window));
}

#[test]
fn repaint_rainbow_outlines_persist_and_rotate() {
    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    state.set_option(DebugOption::RepaintRainbow, true);
    state.frame_update(&application, window);
    let id = padding_id(&application, window);
    let size = Size::new(200., 120.);
    let mut commands = Vec::new();
    for edge in [12., 14., 16.] {
        assert!(application.devtools_edit_property(id, "padding", &DebugValue::Insets([edge; 4])));
        frame(&mut application, window);
        state.frame_update(&application, window);
        let mut list = DisplayList::new();
        state.paint_overlay(window, size, &mut list);
        commands.push(format!("{:?}", list.commands()));
        // Persistent: no redraw is requested for the rainbow itself.
        assert!(!state.wants_redraw(window));
    }
    assert!(commands.iter().all(|list| list.len() > 2));
    assert_ne!(commands[0], commands[1], "colour rotates per repaint");
    assert_ne!(commands[1], commands[2]);
    // Still drawn long after the repaint, until the option is turned off.
    std::thread::sleep(Duration::from_millis(560));
    let mut later = DisplayList::new();
    state.paint_overlay(window, size, &mut later);
    assert_eq!(format!("{:?}", later.commands()), commands[2]);
    state.set_option(DebugOption::RepaintRainbow, false);
    state.frame_update(&application, window);
    let mut off = DisplayList::new();
    state.paint_overlay(window, size, &mut off);
    assert!(off.is_empty());
}

#[test]
fn performance_overlay_draws_recent_frames_only_when_enabled() {
    let (_application, window) = application();
    let mut state = DevToolsState::new(None);
    let size = Size::new(400., 300.);
    for index in 0..300_u32 {
        state.record_frame_sample(
            window,
            FrameSample {
                cpu_us: 2_000 + index * 10,
                gpu_us: Some(1_000),
                budget_us: Some(16_667),
            },
        );
    }
    let mut off = DisplayList::new();
    state.paint_overlay(window, size, &mut off);
    assert!(off.is_empty());
    state.set_option(DebugOption::PerformanceOverlay, true);
    let mut on = DisplayList::new();
    state.paint_overlay(window, size, &mut on);
    // Bounded by the 120-frame window: two rows of bars plus chrome and labels.
    assert!(on.len() > 240 && on.len() < 400, "{}", on.len());
}

#[test]
fn flutter350_debug_overlay_reads_and_toggles_do_not_wake_an_idle_window() {
    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    for option in [DebugOption::RepaintRainbow, DebugOption::PerformanceOverlay] {
        assert!(!state.option_enabled(option));
        assert!(!application.frame_requested(window));
        assert!(!state.wants_redraw(window));
        for enabled in [true, true, false, false] {
            state.set_option(option, enabled);
            for _ in 0..2 {
                assert_eq!(state.option_enabled(option), enabled);
                assert!(!application.frame_requested(window));
                assert!(!state.wants_redraw(window));
            }
        }
    }
}

#[test]
fn leaving_a_hit_clears_the_old_hover_without_ending_inspection() {
    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    let size = Size::new(200., 120.);
    let overlay = |state: &DevToolsState| {
        let mut list = DisplayList::new();
        state.paint_overlay(window, size, &mut list);
        list
    };

    state.begin_inspection(window);
    let frame_only = overlay(&state);
    let hit = Offset::new(20., 20.);
    assert!(state.inspect_pointer(&application, window, hit, MOVE));
    assert!(overlay(&state).len() > frame_only.len());

    let empty = Offset::new(9_000., 9_000.);
    assert!(state.inspect_pointer(&application, window, empty, MOVE));
    assert_eq!(
        overlay(&state).commands(),
        frame_only.commands(),
        "the previous highlight and label have to disappear"
    );
    assert!(state.is_selecting(window));
    assert!(state.inspect_pointer(&application, window, hit, MOVE));
    assert!(overlay(&state).len() > frame_only.len());
    assert!(state.leave_inspection_hover(window));
    assert_eq!(overlay(&state).commands(), frame_only.commands());
    assert!(state.is_selecting(window));
    assert!(!state.leave_inspection_hover(window));
    assert!(state.inspect_pointer(&application, window, hit, MOVE));
    assert!(overlay(&state).len() > frame_only.len());
    state.begin_inspection(window);
    assert_eq!(overlay(&state).commands(), frame_only.commands());
}

#[test]
fn a_singular_paint_transform_is_safe_to_inspect_and_excludes_its_text() {
    use incular_config::TextDirection;
    use incular_core::Transform as Affine;
    use incular_widgets::{Directionality, Stack, Text, Transform};

    let mut app = Application::new(|_| {
        Directionality::new(
            TextDirection::Ltr,
            Transform::new(
                Affine::scale(0.),
                Stack::new([Text::new("a"), Text::new("b"), Text::new("c")]),
            ),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    let _ = app
        .run_window_frame_at(
            window,
            Constraints::tight(Size::new(800., 600.)),
            Instant::now(),
        )
        .unwrap()
        .expect("singular subtree finished layout");
    let mut state = DevToolsState::new(None);
    state.begin_inspection(window);
    let center = Offset::new(400., 300.);
    if let Some((id, _)) = app.devtools_hit_test(window, center) {
        let details = app.devtools_node_details(id).unwrap();
        assert_ne!(details.type_name, "Text", "collapsed text is not a hit");
    }
    assert!(state.inspect_pointer(&app, window, center, MOVE));
    assert!(state.inspect_pointer(&app, window, center, PRESS));
    assert!(state.inspect_pointer(&app, window, center, RELEASE));
}

#[test]
fn a_zero_area_window_has_no_inspector_pixels_and_does_not_crash() {
    let mut app = Application::new(|_| {
        incular_widgets::WidgetsApp::empty()
            .builder(|_| incular_widgets::Placeholder::new().into())
            .into()
    })
    .unwrap();
    let window = app.primary_window();
    let _ = app
        .run_window_frame_at(window, Constraints::tight(Size::ZERO), Instant::now())
        .unwrap()
        .expect("zero-area app finished layout");
    assert!(app.devtools_hit_test(window, Offset::ZERO).is_none());

    let mut state = DevToolsState::new(None);
    state.begin_inspection(window);
    let mut overlay = DisplayList::new();
    state.paint_overlay(window, Size::ZERO, &mut overlay);
    assert!(overlay.is_empty());
    assert!(state.inspect_pointer(&app, window, Offset::ZERO, PRESS));
    assert!(state.inspect_pointer(&app, window, Offset::ZERO, RELEASE));
}

#[test]
fn selected_geometry_is_window_local_and_follows_its_retained_layout() {
    use incular_devtools_protocol::{DevWidgetId, ErrorCode};
    use incular_platform::WindowOptions;

    let (mut app, primary) = application();
    let other = app
        .open_window(
            WindowOptions::default(),
            incular_widgets::Padding::all(15., Widget::box_(Size::new(60., 40.), Color::WHITE))
                .into(),
        )
        .unwrap()
        .id();
    frame(&mut app, primary);
    frame(&mut app, other);

    let id = root_id(&app, other);
    let mut state = DevToolsState::new(None);
    state.set_option(DebugOption::PaddingContent, true);
    state.set_option(DebugOption::Baselines, true);
    state.set_option(DebugOption::Clips, true);
    state.highlight_node(&app, other, Some(id)).unwrap();
    let overlay = |state: &DevToolsState, window| {
        let mut list = DisplayList::new();
        state.paint_overlay(window, Size::new(200., 120.), &mut list);
        list
    };
    assert!(overlay(&state, primary).is_empty());
    let before = overlay(&state, other);
    assert!(!before.is_empty());

    // A delayed clear from another inspector tab cannot remove this target.
    state.highlight_node(&app, primary, None).unwrap();
    assert_eq!(overlay(&state, other).commands(), before.commands());
    assert_eq!(
        state.highlight_node(&app, other, Some(DevWidgetId::new(u64::MAX, 1))),
        Err(ErrorCode::UnknownId)
    );
    assert_eq!(overlay(&state, other).commands(), before.commands());

    app.note_frame_requested(other);
    let _ = app
        .run_window_frame_at(
            other,
            Constraints::tight(Size::new(140., 90.)),
            Instant::now(),
        )
        .unwrap()
        .expect("selected window completed its new layout");
    state.frame_update(&app, other);
    assert_ne!(overlay(&state, other).commands(), before.commands());
    assert!(overlay(&state, primary).is_empty());

    state.highlight_node(&app, other, None).unwrap();
    assert!(overlay(&state, other).is_empty());
}

#[test]
fn a_long_press_used_to_inspect_does_not_reach_the_application_gesture() {
    use std::{cell::Cell, rc::Rc};

    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
    use incular_platform::{PlatformEvent, WindowEvent};
    use incular_widgets::{GestureDetector, HitTestBehavior};

    let callbacks = Rc::new(Cell::new(0));
    let mut application = Application::new({
        let callbacks = callbacks.clone();
        move |_| {
            let callbacks = callbacks.clone();
            GestureDetector::new(Widget::box_(Size::new(200., 120.), Color::WHITE))
                .behavior(HitTestBehavior::Opaque)
                .on_long_press(move || callbacks.set(callbacks.get() + 1))
                .into()
        }
    })
    .unwrap();
    let window = application.primary_window();
    let mut picker = DevToolsState::new(None);
    let start = Instant::now();
    let bounds = Constraints::tight(Size::new(200., 120.));
    let render = |application: &mut Application, elapsed| {
        application
            .run_window_frame_at(window, bounds, start + Duration::from_millis(elapsed))
            .unwrap()
            .expect("the window participates in the input test");
    };
    render(&mut application, 0);

    let dispatch =
        |picker: &mut DevToolsState, application: &mut Application, phase, pointer, elapsed| {
            let position = Offset::new(30., 20.);
            let down = phase == PointerPhase::Down;
            let event = PlatformEvent::InputAt {
                input: InputEvent::PointerWithMetadata {
                    pointer,
                    device: 1,
                    kind: PointerDeviceKind::Touch,
                    buttons: if down { PRIMARY_POINTER_BUTTON } else { 0 },
                    button: Some(PRIMARY_POINTER_BUTTON),
                    sample: PointerSampleMetadata::EMPTY,
                    phase,
                    position,
                },
                time: start + Duration::from_millis(elapsed),
                embedder_id: 0,
            };
            // A touchscreen contact need not be near the last mouse cursor.
            let captured = picker.inspect_platform_input(
                application,
                window,
                Offset::new(5000., 5000.),
                false,
                [&event],
            );
            if !captured {
                application.handle_window_event(WindowEvent::platform(window, event));
            }
            captured
        };
    picker.begin_inspection(window);
    assert!(dispatch(
        &mut picker,
        &mut application,
        PointerPhase::Down,
        1,
        10
    ));
    assert!(
        !picker.is_selecting(window),
        "the contact, not the mouse, picked a widget"
    );
    render(&mut application, 660);
    assert!(dispatch(
        &mut picker,
        &mut application,
        PointerPhase::Up,
        1,
        670
    ));
    assert_eq!(callbacks.get(), 0);
    assert!(!picker.captures_pointer(window));

    assert!(!dispatch(
        &mut picker,
        &mut application,
        PointerPhase::Down,
        2,
        700
    ));
    render(&mut application, 1350);
    assert!(!dispatch(
        &mut picker,
        &mut application,
        PointerPhase::Up,
        2,
        1360
    ));
    assert_eq!(
        callbacks.get(),
        1,
        "the same mounted target accepts a real hold"
    );
}

/// widget_inspector_test.dart:727 and :3401. An opaque entry keeps its
/// covered predecessor mounted offstage, and explicit selection clears
/// the alternatives produced by the previous physical pick.
#[test]
fn inspector_pick_keeps_visible_overlaps_and_discards_offstage_and_stale_candidates() {
    use incular_config::TextDirection;
    use incular_navigation::{Overlay, OverlayEntry};
    use incular_widgets::{Directionality, Positioned, Stack, Text};

    let overlay = Overlay::new();
    let entry = |width: f32| {
        let text = Text::new(format!("entry {width}"));
        let text = Widget::from(text).with_key(width as u64);
        let entry = OverlayEntry::new(Stack::new([Positioned::new(text)
            .left(0.)
            .top(0.)
            .width(width)
            .height(100.)]));
        entry.set_maintain_state(true);
        entry
    };
    let behind = entry(94.);
    let opaque = entry(95.);
    opaque.set_opaque(true);
    let front = entry(96.);
    for entry in [&behind, &opaque, &front] {
        overlay.insert(entry.clone());
    }
    let mut app =
        Application::new(move |_| Directionality::new(TextDirection::Ltr, overlay.host()).into())
            .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    assert!(behind.mounted() && opaque.mounted() && front.mounted());

    let point = Offset::new(48., 50.);
    let candidates = app.devtools_inspector_candidates(window, point);
    let widths = candidates
        .iter()
        .filter_map(|(id, bounds)| {
            (app.devtools_node_details(*id).unwrap().type_name == "Text").then_some(bounds[2])
        })
        .collect::<Vec<_>>();
    assert_eq!(widths, [95., 96.]);

    let mut picker = DevToolsState::new(None);
    picker.begin_inspection(window);
    assert!(picker.inspect_pointer(&app, window, point, PRESS));
    assert!(picker.inspect_pointer(&app, window, point, RELEASE));
    assert_eq!(
        picker.inspection_candidates().first(),
        candidates.first().map(|(id, _)| id)
    );
    assert_eq!(candidates[0].1[2], 95.);
    let &second = picker
        .inspection_candidates()
        .iter()
        .find(|id| {
            candidates
                .iter()
                .any(|(candidate, bounds)| id == &candidate && bounds[2] == 96.)
        })
        .expect("two live painted alternatives");
    picker.highlight_node(&app, window, Some(second)).unwrap();
    assert!(picker.inspection_candidates().is_empty());
    let mut paint = DisplayList::new();
    picker.paint_overlay(window, Size::new(200., 120.), &mut paint);
    assert!(
        !paint.is_empty(),
        "explicit selection still draws its highlight"
    );
}

#[test]
fn a_defunct_pick_is_removed_after_rebuild_and_its_id_cannot_reselect_a_replacement() {
    use incular_devtools_protocol::ErrorCode;
    use incular_runtime::Signal;
    use incular_widgets::{Builder, Center};

    let changed = Signal::new(false);
    let mut app = Application::new({
        let changed = changed.clone();
        move |_| {
            let changed = changed.clone();
            Center::new(Builder::new(move |_| {
                let replacement = changed.get();
                Widget::box_(
                    Size::new(40., 30.),
                    if replacement {
                        Color::BLACK
                    } else {
                        Color::WHITE
                    },
                )
                .with_key(if replacement { "b" } else { "a" })
            }))
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let point = Offset::new(100., 60.);
    let old = app.devtools_inspector_candidates(window, point)[0].0;
    let mut picker = DevToolsState::new(None);
    picker.begin_inspection(window);
    assert!(picker.inspect_pointer(&app, window, point, PRESS));
    assert!(picker.inspect_pointer(&app, window, point, RELEASE));
    assert!(picker.inspection_candidates().contains(&old));

    let mut selected = DevToolsState::new(None);
    selected.highlight_node(&app, window, Some(old)).unwrap();
    assert!(changed.set(true));
    frame(&mut app, window);
    picker.frame_update(&app, window);
    selected.frame_update(&app, window);
    assert!(!picker.inspection_candidates().contains(&old));
    assert!(app.devtools_node_details(old).is_err());
    let mut paint = DisplayList::new();
    selected.paint_overlay(window, Size::new(200., 120.), &mut paint);
    assert!(
        paint.is_empty(),
        "there is no stale selected-widget outline"
    );
    assert_eq!(
        selected.highlight_node(&app, window, Some(old)),
        Err(ErrorCode::UnknownId)
    );
    let new = app.devtools_inspector_candidates(window, point)[0].0;
    assert_ne!(new, old);
    selected.highlight_node(&app, window, Some(new)).unwrap();
    selected.paint_overlay(window, Size::new(200., 120.), &mut paint);
    assert!(!paint.is_empty());

    // Rejecting a stale remote request is non-destructive: it does not
    // clear a different valid explicit selection made in the meantime.
    assert_eq!(
        selected.highlight_node(&app, window, Some(old)),
        Err(ErrorCode::UnknownId)
    );
    let mut after = DisplayList::new();
    selected.paint_overlay(window, Size::new(200., 120.), &mut after);
    assert_eq!(after.commands(), paint.commands());
}

#[test]
fn a_deep_painted_pick_preserves_live_bounds_through_ancestor_transform() {
    use incular_core::Transform as Affine;
    use incular_widgets::{Center, Padding, Transform};

    let mut app = Application::new(|_| {
        let mut scene = Widget::from(Transform::new(
            Affine::translation(Offset::new(9., 11.)),
            Center::new(Widget::box_(Size::new(40., 30.), Color::WHITE)),
        ));
        for _ in 0..128 {
            scene = Padding::all(0., scene).into();
        }
        scene
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let results = app.devtools_inspector_candidates(window, Offset::new(100., 67.));
    assert!(results.len() > 128);
    let (id, bounds) = results[0];
    assert_eq!(bounds, [89., 56., 40., 30.]);
    assert_eq!(
        app.devtools_window_node_overlay_geometry(window, id)
            .unwrap()
            .bounds,
        bounds,
    );
}

fn inspector_route_text(label: &'static str, width: f32) -> Widget {
    use incular_widgets::{Center, SizedBox, Text};
    Center::new(SizedBox::from_size(Size::new(width, 30.)).child(Text::new(label))).into()
}

fn picked_text_widths(app: &Application, window: WindowId, point: Offset) -> Vec<f32> {
    let candidates = app.devtools_inspector_candidates(window, point);
    let mut picker = DevToolsState::new(None);
    picker.begin_inspection(window);
    assert!(picker.inspect_pointer(app, window, point, PRESS));
    assert!(picker.inspect_pointer(app, window, point, RELEASE));
    assert_eq!(
        picker.inspection_candidates(),
        candidates.iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    candidates
        .into_iter()
        .filter_map(|(id, rect)| {
            (app.devtools_node_details(id).unwrap().type_name == "Text").then_some(rect[2])
        })
        .collect()
}

/// widget_inspector_test.dart:3246. Use physically overlapping, painted route
/// text; a smaller background target would otherwise win the pick.
#[test]
fn inspector_candidates_are_scoped_to_the_current_painted_route() {
    use incular_config::TextDirection;
    use incular_navigation::{Navigator, Route, RoutePresentation};
    use incular_runtime::RouteOutlet;
    use incular_widgets::Directionality;

    let nav = Navigator::new();
    nav.push(Route::new("behind", inspector_route_text("behind", 40.)));
    nav.push(
        Route::new("sheet", inspector_route_text("sheet", 92.))
            .presentation(RoutePresentation::popup(None)),
    );
    let mut app = Application::new(move |context| {
        let outlet = RouteOutlet::new(&nav, &context.task_scope());
        Directionality::new(TextDirection::Ltr, outlet.widget()).into()
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let tree = app.devtools_widget_tree(protocol_window(window)).unwrap();
    let TreeDelta::Snapshot { nodes, .. } = &tree[0] else {
        panic!("tree snapshot")
    };
    assert_eq!(
        nodes.iter().filter(|node| node.type_name == "Text").count(),
        2
    );
    assert_eq!(
        picked_text_widths(&app, window, Offset::new(100., 60.)),
        [92.]
    );
}

/// widget_inspector_test.dart:3317. An inner navigator is scoped separately
/// even when its current route carries the same numeric ID as the outer one.
#[test]
fn inspector_pick_prefers_the_nested_navigator_over_its_outer_overlay_route() {
    use incular_config::TextDirection;
    use incular_navigation::{Navigator, Route, RoutePresentation};
    use incular_runtime::RouteOutlet;
    use incular_widgets::{Center, Directionality, SizedBox, Stack};

    let mut app = Application::new(move |context| {
        let scope = context.task_scope();
        let outer = Navigator::new();
        let nested = Navigator::new();
        outer.push(Route::new(
            "before-overlay",
            inspector_route_text("base", 44.),
        ));
        nested.push(Route::new(
            "before-inner",
            inspector_route_text("before", 42.),
        ));
        let nested_id = nested.push(Route::new("nested", inspector_route_text("inside", 60.)));
        let inside = RouteOutlet::new(&nested, &scope).widget();
        let layer = Stack::new([
            inspector_route_text("outer", 95.),
            Center::new(SizedBox::square(120.).child(inside)).into(),
        ]);
        let outer_id =
            outer.push(Route::new("overlay", layer).presentation(RoutePresentation::popup(None)));
        assert_eq!(
            nested_id, outer_id,
            "exercise overlapping numeric route IDs"
        );
        Directionality::new(
            TextDirection::Ltr,
            RouteOutlet::new(&outer, &scope).widget(),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    assert_eq!(
        picked_text_widths(&app, window, Offset::new(100., 60.)),
        [60.]
    );
}

fn inspector_abc() -> (Application, WindowId) {
    use incular_widgets::{
        Column, Directionality, DisableWidgetInspectorScope, EnableWidgetInspectorScope, Stack,
        Text, TextDirection,
    };
    let mut app = Application::new(|_| {
        let text = |label| Widget::from(Text::new(label).text_direction(TextDirection::Ltr));
        let hidden = Column::new([
            text("implementation"),
            EnableWidgetInspectorScope::new(text("visible")).into(),
        ]);
        Directionality::new(
            TextDirection::Ltr,
            Stack::new([
                text("a"),
                text("b"),
                text("c"),
                DisableWidgetInspectorScope::new(hidden).into(),
            ]),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    (app, window)
}

/// widget_inspector_test.dart:1862.
#[test]
fn parent_chain_is_root_first_with_exact_sibling_order_and_child_indices() {
    let (app, window) = inspector_abc();
    let id = protocol_window(window);
    let tree = app.devtools_widget_tree(id).unwrap();
    let TreeDelta::Snapshot { root, nodes, .. } = &tree[0] else {
        panic!("tree snapshot")
    };
    let b = nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("b"))
        .unwrap();
    let before = app.window_diagnostics(window);
    let path = app.devtools_parent_chain(id, b.id).unwrap();
    // The full chain can include framework wrappers omitted from snapshots.
    assert!(path.iter().any(|entry| entry.node.id == root.id));
    assert_eq!(
        app.devtools_parent_chain(id, path[0].node.id)
            .unwrap()
            .len(),
        1
    );
    for pair in path.windows(2) {
        let index = pair[0].child_index.expect("ancestor has a next child");
        assert_eq!(pair[0].children[index], pair[1].node);
    }
    let selected = path.last().unwrap();
    assert_eq!(selected.node.id, b.id);
    assert_eq!(selected.node.label.as_deref(), Some("b"));
    assert_eq!(selected.child_index, None);
    assert!(selected.children.is_empty());

    let stack = &path[path.len() - 2];
    assert_eq!(stack.node.type_name, "Stack");
    assert_eq!(stack.child_index, Some(1));
    assert_eq!(stack.children.len(), 4);
    assert_eq!(
        stack
            .children
            .iter()
            .map(|node| node.label.as_deref())
            .collect::<Vec<_>>(),
        [Some("a"), Some("b"), Some("c"), None],
    );
    assert_eq!(stack.children[3].type_name, "DisableWidgetInspectorScope");
    assert_eq!(app.window_diagnostics(window), before);
}

/// widget_inspector_test.dart:1930.
#[test]
fn children_promote_the_reenabled_widget_in_place_without_exposing_scaffolding() {
    let (app, window) = inspector_abc();
    let id = protocol_window(window);
    let tree = app.devtools_widget_tree(id).unwrap();
    let TreeDelta::Snapshot { root, nodes, .. } = &tree[0] else {
        panic!("tree snapshot")
    };
    let stack = std::iter::once(root.as_ref())
        .chain(nodes)
        .find(|node| node.type_name == "Stack")
        .unwrap();
    let children = app.devtools_inspector_children(id, stack.id).unwrap();
    assert_eq!(
        children
            .iter()
            .map(|node| node.label.as_deref().unwrap())
            .collect::<Vec<_>>(),
        ["a", "b", "c", "visible"],
    );
    for child in children {
        assert!(
            app.devtools_inspector_children(id, child.id)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            app.devtools_parent_chain(id, child.id)
                .unwrap()
                .last()
                .unwrap()
                .node,
            child
        );
    }
}

/// widget_inspector_test.dart:2813 and :2878 (scope visibility).
#[test]
fn full_snapshot_promotes_reenabled_children_and_preserves_logical_ancestry() {
    let (app, window) = inspector_abc();
    let id = protocol_window(window);
    let before = app.window_diagnostics(window);
    let tree = app.devtools_widget_tree(id).unwrap();
    let TreeDelta::Snapshot {
        root,
        nodes,
        truncated,
        ..
    } = &tree[0]
    else {
        panic!("tree snapshot")
    };
    assert!(!truncated);
    let stack = std::iter::once(root.as_ref())
        .chain(nodes)
        .find(|node| node.type_name == "Stack")
        .unwrap();
    let children = stack
        .child_ids
        .iter()
        .map(|child| nodes.iter().find(|node| node.id == *child).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        children
            .iter()
            .map(|child| child.label.as_deref())
            .collect::<Vec<_>>(),
        [Some("a"), Some("b"), Some("c"), Some("visible")],
    );
    assert!(children.iter().all(|child| child.parent == Some(stack.id)));
    assert!(!nodes.iter().any(|node| {
        node.label.as_deref() == Some("implementation") || node.type_name == "Column"
    }));
    let path = app
        .devtools_parent_chain(id, children[3].id)
        .expect("logical path stays available for a promoted child");
    assert!(path.iter().any(|step| {
        step.node.type_name == "DisableWidgetInspectorScope" && step.child_index.is_some()
    }));
    assert!(path.iter().any(|step| {
        step.node.type_name == "EnableWidgetInspectorScope" && step.child_index.is_some()
    }));
    assert_eq!(app.window_diagnostics(window), before);
}

#[test]
fn hierarchy_uses_the_requested_window_and_rejects_stale_or_overflowed_ids() {
    use incular_devtools_protocol::{DevWidgetId, ErrorCode};
    use incular_platform::WindowOptions;
    use incular_widgets::{Stack, Text, TextDirection};

    let (mut app, window) = inspector_abc();
    let id = protocol_window(window);
    let second = app
        .open_window(
            WindowOptions::default(),
            Stack::new([Text::new("second").text_direction(TextDirection::Ltr)]).into(),
        )
        .unwrap()
        .id();
    frame(&mut app, second);
    let second_id = protocol_window(second);
    let root = root_id(&app, second);
    assert_eq!(
        app.devtools_inspector_children(second_id, root).unwrap()[0]
            .label
            .as_deref(),
        Some("second")
    );
    assert_ne!(
        app.devtools_inspector_children(id, root)
            .unwrap_or_default(),
        app.devtools_inspector_children(second_id, root).unwrap(),
    );
    assert_eq!(
        app.devtools_inspector_children(
            DevWindowId::new(id.index() + u64::from(u32::MAX) + 1, id.generation()),
            root,
        ),
        Err(ErrorCode::StaleId)
    );
    assert_eq!(
        app.devtools_parent_chain(id, DevWidgetId::new(root.index(), u64::MAX)),
        Err(ErrorCode::StaleId)
    );
    assert!(app.close_window(second));
    assert_eq!(
        app.devtools_parent_chain(second_id, root),
        Err(ErrorCode::StaleId)
    );
}

/// widget_inspector_test.dart:3507 and :3570, through the authenticated
/// desktop command pump rather than direct Application calls.
#[test]
fn hierarchy_round_trips_through_the_live_target_service() {
    use incular_desktop::devtools_runner::RendererMemory;
    use incular_devtools::{discovery::list_sessions, session::SessionConfig};
    use incular_devtools_protocol::{
        DEVTOOLS_VERSION, DebugValue, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod,
        ResponsePayload,
    };
    use std::{
        net::TcpStream,
        sync::{Arc, mpsc},
    };
    use tungstenite::Message as Frame;

    let (mut app, window) = inspector_abc();
    let window = protocol_window(window);
    let tree = app.devtools_widget_tree(window).unwrap();
    let TreeDelta::Snapshot { root, nodes, .. } = &tree[0] else {
        panic!("tree snapshot")
    };
    let stack = std::iter::once(root.as_ref())
        .chain(nodes)
        .find(|node| node.type_name == "Stack")
        .unwrap()
        .id;
    let b = nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("b"))
        .unwrap()
        .id;

    let name = format!(
        "inspector-hierarchy-{}",
        incular_devtools::session::generate_token().unwrap()
    );
    let (wake, wakes) = mpsc::channel();
    let agent = incular_devtools::spawn(
        SessionConfig {
            app_name: name.clone(),
        },
        app.tokio_handle(),
        Arc::new(move || {
            let _ = wake.send(());
        }),
    )
    .unwrap();
    let (record, _) = list_sessions()
        .into_iter()
        .find(|(record, _)| record.app_name == name)
        .unwrap();
    let mut state = DevToolsState::new(Some(agent));

    std::thread::scope(|scope| {
        let (done, finished) = mpsc::channel();
        let client = scope.spawn(move || {
            let timeout = Duration::from_secs(5);
            let tcp =
                TcpStream::connect_timeout(&([127, 0, 0, 1], record.port).into(), timeout).unwrap();
            tcp.set_read_timeout(Some(timeout)).unwrap();
            tcp.set_write_timeout(Some(timeout)).unwrap();
            let (mut socket, _) =
                tungstenite::client(format!("ws://127.0.0.1:{}/", record.port), tcp).unwrap();
            let hello = Hello {
                protocol_version: PROTOCOL_VERSION,
                devtools_version: DEVTOOLS_VERSION.into(),
                kind: PeerKind::Devtools,
                auth_token: record.auth_token,
                take_over: false,
            };
            socket
                .send(Frame::Text(serde_json::to_string(&hello).unwrap()))
                .unwrap();
            assert!(matches!(
                serde_json::from_str::<Message>(socket.read().unwrap().to_text().unwrap()).unwrap(),
                Message::Response {
                    request_id: 0,
                    payload: Ok(ResponsePayload::TargetInfo(_))
                }
            ));

            let mut request = |request_id, body| {
                let message = Message::Request { request_id, body };
                socket
                    .send(Frame::Text(serde_json::to_string(&message).unwrap()))
                    .unwrap();
                let message =
                    serde_json::from_str::<Message>(socket.read().unwrap().to_text().unwrap())
                        .unwrap();
                let Message::Response {
                    request_id: response_id,
                    payload,
                } = message
                else {
                    panic!("expected hierarchy response, got {message:?}")
                };
                assert_eq!(response_id, request_id);
                payload.unwrap()
            };
            let ResponsePayload::ParentChain { path } =
                request(1, RequestMethod::GetParentChain { window, id: b })
            else {
                panic!("expected parent chain")
            };
            let target = path.last().unwrap();
            assert_eq!(target.node.id, b);
            assert!(target.children.is_empty());
            assert_eq!(target.child_index, None);
            for pair in path.windows(2) {
                assert_eq!(pair[0].children[pair[0].child_index.unwrap()], pair[1].node);
            }
            let ResponsePayload::Children { nodes } =
                request(2, RequestMethod::GetChildren { window, id: stack })
            else {
                panic!("expected children")
            };
            assert_eq!(
                nodes
                    .iter()
                    .map(|node| node.label.as_deref().unwrap())
                    .collect::<Vec<_>>(),
                ["a", "b", "c", "visible"],
            );
            assert_eq!(nodes[1], target.node);
            for (i, node) in nodes.iter().enumerate() {
                let ResponsePayload::NodeDetails(details) =
                    request(3 + i as u64, RequestMethod::GetNodeDetails { id: node.id })
                else {
                    panic!("expected mounted widget properties");
                };
                assert_eq!(details.id, node.id);
                assert_eq!(details.window, window);
                assert_eq!(details.type_name, "Text");
                let props = details
                    .properties
                    .iter()
                    .map(|prop| (prop.name.as_str(), &prop.value))
                    .collect::<std::collections::HashMap<_, _>>();
                assert_eq!(props.len(), details.properties.len());
                assert_eq!(
                    props.get("text"),
                    Some(&&DebugValue::Str(node.label.clone().unwrap()))
                );
                assert_eq!(
                    props.get("textDirection"),
                    Some(&&DebugValue::Enum("Ltr".into()))
                );
                assert!(details.layout.as_ref().unwrap().resolved_size[0] > 0.);
            }
            done.send(()).unwrap();
        });

        let deadline = Instant::now() + Duration::from_secs(6);
        while matches!(finished.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            assert!(Instant::now() < deadline, "DevTools commands must complete");
            if wakes.recv_timeout(Duration::from_millis(10)).is_ok() {
                let _ = state.drain(&mut app, &RendererMemory::default);
            }
        }
        client.join().unwrap();
    });
}

/// Pinned widget_inspector_test.dart:6129, using retained hierarchy and details.
#[test]
fn padding_subtree_reports_only_its_own_text_and_no_text_children() {
    use incular_widgets::{Center, Column, Directionality, Row, Text, TextDirection};

    let mut app = Application::new(|_| {
        let inside = incular_widgets::Padding::all(8., Row::new([Text::new("Hello, World")]));
        let sibling =
            Center::new(Widget::from(Text::new("Hello, World!")).track_inspector_source());
        Directionality::new(
            TextDirection::Ltr,
            Column::new([Widget::from(inside), Widget::from(sibling)]),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let wire_window = protocol_window(window);
    let selected = label_id(&app, window, "Hello, World!");
    let source = app.devtools_node_details(selected).unwrap().source.unwrap();
    assert_eq!(source.file, file!());

    let padding = padding_id(&app, window);
    let rows = app
        .devtools_inspector_children(wire_window, padding)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].type_name, "Row");
    let labels = app
        .devtools_inspector_children(wire_window, rows[0].id)
        .unwrap();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].type_name, "Text");
    assert_eq!(labels[0].label.as_deref(), Some("Hello, World"));
    assert_ne!(labels[0].id, selected);
    let details = app.devtools_node_details(labels[0].id).unwrap();
    assert!(details.properties.iter().any(|item| {
        item.name == "text" && item.value == DebugValue::Str("Hello, World".into())
    }));
    assert!(
        app.devtools_inspector_children(wire_window, labels[0].id)
            .unwrap()
            .is_empty()
    );
    assert!(!app.frame_requested(window));
}

/// Pinned widget_inspector_test.dart:968: select the mounted text, obtain
/// its creation site, and notify the connected inspector exactly once.
#[test]
fn user_pick_reports_the_live_text_and_its_source_over_the_wire() {
    use incular_core::PointerPhase::{Down, Up};
    use incular_desktop::devtools_runner::RendererMemory;
    use incular_devtools::{discovery::list_sessions, session::SessionConfig};
    use incular_devtools_protocol::{
        DEVTOOLS_VERSION, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod,
        ResponsePayload, TargetEvent,
    };
    use incular_widgets::{Directionality, Text, TextDirection};
    use std::{
        net::TcpStream,
        sync::{Arc, mpsc},
    };
    use tungstenite::Message as Frame;

    let label = Widget::from(Text::new("Child 1"));
    let line = line!() + 1;
    let label = label.track_inspector_source();
    let mut app =
        Application::new(move |_| Directionality::new(TextDirection::Ltr, label.clone()).into())
            .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let wire_window = protocol_window(window);
    let expected = label_id(&app, window, "Child 1");
    let point = label_center(&app, window, "Child 1");
    let name = format!(
        "inspector-user-pick-{}",
        incular_devtools::session::generate_token().unwrap()
    );
    let (wake, wakes) = mpsc::channel();
    let agent = incular_devtools::spawn(
        SessionConfig {
            app_name: name.clone(),
        },
        app.tokio_handle(),
        Arc::new(move || {
            let _ = wake.send(());
        }),
    )
    .unwrap();
    let (record, _) = list_sessions()
        .into_iter()
        .find(|(record, _)| record.app_name == name)
        .unwrap();
    let mut state = DevToolsState::new(Some(agent));

    std::thread::scope(|scope| {
        let (armed, ready) = mpsc::channel();
        let client = scope.spawn(move || {
            let timeout = Duration::from_secs(5);
            let tcp =
                TcpStream::connect_timeout(&([127, 0, 0, 1], record.port).into(), timeout).unwrap();
            tcp.set_read_timeout(Some(timeout)).unwrap();
            let (mut socket, _) =
                tungstenite::client(format!("ws://127.0.0.1:{}/", record.port), tcp).unwrap();
            let mut exchange = |outgoing: Option<String>| {
                if let Some(outgoing) = outgoing {
                    socket.send(Frame::Text(outgoing)).unwrap();
                }
                serde_json::from_str::<Message>(socket.read().unwrap().to_text().unwrap()).unwrap()
            };
            let hello = Hello {
                protocol_version: PROTOCOL_VERSION,
                devtools_version: DEVTOOLS_VERSION.into(),
                kind: PeerKind::Devtools,
                auth_token: record.auth_token,
                take_over: false,
            };
            let request = |request_id, body| {
                Some(serde_json::to_string(&Message::Request { request_id, body }).unwrap())
            };
            assert!(matches!(
                exchange(Some(serde_json::to_string(&hello).unwrap())),
                Message::Response {
                    request_id: 0,
                    payload: Ok(ResponsePayload::TargetInfo(_))
                }
            ));
            assert!(matches!(
                exchange(request(
                    1,
                    RequestMethod::StartInspectMode {
                        window: wire_window
                    }
                )),
                Message::Response {
                    request_id: 1,
                    payload: Ok(ResponsePayload::Ok)
                }
            ));
            armed.send(()).unwrap();
            let Message::Event(TargetEvent::WidgetSelectedByUser { window, id }) = exchange(None)
            else {
                panic!("the pick must publish its user selection")
            };
            assert_eq!((window, id), (wire_window, expected));
            let Message::Response {
                request_id: 2,
                payload: Ok(ResponsePayload::NodeDetails(details)),
            } = exchange(request(2, RequestMethod::GetNodeDetails { id }))
            else {
                panic!("the user selection must resolve to one live node, not a second pick event")
            };
            assert_eq!((details.id, details.window), (id, window));
            assert_eq!(details.type_name, "Text");
            assert!(details.render.is_some());
            let source = details
                .source
                .expect("the selected widget's own tracked creation site");
            assert_eq!(source.file, file!());
            assert_eq!((source.line, source.column), (line, 23));
        });

        let deadline = Instant::now() + Duration::from_secs(6);
        while !client.is_finished() {
            assert!(
                Instant::now() < deadline,
                "DevTools user pick must complete"
            );
            if wakes.recv_timeout(Duration::from_millis(10)).is_ok() {
                let _ = state.drain(&mut app, &RendererMemory::default);
            }
            if ready.try_recv().is_ok() {
                let t = Instant::now();
                assert!(dispatch_inspected_touch(
                    &mut state, &mut app, window, Down, point, t
                ));
                assert!(dispatch_inspected_touch(
                    &mut state,
                    &mut app,
                    window,
                    Up,
                    point,
                    t + Duration::from_millis(16)
                ));
            }
        }
        client.join().unwrap();
    });
}

fn label_id(
    app: &Application,
    window: WindowId,
    label: &str,
) -> incular_devtools_protocol::DevWidgetId {
    let snapshot = app.devtools_widget_tree(protocol_window(window)).unwrap();
    let TreeDelta::Snapshot { root, nodes, .. } = &snapshot[0] else {
        panic!("live snapshot");
    };
    std::iter::once(root.as_ref())
        .chain(nodes)
        .find(|node| node.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no live label {label}"))
        .id
}

fn label_center(app: &Application, window: WindowId, name: &str) -> Offset {
    let id = label_id(app, window, name);
    let [x, y, width, height] = app
        .devtools_node_details(id)
        .unwrap()
        .layout
        .unwrap()
        .world_bounds;
    Offset::new(x + width / 2., y + height / 2.)
}

fn selected_label(app: &Application, window: WindowId, picker: &DevToolsState) -> String {
    let id = *picker
        .inspection_candidates()
        .first()
        .expect("picked a widget");
    app.devtools_parent_chain(protocol_window(window), id)
        .unwrap()
        .last()
        .unwrap()
        .node
        .label
        .clone()
        .unwrap()
}

#[test]
fn inspector_smoke_preserves_the_three_mounted_text_nodes() {
    use incular_widgets::{Directionality, Stack, Text, TextDirection};
    let mut app = Application::new(|_| {
        Directionality::new(
            TextDirection::Ltr,
            Stack::new([Text::new("a"), Text::new("b"), Text::new("c")]),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let ids = |app: &Application| {
        let snapshot = app.devtools_widget_tree(protocol_window(window)).unwrap();
        let TreeDelta::Snapshot { nodes, .. } = &snapshot[0] else {
            panic!("live snapshot");
        };
        ["a", "b", "c"].map(|label| {
            nodes
                .iter()
                .find(|node| node.label.as_deref() == Some(label))
                .unwrap()
                .id
        })
    };
    let before = ids(&app);
    let mut picker = DevToolsState::new(None);
    picker.begin_inspection(window);
    picker.frame_update(&app, window);
    assert_eq!(ids(&app), before);
    assert!(picker.cancel_inspection(window));
    frame(&mut app, window);
    assert_eq!(ids(&app), before);
}

fn dispatch_inspected_touch(
    picker: &mut DevToolsState,
    app: &mut Application,
    window: WindowId,
    phase: incular_core::PointerPhase,
    position: Offset,
    time: Instant,
) -> bool {
    dispatch_inspected_touch_id(picker, app, window, 1, phase, position, time)
}

fn dispatch_inspected_touch_id(
    picker: &mut DevToolsState,
    app: &mut Application,
    window: WindowId,
    pointer: u64,
    phase: incular_core::PointerPhase,
    position: Offset,
    time: Instant,
) -> bool {
    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
    use incular_platform::{PlatformEvent, WindowEvent};
    let event = PlatformEvent::InputAt {
        input: InputEvent::PointerWithMetadata {
            pointer,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons: if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position,
        },
        time,
        embedder_id: 0,
    };
    let captured =
        picker.inspect_platform_input(app, window, position, phase == PointerPhase::Move, [&event]);
    if !captured {
        app.handle_window_event(WindowEvent::platform(window, event));
    }
    captured
}

#[test]
fn inspector_drains_only_the_contacts_it_consumed() {
    use incular_core::PointerPhase::{Down, Move, Up};

    let (mut app, window) = application();
    frame(&mut app, window);
    let mut state = DevToolsState::new(None);
    let t = Instant::now();
    let hit = Offset::new(20., 20.);
    let miss = Offset::new(250., 20.);
    let mut send = |state: &mut DevToolsState, id, phase, position, ms| {
        dispatch_inspected_touch_id(
            state,
            &mut app,
            window,
            id,
            phase,
            position,
            t + Duration::from_millis(ms),
        )
    };
    state.begin_inspection(window);
    assert!(send(&mut state, 1, Down, hit, 0));
    assert!(!state.is_selecting(window));
    // A later, unrelated contact belongs to the application in full.
    assert!(!send(&mut state, 2, Down, hit, 10));
    assert!(!send(&mut state, 2, Up, hit, 20));
    assert!(send(&mut state, 1, Move, hit, 25));
    assert!(send(&mut state, 1, Up, hit, 30));
    assert!(!state.captures_pointer(window));

    state.begin_inspection(window);
    assert!(send(&mut state, 3, Down, miss, 100));
    assert!(state.is_selecting(window));
    assert!(send(&mut state, 4, Down, hit, 110));
    assert!(!state.is_selecting(window));
    assert!(send(&mut state, 4, Up, hit, 120));
    assert!(state.captures_pointer(window));
    assert!(send(&mut state, 3, Up, miss, 130));
    assert!(!state.captures_pointer(window));

    // Starting selection must not steal the release of an existing app touch.
    assert!(!send(&mut state, 5, Down, hit, 200));
    state.begin_inspection(window);
    assert!(!send(&mut state, 5, Up, hit, 210));
    assert!(state.is_selecting(window));
    assert!(send(&mut state, 6, Down, hit, 220));
    assert!(send(&mut state, 6, Up, hit, 230));
    assert!(!state.captures_pointer(window));
}

#[test]
fn inspection_consumes_taps_and_pans_but_selects_the_press_target_once() {
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_widgets::{
        Column, Directionality, GestureDetector, HitTestBehavior, SizedBox, Text, TextDirection,
    };
    use std::{cell::RefCell, rc::Rc};
    let taps = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new({
        let taps = taps.clone();
        move |_| {
            let row = |name| {
                let taps = taps.clone();
                Widget::from(
                    GestureDetector::new(
                        SizedBox::new()
                            .width(200.)
                            .height(48.)
                            .child(Text::new(name)),
                    )
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || taps.borrow_mut().push(name)),
                )
            };
            Directionality::new(TextDirection::Ltr, Column::new([row("TOP"), row("BOTTOM")])).into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let top = label_center(&app, window, "TOP");
    let bottom = label_center(&app, window, "BOTTOM");
    let mut picker = DevToolsState::new(None);
    let t = Instant::now();
    let send = |p: &mut DevToolsState, a: &mut Application, phase, point, elapsed| {
        dispatch_inspected_touch(
            p,
            a,
            window,
            phase,
            point,
            t + Duration::from_millis(elapsed),
        )
    };
    for (i, (from, to, expected)) in [
        (top, top, "TOP"),
        (bottom, bottom, "BOTTOM"),
        (bottom, top, "BOTTOM"),
        (top, bottom, "TOP"),
    ]
    .into_iter()
    .enumerate()
    {
        let time = 100 * i as u64;
        picker.begin_inspection(window);
        assert!(send(&mut picker, &mut app, Down, from, time));
        assert!(!picker.is_selecting(window) && picker.captures_pointer(window));
        if from != to {
            assert!(send(&mut picker, &mut app, Move, to, time + 16));
        }
        assert!(send(&mut picker, &mut app, Up, to, time + 32));
        assert!(!picker.captures_pointer(window));
        assert_eq!(selected_label(&app, window, &picker), expected);
        assert!(taps.borrow().is_empty());
    }
    assert!(!send(&mut picker, &mut app, Down, top, 500));
    assert!(!send(&mut picker, &mut app, Up, top, 516));
    assert_eq!(*taps.borrow(), ["TOP"]);
}

#[test]
fn a_picker_gesture_never_scrolls_a_mounted_list_but_later_app_input_does() {
    use incular_core::DragStartBehavior;
    use incular_core::PointerPhase::{Down, Move, Up};
    use incular_widgets::{Column, Directionality, ListView, ScrollController, TextDirection};
    let scroll = ScrollController::new();
    let mut app = Application::new({
        let scroll = scroll.clone();
        move |_| {
            let row = Widget::box_(Size::new(800., 5000.), Color::WHITE).with_key("tall child");
            let list = ListView::new([row])
                .controller(scroll.clone())
                .drag_start_behavior(DragStartBehavior::Down);
            Directionality::new(
                TextDirection::Ltr,
                Column::new([Widget::from(incular_widgets::Expanded::new(list))]),
            )
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    let size = Size::new(800., 600.);
    let base = Instant::now();
    app.run_window_frame_at(window, Constraints::tight(size), base)
        .unwrap();
    let mut picker = DevToolsState::new(None);
    let point = Offset::new(300., 300.);
    let mut send = |picker: &mut DevToolsState, phase, pos, ms| {
        let time = base + Duration::from_millis(ms);
        dispatch_inspected_touch(picker, &mut app, window, phase, pos, time)
    };
    assert_eq!(scroll.max_offset(), 4400.);
    for (i, delta) in [Offset::new(0., -200.), Offset::new(200., 0.)]
        .into_iter()
        .enumerate()
    {
        let t = i as u64 * 100 + 16;
        picker.begin_inspection(window);
        assert!(send(&mut picker, Down, point, t));
        assert!(send(&mut picker, Move, point + delta, t + 16));
        assert!(send(&mut picker, Up, point + delta, t + 64));
        assert_eq!(scroll.offset(), 0.);
    }
    for (i, delta) in [Offset::new(0., -200.), Offset::new(0., 200.)]
        .into_iter()
        .enumerate()
    {
        let t = i as u64 * 500 + 300;
        assert!(!send(&mut picker, Down, point, t));
        assert!(!send(&mut picker, Move, point + delta, t + 32));
        assert_eq!(scroll.offset(), if i == 0 { 200. } else { 0. });
        assert!(!send(&mut picker, Up, point + delta, t + 300));
    }
}

#[test]
fn alternating_inspector_picks_are_scoped_to_the_window_that_owns_each_text() {
    use incular_platform::WindowOptions;
    use incular_widgets::{Center, Text, TextDirection};

    let text = |label| {
        Widget::from(Center::new(
            Text::new(label).text_direction(TextDirection::Ltr),
        ))
    };
    let mut app = Application::new(move |_| text("Child 1")).unwrap();
    let first = app.primary_window();
    let second = app
        .open_window(WindowOptions::default(), text("Child 2"))
        .unwrap()
        .id();
    frame(&mut app, first);
    frame(&mut app, second);

    let mut picker = DevToolsState::new(None);
    let first_target = label_id(&app, first, "Child 1");
    let second_target = label_id(&app, second, "Child 2");
    assert_ne!(first_target, second_target);
    for (window, sibling, label, target) in [
        (first, second, "Child 1", first_target),
        (second, first, "Child 2", second_target),
        (first, second, "Child 1", first_target),
    ] {
        let point = label_center(&app, window, label);
        picker.begin_inspection(window);
        assert!(!picker.inspect_pointer(&app, sibling, point, PRESS));
        assert!(picker.inspect_pointer(&app, window, point, PRESS));
        assert!(picker.inspect_pointer(&app, window, point, RELEASE));
        assert_eq!(picker.inspection_candidates()[0], target);
        assert_eq!(selected_label(&app, window, &picker), label);
    }
}

#[test]
fn inspector_ids_keep_same_shape_window_trees_distinct() {
    use incular_devtools_protocol::ErrorCode;
    use incular_platform::WindowOptions;
    use incular_widgets::{Center, Text, TextDirection};

    let mut app = Application::new(|_| Widget::box_(Size::new(1., 1.), Color::BLACK)).unwrap();
    let mut open = |name| {
        let widget = Center::new(Text::new(name).text_direction(TextDirection::Ltr));
        let id = app
            .open_window(WindowOptions::default(), widget.into())
            .unwrap()
            .id();
        frame(&mut app, id);
        id
    };
    let first = open("first auxiliary");
    let second = open("second auxiliary");
    let a = label_id(&app, first, "first auxiliary");
    let b = label_id(&app, second, "second auxiliary");
    assert_ne!(a, b, "simultaneous trees assign disjoint inspector ids");
    for (window, node, other, label) in [
        (first, a, b, "first auxiliary"),
        (second, b, a, "second auxiliary"),
    ] {
        let window = protocol_window(window);
        let details = app.devtools_node_details(node).unwrap();
        assert_eq!(details.window, window);
        assert!(details.properties.iter().any(|property| {
            property.name == "text" && property.value == DebugValue::Str(label.into())
        }));
        assert!(
            app.devtools_work_counts(window, 32)
                .unwrap()
                .iter()
                .any(|entry| entry.id == node)
        );
        assert_eq!(
            app.devtools_parent_chain(window, other),
            Err(ErrorCode::StaleId)
        );
    }
    assert!(app.close_window(second));
    assert_eq!(app.devtools_node_details(b), Err(ErrorCode::StaleId));
    assert_eq!(
        app.devtools_node_details(a).unwrap().window,
        protocol_window(first)
    );
}

#[test]
fn explicit_selection_repeats_without_new_paint_and_rejects_an_invalid_id() {
    use incular_devtools_protocol::{DevWidgetId, ErrorCode};
    use incular_widgets::{Column, Directionality, SizedBox, Text, TextDirection};
    let mut app = Application::new(|_| {
        Directionality::new(
            TextDirection::Ltr,
            Column::new([
                Widget::from(Text::new("a")),
                SizedBox::new().height(24.).into(),
                Text::new("b").into(),
            ]),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let [a, b] = ["a", "b"].map(|name| label_id(&app, window, name));
    let bad = DevWidgetId::new(u64::MAX, 1);
    let diagnostics = app.window_diagnostics(window);
    let mut state = DevToolsState::new(None);
    let overlay = |state: &DevToolsState| {
        let mut list = DisplayList::new();
        state.paint_overlay(window, Size::new(200., 120.), &mut list);
        list
    };
    assert_eq!(
        state.highlight_node(&app, window, Some(bad)),
        Err(ErrorCode::UnknownId)
    );
    assert!(overlay(&state).is_empty());

    state.highlight_node(&app, window, Some(a)).unwrap();
    let a_paint = overlay(&state);
    assert!(!a_paint.is_empty());
    state.highlight_node(&app, window, Some(b)).unwrap();
    let b_paint = overlay(&state);
    assert_ne!(a_paint.commands(), b_paint.commands());

    assert_eq!(
        state.highlight_node(&app, window, Some(bad)),
        Err(ErrorCode::UnknownId)
    );
    assert_eq!(overlay(&state).commands(), b_paint.commands());
    for _ in 0..2 {
        state.highlight_node(&app, window, Some(a)).unwrap();
        assert_eq!(overlay(&state).commands(), a_paint.commands());
        assert_eq!(app.window_diagnostics(window), diagnostics);
    }
}

#[test]
fn mounted_text_diagnostics_report_declared_values_without_waking_layout() {
    use incular_widgets::{Text, TextDirection};
    let mut app =
        Application::new(|_| Text::new("a").text_direction(TextDirection::Ltr).into()).unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let id = label_id(&app, window, "a");
    let before = app.window_diagnostics(window);
    let details = app.devtools_node_details(id).unwrap();
    assert_eq!(details.type_name, "Text");
    assert!(!details.properties.is_empty());
    assert!(
        details
            .properties
            .iter()
            .any(|prop| prop.name == "text" && prop.value == DebugValue::Str("a".into()))
    );
    assert!(
        details.properties.iter().any(
            |prop| prop.name == "textDirection" && prop.value == DebugValue::Enum("Ltr".into())
        )
    );
    assert_eq!(details, app.devtools_node_details(id).unwrap());
    assert_eq!(app.window_diagnostics(window), before);
}

#[test]
fn transformed_inspection_highlight_tracks_the_projected_box_without_layout() {
    use incular_core::Transform as Affine;
    use incular_rendering::PaintCommand;
    use incular_widgets::{Center, ColoredBox, RepaintBoundary, SizedBox, Transform};

    let gray = Color::rgba(158, 158, 158, 255);
    let red = Color::rgba(244, 67, 54, 255);
    let matrix = Affine::translation(Offset::new(50., 30.))
        .then(Affine::scale(0.8))
        .then(Affine::translation(Offset::new(100., 50.)));
    let mut app = Application::new(move |_| {
        let child = SizedBox::new()
            .width(50.)
            .height(100.)
            .child(ColoredBox::empty(red));
        let inner = ColoredBox::new(Color::WHITE, Center::new(child));
        RepaintBoundary::new(ColoredBox::new(gray, Transform::new(matrix, inner))).into()
    })
    .unwrap();
    let window = app.primary_window();
    let size = Size::new(800., 600.);
    let (art, _) = app
        .run_window_frame_at(window, Constraints::tight(size), Instant::now())
        .unwrap()
        .expect("retained paint");
    assert!(
        art.expanded().commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } if *color == red))
    );
    let before = app.window_diagnostics(window);
    let point = Offset::new(450., 310.);
    let compare = |candidate: [f32; 4]| {
        for (a, b) in candidate.into_iter().zip([430., 270., 40., 80.]) {
            assert!((a - b).abs() < 0.001, "{candidate:?}");
        }
    };
    let mut picker = DevToolsState::new(None);
    picker.begin_inspection(window);
    assert!(picker.inspect_pointer(&app, window, point, PRESS));
    assert!(picker.inspect_pointer(&app, window, point, RELEASE));
    let id = picker.inspection_candidates()[0];
    let geometry = app
        .devtools_window_node_overlay_geometry(window, id)
        .unwrap();
    compare(geometry.bounds);
    picker.highlight_node(&app, window, Some(id)).unwrap();
    let mut overlay = DisplayList::new();
    picker.paint_overlay(window, size, &mut overlay);
    let fill = Color::rgba(111, 168, 220, 100);
    let fills: Vec<_> = overlay
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color } if *color == fill => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(fills.len(), 1);
    let painted = fills[0];
    compare([
        painted.origin.x,
        painted.origin.y,
        painted.size.width,
        painted.size.height,
    ]);
    assert!(painted.contains(point));
    assert_eq!(app.window_diagnostics(window), before);

    #[cfg(all(target_os = "linux", feature = "vulkan"))]
    if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_some() {
        verify_transformed_inspector_pixels(art, overlay, size);
    }
}

#[cfg(all(target_os = "linux", feature = "vulkan"))]
fn verify_transformed_inspector_pixels(art: DisplayList, overlay: DisplayList, size: Size) {
    use incular_core::{Rect, Transform};
    use incular_rendering::LayerTree;
    use incular_wgpu::WgpuRenderer;

    let mut renderer = pollster::block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Rect::from_origin_size(Offset::ZERO, size);
    let mut capture = |list| {
        let mut compositor = LayerTree::new();
        let root = compositor.create_transform(Transform::IDENTITY);
        let picture = compositor.create_picture(list, size);
        compositor.set_root(root);
        compositor.set_children(root, vec![picture]);
        let image = compositor
            .record_offset_layer_for_image(root, size, 1.)
            .unwrap();
        renderer.capture_layer_image(&image).unwrap()
    };
    let untreated = capture(art.clone());
    let mut combined = art;
    for command in overlay.commands() {
        combined.push(command.clone());
    }
    let selected = capture(combined);
    assert_eq!((selected.width, selected.height), (800, 600));

    let pixel = |frame: &incular_wgpu::CapturedFrame, x: usize, y: usize| -> [u8; 4] {
        let index = (y * frame.width as usize + x) * 4;
        frame.rgba8[index..index + 4].try_into().unwrap()
    };
    assert_eq!(pixel(&untreated, 450, 310), [244, 67, 54, 255]);
    assert_eq!(pixel(&selected, 0, 0), [158, 158, 158, 255]);
    assert_eq!(pixel(&selected, 470, 350), [255, 255, 255, 255]);
    let mid = pixel(&selected, 450, 310);
    assert_ne!(
        mid,
        [186, 98, 155, 255],
        "Flutter uses a different debug brush"
    );
    assert!(mid[0] < 244 && mid[1] > 67 && mid[2] > 54 && mid[3] == 255);
    eprintln!("Native inspector center RGBA: {mid:?}");
    for y in 270..350 {
        for x in 425..475 {
            assert_eq!(
                pixel(&selected, x, y) != pixel(&untreated, x, y),
                (430..470).contains(&x),
                "unexpected highlight coverage at ({x}, {y})",
            );
        }
    }
}

/// widget_inspector_test.dart:3230, through the desktop picker with no client.
#[test]
fn clearing_pick_candidates_keeps_the_current_selected_outline_without_a_client() {
    let (mut app, window) = application();
    frame(&mut app, window);
    let diagnostics = app.window_diagnostics(window);
    let mut picker = DevToolsState::new(None);
    let point = Offset::new(20., 20.);
    let candidates = app.devtools_inspector_candidates(window, point);
    assert!(candidates.len() >= 2);
    picker.begin_inspection(window);
    assert!(picker.inspect_pointer(&app, window, point, PRESS));
    assert!(picker.inspect_pointer(&app, window, point, RELEASE));
    assert_eq!(picker.inspection_candidates()[0], candidates[0].0);

    // Starting and canceling another pick drops the original alternatives
    // without choosing a different node or asking a separate DevTools client.
    picker.begin_inspection(window);
    assert!(picker.inspection_candidates().is_empty());
    assert!(picker.cancel_inspection(window));
    let mut actual = DisplayList::new();
    let size = Size::new(200., 120.);
    picker.paint_overlay(window, size, &mut actual);

    let mut expected = DisplayList::new();
    let mut explicit = DevToolsState::new(None);
    explicit
        .highlight_node(&app, window, Some(candidates[0].0))
        .unwrap();
    explicit.paint_overlay(window, size, &mut expected);
    assert!(!expected.is_empty());
    assert_eq!(actual.commands(), expected.commands());
    assert_eq!(app.window_diagnostics(window), diagnostics);
}

#[test]
fn host_picker_mode_never_injects_a_widget_or_rebuilds_a_live_widgets_app() {
    use std::{cell::Cell, rc::Rc};

    use incular_widgets::{Text, WidgetsApp};

    let builds = Rc::new(Cell::new(0));
    let mut app = Application::new({
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            WidgetsApp::new(Text::new("Foo")).into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let snapshot = |app: &Application| {
        let deltas = app.devtools_widget_tree(protocol_window(window)).unwrap();
        let TreeDelta::Snapshot { root, nodes, .. } = &deltas[0] else {
            panic!("retained widget snapshot");
        };
        std::iter::once(root.as_ref())
            .chain(nodes)
            .map(|node| (node.id, node.type_name.clone(), node.label.clone()))
            .collect::<Vec<_>>()
    };
    let before = snapshot(&app);
    assert!(
        before
            .iter()
            .any(|(_, _, name)| name.as_deref() == Some("Foo"))
    );
    assert!(before.iter().all(|(_, kind, _)| kind != "WidgetInspector"));
    let build_count = builds.get();
    let mut picker = DevToolsState::new(None);
    for _ in 0..2 {
        picker.begin_inspection(window);
        picker.frame_update(&app, window);
        assert!(picker.is_selecting(window));
        assert_eq!(snapshot(&app), before);
    }
    assert!(picker.cancel_inspection(window));
    assert!(!picker.cancel_inspection(window));
    frame(&mut app, window);
    assert_eq!(snapshot(&app), before);
    assert_eq!(builds.get(), build_count);
}

#[test]
fn a_layout_only_resize_invalidates_the_selected_nodes_details_once() {
    assert_resize_updates_selected_details(
        incular_config::Alignment::CENTER,
        [90., 50., 20., 20.],
        [130., 60., 20., 20.],
    );
}

#[test]
fn selected_constraints_refresh_even_if_world_bounds_do_not_change() {
    assert_resize_updates_selected_details(
        incular_config::Alignment::TOP_LEFT,
        [0., 0., 20., 20.],
        [0., 0., 20., 20.],
    );
}

fn assert_resize_updates_selected_details(
    alignment: incular_config::Alignment,
    old_bounds: [f32; 4],
    new_bounds: [f32; 4],
) {
    use incular_desktop::devtools_runner::RendererMemory;
    use incular_devtools::{discovery::list_sessions, session::SessionConfig};
    use incular_devtools_protocol::{
        DEVTOOLS_VERSION, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod,
        ResponsePayload, TargetEvent,
    };
    use std::{
        net::TcpStream,
        sync::{Arc, mpsc},
    };
    use tungstenite::Message as Frame;

    let mut app = Application::new(move |_| {
        incular_widgets::Align::new(
            alignment,
            Widget::box_(Size::new(20., 20.), Color::WHITE).with_key("watched-cell"),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    let wire_window = protocol_window(window);
    frame(&mut app, window);
    let initial = app.devtools_widget_tree(wire_window).unwrap();
    let TreeDelta::Snapshot { nodes, .. } = &initial[0] else {
        panic!("snapshot");
    };
    let expected = nodes
        .iter()
        .find(|node| {
            node.key
                .as_deref()
                .is_some_and(|key| key.contains("watched-cell"))
        })
        .expect("mounted box")
        .clone();
    let id = expected.id;
    let name = format!(
        "inspector-layout-only-{}",
        incular_devtools::session::generate_token().unwrap()
    );
    let (wake, wakes) = mpsc::channel();
    let agent = incular_devtools::spawn(
        SessionConfig {
            app_name: name.clone(),
        },
        app.tokio_handle(),
        Arc::new(move || {
            let _ = wake.send(());
        }),
    )
    .unwrap();
    let (record, _) = list_sessions()
        .into_iter()
        .find(|(record, _)| record.app_name == name)
        .unwrap();
    let mut state = DevToolsState::new(Some(agent));

    std::thread::scope(|scope| {
        let (resize, wait_for_resize) = mpsc::channel();
        let (steady, wait_for_steady) = mpsc::channel();
        let (sampled, wait_for_sample) = mpsc::channel();
        let client = scope.spawn(move || {
            let timeout = Duration::from_secs(2);
            let tcp =
                TcpStream::connect_timeout(&([127, 0, 0, 1], record.port).into(), timeout).unwrap();
            tcp.set_read_timeout(Some(timeout)).unwrap();
            let (mut socket, _) =
                tungstenite::client(format!("ws://127.0.0.1:{}/", record.port), tcp).unwrap();
            let mut exchange = |outgoing: Option<String>| {
                if let Some(outgoing) = outgoing {
                    socket.send(Frame::Text(outgoing)).unwrap();
                }
                serde_json::from_str::<Message>(
                    socket
                        .read()
                        .expect("expected DevTools message")
                        .to_text()
                        .unwrap(),
                )
                .unwrap()
            };
            let hello = Hello {
                protocol_version: PROTOCOL_VERSION,
                devtools_version: DEVTOOLS_VERSION.into(),
                kind: PeerKind::Devtools,
                auth_token: record.auth_token,
                take_over: false,
            };
            let request = |request_id, body| {
                Some(serde_json::to_string(&Message::Request { request_id, body }).unwrap())
            };
            assert!(matches!(
                exchange(Some(serde_json::to_string(&hello).unwrap())),
                Message::Response {
                    request_id: 0,
                    payload: Ok(ResponsePayload::TargetInfo(_))
                }
            ));
            assert!(matches!(
                exchange(request(
                    1,
                    RequestMethod::GetWidgetTree {
                        window: wire_window
                    }
                )),
                Message::Response {
                    request_id: 1,
                    payload: Ok(ResponsePayload::WidgetTree { .. })
                }
            ));
            let Message::Response {
                request_id: 2,
                payload: Ok(ResponsePayload::NodeDetails(before)),
            } = exchange(request(2, RequestMethod::GetNodeDetails { id }))
            else {
                panic!("expected selected details");
            };
            assert_eq!(before.state.world_bounds, Some(old_bounds));
            assert_eq!(
                before.state.constraints,
                Some(DebugValue::Constraints {
                    min_width: 0.,
                    min_height: 0.,
                    max_width: 200.,
                    max_height: 120.,
                })
            );
            resize.send(()).unwrap();

            let Message::Event(TargetEvent::WidgetTreeDeltas { window, deltas, .. }) =
                exchange(None)
            else {
                panic!("layout-only movement must invalidate selected details");
            };
            assert_eq!(window, wire_window);
            assert_eq!(
                deltas,
                [TreeDelta::Update {
                    node: Box::new(expected)
                }]
            );
            steady.send(()).unwrap();
            wait_for_sample.recv_timeout(timeout).unwrap();
            // An unchanged frame must not send another invalidation ahead of
            // the response, even if the first notification is still unhandled.
            let Message::Response {
                request_id: 3,
                payload: Ok(ResponsePayload::NodeDetails(after)),
            } = exchange(request(3, RequestMethod::GetNodeDetails { id }))
            else {
                panic!("an unchanged sample must not invalidate the details again");
            };
            assert_eq!(after.state.world_bounds, Some(new_bounds));
            assert_eq!(
                after.state.constraints,
                Some(DebugValue::Constraints {
                    min_width: 0.,
                    min_height: 0.,
                    max_width: 280.,
                    max_height: 140.,
                })
            );
            assert_eq!(after.render, before.render);
            assert_eq!(after.state.builds, before.state.builds);
        });

        let deadline = Instant::now() + Duration::from_secs(5);
        while !client.is_finished() {
            assert!(
                Instant::now() < deadline,
                "Inspector resize test did not finish"
            );
            if wakes.recv_timeout(Duration::from_millis(10)).is_ok() {
                let _ = state.drain(&mut app, &RendererMemory::default);
            }
            if wait_for_resize.try_recv().is_ok() {
                state.stream_tree_updates(&app);
                app.run_window_frame_at(
                    window,
                    Constraints::tight(Size::new(280., 140.)),
                    Instant::now(),
                )
                .unwrap();
                assert_eq!(app.devtools_widget_tree(wire_window).unwrap(), initial);
                assert_eq!(
                    app.devtools_node_details(id).unwrap().state.world_bounds,
                    Some(new_bounds),
                );
                let _ = state.next_frame();
                state.stream_tree_updates(&app);
                let next = state
                    .flush_deferred_tree_updates(&app, Instant::now())
                    .expect("the early final frame defers a single scan");
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                assert!(state.flush_deferred_tree_updates(&app, next).is_none());
                // There have been no additional app frames or redraw requests.
                assert!(state.flush_deferred_tree_updates(&app, next).is_none());
            }
            if wait_for_steady.try_recv().is_ok() {
                std::thread::sleep(Duration::from_millis(270));
                let _ = state.next_frame();
                state.stream_tree_updates(&app);
                sampled.send(()).unwrap();
            }
        }
        client.join().unwrap();
    });
}

#[test]
fn inspector_reports_window_membership_changes_without_redraws() {
    use incular_desktop::devtools_runner::RendererMemory;
    use incular_devtools::{discovery::list_sessions, session::SessionConfig};
    use incular_devtools_protocol::{
        DEVTOOLS_VERSION, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod,
        ResponsePayload, TargetEvent,
    };
    use std::{
        net::TcpStream,
        sync::{Arc, mpsc},
    };
    use tungstenite::Message as Frame;

    let (mut app, primary) = application();
    let first = protocol_window(primary);
    let name = format!(
        "inspector-window-membership-{}",
        incular_devtools::session::generate_token().unwrap()
    );
    let (wake, wakes) = mpsc::channel();
    let agent = incular_devtools::spawn(
        SessionConfig {
            app_name: name.clone(),
        },
        app.tokio_handle(),
        Arc::new(move || {
            let _ = wake.send(());
        }),
    )
    .unwrap();
    let (record, _) = list_sessions()
        .into_iter()
        .find(|(record, _)| record.app_name == name)
        .unwrap();
    let mut state = DevToolsState::new(Some(agent));
    std::thread::scope(|scope| {
        let (change, changes) = mpsc::channel();
        let client = scope.spawn(move || {
            let timeout = Duration::from_secs(2);
            let tcp =
                TcpStream::connect_timeout(&([127, 0, 0, 1], record.port).into(), timeout).unwrap();
            tcp.set_read_timeout(Some(timeout)).unwrap();
            let (mut socket, _) =
                tungstenite::client(format!("ws://127.0.0.1:{}/", record.port), tcp).unwrap();
            let mut exchange = |outgoing: Option<String>| {
                if let Some(outgoing) = outgoing {
                    socket.send(Frame::Text(outgoing)).unwrap();
                }
                serde_json::from_str::<Message>(
                    socket
                        .read()
                        .expect("expected window membership event or reply")
                        .to_text()
                        .unwrap(),
                )
                .unwrap()
            };
            assert!(matches!(
                exchange(Some(
                    serde_json::to_string(&Hello {
                        protocol_version: PROTOCOL_VERSION,
                        devtools_version: DEVTOOLS_VERSION.into(),
                        kind: PeerKind::Devtools,
                        auth_token: record.auth_token,
                        take_over: false,
                    })
                    .unwrap()
                )),
                Message::Response {
                    request_id: 0,
                    payload: Ok(ResponsePayload::TargetInfo(_))
                }
            ));
            let mut prior: Option<DevWindowId> = None;
            for (step, expected_count) in [1, 2, 2, 1].into_iter().enumerate() {
                if step != 0 {
                    change.send(step).unwrap();
                    assert_eq!(exchange(None), Message::Event(TargetEvent::WindowsChanged));
                }
                let request_id = step as u64 + 1;
                let reply = exchange(Some(
                    serde_json::to_string(&Message::Request {
                        request_id,
                        body: RequestMethod::GetTargetInfo,
                    })
                    .unwrap(),
                ));
                let Message::Response {
                    request_id: actual,
                    payload: Ok(ResponsePayload::TargetInfo(info)),
                } = reply
                else {
                    panic!("one membership notification, then a fresh target reply, got {reply:?}");
                };
                assert_eq!(request_id, actual);
                assert_eq!(info.windows.len(), expected_count);
                assert!(info.windows.iter().any(|win| win.id == first));
                if expected_count == 2 {
                    let other = info.windows.iter().find(|win| win.id != first).unwrap().id;
                    if let Some(old) = prior {
                        assert_eq!(other.index(), old.index());
                        assert_ne!(other.generation(), old.generation());
                    }
                    prior = Some(other);
                }
            }
        });
        let mut auxiliary = None;
        let deadline = Instant::now() + Duration::from_secs(8);
        while !client.is_finished() {
            assert!(
                Instant::now() < deadline,
                "Inspector window test did not finish"
            );
            if wakes.recv_timeout(Duration::from_millis(10)).is_ok() {
                let _ = state.drain(&mut app, &RendererMemory::default);
            }
            if let Ok(step) = changes.try_recv() {
                if step > 1 {
                    assert!(app.close_window(auxiliary.take().unwrap()));
                }
                if step < 3 {
                    auxiliary = Some(
                        app.open_window(
                            incular_platform::WindowOptions::default(),
                            Widget::box_(Size::new(20., 20.), Color::WHITE),
                        )
                        .unwrap()
                        .id(),
                    );
                }
            }
            assert!(
                state
                    .flush_deferred_tree_updates(&app, Instant::now())
                    .is_none()
            );
        }
        client.join().unwrap();
    });
}

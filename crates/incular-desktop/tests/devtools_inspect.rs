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
fn cancelling_clears_a_pending_capture() {
    let (mut application, window) = application();
    frame(&mut application, window);
    let mut state = DevToolsState::new(None);
    state.begin_inspection(window);
    assert!(state.inspect_pointer(&application, window, Offset::new(20., 20.), PRESS));
    assert!(state.captures_pointer(window));
    state.cancel_inspection(window);
    assert!(!state.captures_pointer(window));
    state.begin_inspection(window);
    assert!(state.cancel_inspection(window));
    assert!(!state.captures_pointer(window));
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

    let id = root_id(&application, window);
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
    let id = root_id(&application, window);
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
    use incular_core::Transform as Affine;
    use incular_config::TextDirection;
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
            incular_widgets::Padding::all(
                15.,
                Widget::box_(Size::new(60., 40.), Color::WHITE),
            )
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

    let dispatch = |picker: &mut DevToolsState,
                    application: &mut Application,
                    phase,
                    pointer,
                    elapsed| {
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
    assert!(dispatch(&mut picker, &mut application, PointerPhase::Down, 1, 10));
    assert!(!picker.is_selecting(window), "the contact, not the mouse, picked a widget");
    render(&mut application, 660);
    assert!(dispatch(&mut picker, &mut application, PointerPhase::Up, 1, 670));
    assert_eq!(callbacks.get(), 0);
    assert!(!picker.captures_pointer(window));

    assert!(!dispatch(&mut picker, &mut application, PointerPhase::Down, 2, 700));
    render(&mut application, 1350);
    assert!(!dispatch(&mut picker, &mut application, PointerPhase::Up, 2, 1360));
    assert_eq!(callbacks.get(), 1, "the same mounted target accepts a real hold");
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

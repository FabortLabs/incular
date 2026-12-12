use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{
    Constraints, DisplayFeature, DisplayFeatureState, DisplayFeatureType, EdgeInsets,
    RuntimeEnvironment, TextDirection,
};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Rect,
    Size, time::Instant,
};
use incular_navigation::{
    GeneralDialog, GeneralDialogError, ModalBarrier, NavigationEvent, Navigator, PageRouteBuilder,
    Route, RouteBarrierDetails, RouteId, RoutePresentation,
};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Curves, Directionality, EditableText, FocusNode, FocusScope, Padding, PopScope, SizedBox,
    Stack, TextEditingController, Widget,
};

struct Fixture {
    navigator: Navigator,
    nested: Option<Navigator>,
    home: RouteId,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    constraints: Constraints,
    start: Instant,
}

impl Fixture {
    fn new(nested: bool) -> Self {
        Self::with_view(
            nested,
            Size::new(320., 240.),
            Vec::new(),
            Some(TextDirection::Ltr),
        )
    }

    fn with_view(
        nested: bool,
        size: Size,
        display_features: Vec<DisplayFeature>,
        direction: Option<TextDirection>,
    ) -> Self {
        let navigator = Navigator::new();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let scope = runtime.spawner().scope();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(&navigator, &scope)));
        let home_widget = Widget::from(SizedBox::expand()).with_key("home");
        let inner = nested.then(|| {
            let inner = Navigator::new();
            inner.push(Route::new("/inner-home", home_widget.clone()));
            let inner_outlet = Rc::new(RefCell::new(RouteOutlet::new(&inner, &scope)));
            (inner, inner_outlet)
        });
        let home = navigator.push(Route::new(
            "/home",
            match &inner {
                Some((_, inner_outlet)) => RouteOutlet::nested_widget(inner_outlet),
                None => home_widget,
            },
        ));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || {
                    let outlet = outlet.borrow().widget();
                    let child = match direction {
                        Some(direction) => Directionality::new(direction, outlet).into(),
                        None => outlet,
                    };
                    Stack::new([child]).into()
                }
            })
            .unwrap();
        let constraints = Constraints::tight(size);
        runtime.set_environment(RuntimeEnvironment {
            viewport: size,
            display_features,
            ..RuntimeEnvironment::default()
        });
        let start = Instant::now();
        runtime.run_frame_at(constraints, start).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let nested = inner.map(|(navigator, inner_outlet)| {
            RouteOutlet::attach_nested(&outlet, &inner_outlet).unwrap();
            navigator
        });
        let mut this = Self {
            navigator,
            nested,
            home,
            runtime,
            outlet,
            constraints,
            start,
        };
        this.draw(1);
        this
    }

    fn draw(&mut self, ms: u64) -> DisplayList {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            self.constraints,
            self.start + Duration::from_millis(ms),
        )
        .unwrap()
        .0
    }

    fn tap_barrier(&mut self, ms: u64) {
        self.tap_at(ms, Offset::new(3., 3.));
    }

    fn tap_at(&mut self, ms: u64, position: Offset) {
        for (phase, delay) in [(PointerPhase::Down, 0), (PointerPhase::Up, 1)] {
            let _ = self.runtime.handle_input_at(
                InputEvent::PointerWithId {
                    phase,
                    position,
                    pointer: 7,
                },
                self.start + Duration::from_millis(ms + delay),
            );
        }
    }

    fn show(&self, dialog: GeneralDialog) -> Result<RouteId, GeneralDialogError> {
        let tree = self.runtime.tree();
        let origin = tree.element_with_key(&"home".into()).unwrap();
        tree.with_element_context(origin, |context| dialog.show::<()>(context))
            .unwrap()
            .map(|pending| pending.id())
    }
}

fn dialog() -> GeneralDialog {
    GeneralDialog::new(Widget::from(SizedBox::square(80.)).with_key("dialog"))
}

fn verify_escape(dismissible: bool) {
    let mut fixture = Fixture::new(false);
    let configuration = dialog().barrier_label("Dismiss");
    let id = fixture
        .show(if dismissible {
            configuration.barrier_dismissible(true)
        } else {
            configuration
        })
        .unwrap();
    fixture.draw(2);
    fixture.draw(203);
    let key = "dialog".into();
    let mounted = fixture.runtime.tree().element_with_key(&key).unwrap();

    for event in [
        KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Escape), Code::Escape),
        KeyboardEvent::key_up(KeyboardKey::Named(NamedKey::Escape), Code::Escape),
    ] {
        let _ = fixture.runtime.dispatch_keyboard_event(event);
    }
    fixture.draw(204);
    fixture.draw(405);

    if dismissible {
        assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
        assert!(fixture.runtime.tree().element_with_key(&key).is_none());
    } else {
        assert_eq!(fixture.navigator.current().unwrap().id, id);
        assert_eq!(fixture.runtime.tree().element_with_key(&key), Some(mounted));
    }
}

/// routes_test.dart:2580
#[test]
fn escape_dismisses_a_mounted_dialog_with_a_dismissible_barrier() {
    verify_escape(true);
}

/// routes_test.dart:2602
#[test]
fn escape_does_not_dismiss_a_mounted_dialog_with_the_default_barrier() {
    verify_escape(false);
}

fn observe_modal_pushes(
    navigator: &Navigator,
) -> (Rc<Cell<usize>>, incular_navigation::NavigatorObserver) {
    let count = Rc::new(Cell::new(0));
    let observer = navigator.observe({
        let count = count.clone();
        move |event| {
            if matches!(event, NavigationEvent::Pushed { route, .. } if route.presentation.barrier().is_some()) {
                count.set(count.get() + 1);
            }
        }
    });
    (count, observer)
}

/// routes_test.dart:1088
#[test]
fn a_dialog_opened_from_a_nested_route_uses_the_root_by_default() {
    let mut fixture = Fixture::new(true);
    let (outer_count, _outer) = observe_modal_pushes(&fixture.navigator);
    let (inner_count, _inner) = observe_modal_pushes(fixture.nested.as_ref().unwrap());
    let id = fixture
        .show(dialog().transition_duration(Duration::ZERO))
        .unwrap();
    assert_eq!((outer_count.get(), inner_count.get()), (1, 0));
    assert_eq!(fixture.navigator.current().unwrap().id, id);
    fixture.draw(2);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_some()
    );
}

/// routes_test.dart:1127
#[test]
fn opting_out_of_the_root_pushes_only_to_the_nested_navigator() {
    let mut fixture = Fixture::new(true);
    let (outer_count, _outer) = observe_modal_pushes(&fixture.navigator);
    let (inner_count, _inner) = observe_modal_pushes(fixture.nested.as_ref().unwrap());
    let id = fixture
        .show(
            dialog()
                .use_root_navigator(false)
                .transition_duration(Duration::ZERO),
        )
        .unwrap();
    assert_eq!((outer_count.get(), inner_count.get()), (0, 1));
    assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
    assert_eq!(fixture.nested.as_ref().unwrap().current().unwrap().id, id);
    fixture.draw(2);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_some()
    );
}

/// routes_test.dart:1169; check exact defaults, not only that they exist.
#[test]
fn the_default_route_has_a_half_black_unlabeled_barrier_and_200ms_transitions() {
    let mut fixture = Fixture::new(true);
    let (outer_count, _outer) = observe_modal_pushes(&fixture.navigator);
    fixture.show(dialog()).unwrap();
    assert_eq!(outer_count.get(), 1);

    let route = fixture.navigator.current().unwrap();
    let barrier = route.presentation.barrier().unwrap();
    assert!(!barrier.dismissible);
    assert_eq!(barrier.color.to_argb32(), 0x80000000);
    assert_eq!(barrier.label, None);
    let animation = route.transition.animation().unwrap();
    assert_eq!(animation.duration(), Duration::from_millis(200));
    assert_eq!(
        animation.reverse_duration(),
        Some(Duration::from_millis(200))
    );
    fixture.draw(2);
    fixture.draw(102);
    assert!((animation.value() - 0.5).abs() < 0.0001);
    fixture.draw(203);
    assert!(animation.is_completed());
}

#[test]
fn a_dismissible_dialog_requires_a_label_without_pushing_any_route() {
    let fixture = Fixture::new(false);
    let (count, _observer) = observe_modal_pushes(&fixture.navigator);
    assert_eq!(
        fixture.show(dialog().barrier_dismissible(true)),
        Err(GeneralDialogError::MissingBarrierLabel),
    );
    assert_eq!(count.get(), 0);
    assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
}

#[test]
fn the_dialog_inherits_the_selected_navigators_focus_policy_unless_overridden() {
    for (override_focus, expected) in [(None, false), (Some(true), true), (Some(false), false)] {
        let fixture = Fixture::new(true);
        fixture.navigator.set_request_focus(false);
        fixture.nested.as_ref().unwrap().set_request_focus(true);
        let configuration = match override_focus {
            Some(value) => dialog().request_focus(value),
            None => dialog(),
        };
        fixture.show(configuration).unwrap();
        let route = fixture.navigator.current().unwrap();
        assert_eq!(fixture.navigator.route_requests_focus(&route), expected);
    }
}

fn veil_alpha(list: &DisplayList, base: Color) -> u8 {
    let expected_size = Size::new(320., 240.);
    let color = list.expanded().commands().iter().find_map(|command| {
        let (rect, color) = match command {
            PaintCommand::Rect { rect, color } => (*rect, *color),
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(color),
            } => (rrect.rect, *color),
            _ => return None,
        };
        (rect.size == expected_size
            && [color.red, color.green, color.blue] == [base.red, base.green, base.blue])
        .then_some(color)
    });
    color.map_or(0, |color| color.alpha)
}

/// routes_test.dart:1661
#[test]
fn a_pushed_popup_barrier_samples_the_default_ease_curve_and_fades_on_pop() {
    let mut fixture = Fixture::new(false);
    fixture.navigator.push(popup_with_barrier(Color::BLACK));
    for (time, expected) in [(2, 0u8), (27, 104), (52, 205), (77, 245), (103, 255)] {
        let alpha = veil_alpha(&fixture.draw(time), Color::BLACK);
        assert!(
            alpha.abs_diff(expected) <= 1,
            "forward {time}ms: {alpha}, expected {expected}"
        );
    }
    fixture.navigator.pop().unwrap();
    for (time, expected) in [(104, 255u8), (129, 245), (154, 205), (179, 104), (205, 0)] {
        let alpha = veil_alpha(&fixture.draw(time), Color::BLACK);
        assert!(
            alpha.abs_diff(expected) <= 1,
            "reverse {time}ms: {alpha}, expected {expected}"
        );
    }
}

/// routes_test.dart:974
#[test]
fn a_fully_transparent_barrier_still_catches_and_dismisses_on_a_real_tap() {
    let mut fixture = Fixture::new(false);
    let id = fixture
        .show(
            dialog()
                .barrier_dismissible(true)
                .barrier_label("Dismiss")
                .barrier_color(Color::TRANSPARENT)
                .transition_duration(Duration::ZERO),
        )
        .unwrap();
    assert_eq!(veil_alpha(&fixture.draw(2), Color::BLACK), 0);
    assert_eq!(fixture.navigator.current().unwrap().id, id);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_some()
    );
    fixture.tap_barrier(3);
    fixture.draw(5);
    assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_none()
    );
}

/// routes_test.dart:1010 and :1049
#[test]
fn the_default_barrier_has_no_label_and_ignores_a_tap_without_popping() {
    let mut fixture = Fixture::new(false);
    let id = fixture
        .show(dialog().transition_duration(Duration::ZERO))
        .unwrap();
    let list = fixture.draw(2);
    assert_eq!(veil_alpha(&list, Color::BLACK), 128);
    let route = fixture.navigator.current().unwrap();
    let barrier = route.presentation.barrier().unwrap();
    assert!(!barrier.dismissible);
    assert_eq!(barrier.label, None);
    assert!(!fixture.runtime.tree().semantics().iter().any(|(_, node)| {
        node.actions
            .contains(&incular_semantics::SemanticActionKind::Dismiss)
    }));
    fixture.tap_barrier(3);
    fixture.draw(5);
    assert_eq!(fixture.navigator.current().unwrap().id, id);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_some()
    );
    fixture.navigator.pop().unwrap();
    let list = fixture.draw(7);
    assert_eq!(veil_alpha(&list, Color::BLACK), 0);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_none()
    );
}

fn popup_with_barrier(color: Color) -> Route {
    PageRouteBuilder::new("/popup", SizedBox::square(80.))
        .presentation(RoutePresentation::popup(Some(ModalBarrier {
            color,
            dismissible: true,
            label: None,
        })))
        .transition_duration(Duration::from_millis(100))
        .reverse_transition_duration(Duration::from_millis(100))
        .build()
}

/// routes_test.dart:1723
#[test]
fn a_custom_linear_barrier_curve_is_not_eased() {
    let mut fixture = Fixture::new(false);
    fixture
        .navigator
        .push(popup_with_barrier(Color::BLACK).barrier_curve(Curves::LINEAR));
    for (time, expected) in [(2, 0), (27, 64), (52, 128), (77, 191), (103, 255)] {
        assert_eq!(veil_alpha(&fixture.draw(time), Color::BLACK), expected);
    }
}

/// routes_test.dart:1786
#[test]
fn a_white_barrier_changes_alpha_without_changing_rgb() {
    let mut fixture = Fixture::new(false);
    fixture.navigator.push(popup_with_barrier(Color::WHITE));
    for (time, expected) in [(2, 0u8), (27, 104), (52, 205), (77, 245), (103, 255)] {
        let alpha = veil_alpha(&fixture.draw(time), Color::WHITE);
        assert!(
            alpha.abs_diff(expected) <= 1,
            "{time}ms: {alpha}, expected {expected}"
        );
    }
}

#[test]
fn barrier_taps_respect_the_same_mounted_pop_scope_as_the_keyboard() {
    let mut fixture = Fixture::new(false);
    let called = Rc::new(RefCell::new(Vec::new()));
    let child = PopScope::new(SizedBox::square(80.))
        .can_pop(false)
        .on_pop_invoked({
            let called = called.clone();
            move |did_pop| called.borrow_mut().push(did_pop)
        });
    let id = fixture
        .show(
            GeneralDialog::new(child)
                .barrier_dismissible(true)
                .barrier_label("Dismiss")
                .transition_duration(Duration::ZERO),
        )
        .unwrap();
    fixture.draw(2);
    fixture.tap_barrier(3);
    fixture.draw(5);
    assert_eq!(called.borrow().as_slice(), [false]);
    assert_eq!(fixture.navigator.current().unwrap().id, id);
}

/// routes_test.dart:2821
#[test]
fn a_custom_barrier_builder_receives_live_details_and_wraps_the_mounted_barrier() {
    let mut fixture = Fixture::new(false);
    fixture
        .runtime
        .tree()
        .set_runtime_target_platform(incular_config::TargetPlatform::Android);
    let snapshot = Rc::new(RefCell::new(None::<RouteBarrierDetails>));
    let green = Color::from_argb32(0xFF00FF00);
    let id = fixture
        .show(
            dialog()
                .barrier_dismissible(true)
                .barrier_color(green)
                .barrier_label("barrier_label")
                .barrier_builder({
                    let snapshot = snapshot.clone();
                    move |context, details, child| {
                        assert!(Navigator::maybe_of(context).is_some());
                        snapshot.replace(Some(details));
                        Widget::from(Padding::new(EdgeInsets::all(12.), child))
                            .with_key("custom-barrier-padding")
                    }
                })
                .transition_duration(Duration::ZERO),
        )
        .unwrap();
    let list = fixture.draw(2);
    let tree = fixture.runtime.tree();
    assert!(
        tree.element_with_key(&"custom-barrier-padding".into())
            .is_some()
    );
    assert!(
        list.expanded()
            .commands()
            .iter()
            .any(|command| match command {
                PaintCommand::Rect { color, .. } => *color == green,
                PaintCommand::RRect {
                    brush: Brush::Solid(color),
                    ..
                } => *color == green,
                _ => false,
            })
    );
    assert!(tree.semantics().iter().any(|(_, node)| {
        node.label.as_deref() == Some("barrier_label")
            && node.bounds == Rect::from_origin_size(Offset::new(12., 12.), Size::new(296., 216.))
    }));
    {
        let recorded = snapshot.borrow();
        let details = recorded.as_ref().unwrap();
        assert_eq!(details.barrier_color, Some(green));
        assert_eq!(details.barrier_label.as_deref(), Some("barrier_label"));
        assert!(details.barrier_dismissible);
        assert_eq!(details.animation.value(), 1.);
    }

    fixture.tap_at(3, Offset::new(3., 180.));
    fixture.draw(5);
    assert_eq!(fixture.navigator.current().unwrap().id, id);
    fixture.tap_at(6, Offset::new(30., 180.));
    fixture.draw(8);
    assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
}

const FOLDABLE_VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn display_hinge_fixture(direction: Option<TextDirection>) -> Fixture {
    Fixture::with_view(
        false,
        FOLDABLE_VIEW,
        vec![DisplayFeature {
            bounds: Rect::from_origin_size(Offset::new(390., 0.), Size::new(20., 600.)),
            kind: DisplayFeatureType::Hinge,
            state: DisplayFeatureState::Unknown,
        }],
        direction,
    )
}

fn show_hinge_dialog(fixture: &mut Fixture, anchor: Option<Offset>) {
    let dlg = GeneralDialog::new(Widget::from(SizedBox::expand()).with_key("dialog"));
    let dlg = match anchor {
        Some(anchor) => dlg.anchor_point(anchor),
        None => dlg,
    };
    fixture.show(dlg).unwrap();
    fixture.draw(2);
    fixture.draw(203);
}

fn mounted_dialog_bounds(fixture: &Fixture) -> Rect {
    let tree = fixture.runtime.tree();
    tree.element_bounds(tree.element_with_key(&"dialog".into()).unwrap())
        .unwrap()
}

/// routes_test.dart:1208
#[test]
fn a_dialog_anchor_selects_the_screen_on_the_far_side_of_a_vertical_hinge() {
    let mut fixture = display_hinge_fixture(None);
    show_hinge_dialog(&mut fixture, Some(Offset::new(1000., 0.)));
    assert_eq!(
        mounted_dialog_bounds(&fixture),
        Rect::from_origin_size(Offset::new(410., 0.), Size::new(390., 600.))
    );
}

/// routes_test.dart:1246
#[test]
fn a_dialog_without_an_anchor_uses_the_right_screen_in_rtl() {
    let mut fixture = display_hinge_fixture(Some(TextDirection::Rtl));
    show_hinge_dialog(&mut fixture, None);
    assert_eq!(
        mounted_dialog_bounds(&fixture),
        Rect::from_origin_size(Offset::new(410., 0.), Size::new(390., 600.))
    );
}

/// routes_test.dart:1283
#[test]
fn a_dialog_without_an_anchor_uses_the_left_screen_in_ltr() {
    let mut fixture = display_hinge_fixture(Some(TextDirection::Ltr));
    show_hinge_dialog(&mut fixture, None);
    assert_eq!(
        mounted_dialog_bounds(&fixture),
        Rect::from_origin_size(Offset::ZERO, Size::new(390., 600.))
    );

    let dialog = fixture
        .runtime
        .tree()
        .element_with_key(&"dialog".into())
        .unwrap();
    let mut environment = fixture.runtime.environment();
    environment.display_features.clear();
    assert!(fixture.runtime.set_environment(environment));
    fixture.draw(204);
    assert_eq!(
        mounted_dialog_bounds(&fixture),
        Rect::from_origin_size(Offset::ZERO, FOLDABLE_VIEW)
    );
    assert_eq!(
        fixture.runtime.tree().element_with_key(&"dialog".into()),
        Some(dialog)
    );
}

/// routes_test.dart:2776, using the public helper in place of the older
/// native Route::dialog focus fixture. Also exercises the inherited default.
#[test]
fn general_dialog_focus_restores_the_real_editor_and_honors_opt_out() {
    let mut fixture = Fixture::new(false);
    let controller = TextEditingController::with_text("");
    let focus = FocusNode::new();
    let editor = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .focus_node(focus.clone());
    fixture
        .navigator
        .replace(Route::new("/editor", Widget::from(editor).with_key("home")));
    fixture.draw(2);
    focus.request_focus();
    fixture.draw(3);
    let editor = fixture
        .runtime
        .tree()
        .element_with_key(&"home".into())
        .unwrap();
    assert_eq!(fixture.runtime.focused_element(), Some(editor));
    assert!(focus.has_primary_focus());

    for (start, request) in [(10, Some(true)), (500, None), (1000, Some(false))] {
        let configuration = match request {
            Some(value) => dialog().request_focus(value),
            None => dialog(),
        };
        fixture.show(configuration).unwrap();
        fixture.draw(start);
        fixture.draw(start + 201);
        let tree = fixture.runtime.tree();
        let content = tree.element_with_key(&"dialog".into()).unwrap();
        let dialog_focus = FocusScope::maybe_of(tree, content).unwrap();
        let takes_focus = request != Some(false);
        assert_eq!(dialog_focus.has_primary_focus(), takes_focus);
        assert_eq!(focus.has_primary_focus(), !takes_focus);
        let _ = fixture.runtime.handle_input_at(
            InputEvent::Text("editor input".into()),
            fixture.start + Duration::from_millis(start + 202),
        );
        assert_eq!(
            controller.text(),
            if takes_focus { "" } else { "editor input" }
        );

        fixture.navigator.pop().unwrap();
        fixture.draw(start + 203);
        fixture.draw(start + 404);
        assert!(focus.has_primary_focus());
        assert_eq!(fixture.runtime.focused_element(), Some(editor));
        assert!(!dialog_focus.has_focus());
    }
}

#[test]
fn the_default_dialog_content_fades_linearly_in_both_directions() {
    let mut fixture = Fixture::new(false);
    let red = Color::rgba(255, 0, 0, 255);
    let dialog = GeneralDialog::new(Widget::box_(Size::new(40., 40.), red));
    fixture.show(dialog).unwrap();
    fixture.draw(2);
    let opacity = |list: DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (time, expected) in [(52, 64.), (102, 128.), (152, 191.)] {
        assert_eq!(opacity(fixture.draw(time)), [expected / 255.]);
    }
    fixture.draw(203);
    fixture.navigator.pop().unwrap();
    fixture.draw(204);
    for (time, expected) in [(254, 191.), (304, 128.), (354, 64.)] {
        assert_eq!(opacity(fixture.draw(time)), [expected / 255.]);
    }
    let settled = fixture.draw(405);
    assert!(
        !settled.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::Rect { color, .. } if *color == red)
        })
    );
}

/// routes_test.dart:1849 (iOS variant)
#[test]
fn a_popup_scope_precedes_its_labeled_barrier_in_accessibility_traversal() {
    use incular_config::TargetPlatform;
    use incular_semantics::{
        SemanticActionKind, SemanticAnnotationFlag, SemanticNodeId, SemanticsTree,
    };
    use incular_widgets::{Semantics, Text};

    let mut fixture =
        Fixture::with_view(false, FOLDABLE_VIEW, Vec::new(), Some(TextDirection::Ltr));
    fixture
        .runtime
        .tree()
        .set_runtime_target_platform(TargetPlatform::Ios);
    fixture
        .navigator
        .replace(Route::new("/home", Text::new("underlying page")));
    fixture.draw(2);
    let child = Semantics::new(Text::new("Hello World"))
        .container(true)
        .explicit_child_nodes(true)
        .scopes_route(true);
    fixture.navigator.push(
        PageRouteBuilder::new("/popup", child)
            .presentation(RoutePresentation::popup(Some(ModalBarrier {
                color: Color::BLACK,
                dismissible: true,
                label: Some(String::from("test label")),
            })))
            .transition_duration(Duration::from_millis(100))
            .build()
            .barrier_curve(Curves::LINEAR),
    );
    fixture.draw(3);
    fixture.draw(104);
    let tree = fixture.runtime.tree().semantics();
    let reading = |tree: &SemanticsTree| {
        let mut pending: Vec<_> = tree.roots().iter().rev().copied().collect();
        let mut visited = Vec::<SemanticNodeId>::new();
        while let Some(id) = pending.pop() {
            let node = tree.node(id).unwrap();
            visited.push(id);
            pending.extend(node.children.iter().rev().copied());
        }
        visited
    };
    let visited = reading(tree);
    let labels: Vec<_> = visited
        .iter()
        .filter_map(|&id| tree.node(id).unwrap().label.as_deref())
        .collect();
    assert_eq!(labels, ["Hello World", "test label"]);

    let widgets = fixture.runtime.tree();
    let mut pending = widgets.semantic_inverse_hit_test_roots();
    pending.reverse();
    let mut point_order = Vec::new();
    while let Some(id) = pending.pop() {
        let node = tree.node(id).unwrap();
        point_order.extend(node.label.as_deref());
        let children = widgets.semantic_inverse_hit_test_children(id).unwrap();
        pending.extend(children.into_iter().rev());
    }
    assert_eq!(point_order, ["test label", "Hello World"]);

    let scope = visited
        .iter()
        .filter_map(|&id| tree.node(id))
        .find(|node| {
            node.state
                .annotation_flags
                .get(SemanticAnnotationFlag::ScopesRoute)
                == Some(true)
        })
        .unwrap();
    assert!(
        scope
            .children
            .iter()
            .any(|&id| { tree.node(id).unwrap().label.as_deref() == Some("Hello World") })
    );
    let barrier = visited
        .iter()
        .filter_map(|&id| tree.node(id))
        .find(|node| node.label.as_deref() == Some("test label"))
        .unwrap();
    assert_eq!(barrier.state.text_direction, Some(TextDirection::Ltr));
    assert_eq!(
        barrier.actions,
        [SemanticActionKind::Activate, SemanticActionKind::Dismiss]
    );
    assert_eq!(
        barrier.bounds,
        Rect::from_origin_size(Offset::ZERO, FOLDABLE_VIEW)
    );
}

#[test]
fn the_public_general_dialog_creates_an_accessibility_scope_for_its_content() {
    use incular_semantics::SemanticAnnotationFlag;
    use incular_widgets::Text;

    let mut fixture = Fixture::new(false);
    fixture
        .show(GeneralDialog::new(Text::new("Settings dialog")).transition_duration(Duration::ZERO))
        .unwrap();
    fixture.draw(2);
    let tree = fixture.runtime.tree().semantics();
    let (_, scope) = tree
        .iter()
        .find(|(_, node)| {
            node.state
                .annotation_flags
                .get(SemanticAnnotationFlag::ScopesRoute)
                == Some(true)
        })
        .unwrap();
    assert!(
        scope.children.iter().any(|&child| {
            tree.node(child).unwrap().label.as_deref() == Some("Settings dialog")
        })
    );
}

/// routes_test.dart:2646
#[test]
fn a_raw_dialog_rebuilds_after_restart_and_can_be_dismissed_and_restored_again() {
    use incular_navigation::{
        NavigatorSnapshot, Page, RawDialogRoute, RestorableRoute, RestorableRouteBuildError,
        RouteRegistry,
    };
    use incular_widgets::{Center, Text};
    use serde_json::json;

    let registry = RouteRegistry::new();
    let root = registry
        .register_restorable("restore-home", |_| {
            Ok(Page::new("/home", SizedBox::expand()))
        })
        .unwrap();
    let built = Rc::new(Cell::new(0));
    let alert = registry
        .register_restorable_route("restore-alert", {
            let built = built.clone();
            move |arguments| {
                let title = arguments.as_str().ok_or_else(|| {
                    RestorableRouteBuildError::invalid_arguments("expected dialog title")
                })?;
                built.set(built.get() + 1);
                let title = Widget::from(Text::new(title.to_owned())).with_key("restorable alert");
                Ok(RawDialogRoute::new(Center::new(title)).build())
            }
        })
        .unwrap();
    let origin = RestorableRoute::new(root, json!(null));
    let alert = RestorableRoute::new(alert, json!("Alert!"));
    let mut initial = Fixture::new(false);
    registry
        .replace_restorable(&initial.navigator, initial.home, origin.clone())
        .unwrap()
        .unwrap();
    initial.draw(2);
    let show = |fixture: &Fixture| {
        fixture
            .runtime
            .tree()
            .element_with_key(&"restorable alert".into())
            .is_some()
    };
    assert!(!show(&initial));

    registry
        .navigate_restorable(&initial.navigator, alert.clone())
        .unwrap();
    initial.draw(3);
    initial.draw(204);
    assert!(show(&initial));
    assert_eq!(built.get(), 1);
    let raw_barrier = initial
        .navigator
        .current()
        .unwrap()
        .presentation
        .barrier()
        .unwrap()
        .clone();
    assert!(raw_barrier.dismissible);
    assert_eq!(raw_barrier.label, None);
    assert_eq!(raw_barrier.color.to_argb32(), 0x80000000);

    let snapshot = serde_json::to_vec(&initial.navigator.restoration_snapshot()).unwrap();
    drop(initial);
    let snapshot: NavigatorSnapshot = serde_json::from_slice(&snapshot).unwrap();
    let mut restarted = Fixture::new(false);
    let restore = |fixture: &Fixture| {
        let report = registry.restore_navigator(&fixture.navigator, &snapshot);
        assert_eq!(report.restored_routes, 2);
        assert_eq!(report.invalid_routes, 0);
    };
    restore(&restarted);
    restarted.draw(2);
    restarted.draw(203);
    assert!(show(&restarted));
    assert_eq!(built.get(), 2);
    assert_eq!(
        restarted.navigator.current_restorable_route(),
        Some(alert.clone())
    );

    restarted.tap_barrier(204);
    restarted.draw(206);
    restarted.draw(407);
    assert!(!show(&restarted));
    assert_eq!(restarted.navigator.current_restorable_route(), Some(origin));

    restore(&restarted);
    restarted.draw(408);
    restarted.draw(609);
    assert!(show(&restarted));
    assert_eq!(built.get(), 3);
    assert_eq!(restarted.navigator.current_restorable_route(), Some(alert));
}

#[test]
fn a_curved_primary_animation_drives_the_barrier_without_retiming_the_controller() {
    let mut fixture = Fixture::new(false);
    let route = PageRouteBuilder::new("/popup", SizedBox::square(80.))
        .presentation(RoutePresentation::popup(Some(ModalBarrier {
            color: Color::BLACK,
            dismissible: false,
            label: None,
        })))
        .transition_duration(Duration::from_millis(100))
        .primary_animation_curve(Curves::EASE_OUT_EXPO)
        .build();
    let controller = route.transition.animation().unwrap();
    fixture.navigator.push(route);
    fixture.draw(2);
    let list = fixture.draw(52);
    assert_eq!(controller.value(), 0.5);
    assert!(
        veil_alpha(&list, Color::BLACK) > 250,
        "mapping the controller's linear value directly would paint alpha 205",
    );
}

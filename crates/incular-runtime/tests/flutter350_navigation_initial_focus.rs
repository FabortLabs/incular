//! Mounted route autofocus, focus restoration, and nested traversal.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{Navigator, Page};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Center, Column, Directionality, Focus, FocusNode, FocusScope, FocusScopeNode,
    FocusTraversalGroup, FocusTraversalOrder, GestureDetector, SizedBox, Widget,
};

type Outlet = Rc<RefCell<RouteOutlet>>;
const SIZE: Size = Size {
    width: 320.,
    height: 340.,
};

fn build_outlet(
    navigator: &Navigator,
    build: impl Fn(&Outlet) -> Widget + 'static,
) -> (Runtime, Outlet) {
    let bounded = |child| SizedBox::from_dimensions(Some(SIZE.width), Some(SIZE.height), child);
    let mut runtime = Runtime::new(bounded(None).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        navigator,
        &runtime.spawner().scope(),
    )));
    let for_builder = outlet.clone();
    runtime
        .register_builder(runtime.tree().root().unwrap(), move || {
            bounded(Some(build(&for_builder))).into()
        })
        .unwrap();
    runtime.run_frame(Constraints::tight(SIZE)).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    (runtime, outlet)
}

fn settle(runtime: &mut Runtime, outlet: &Outlet) {
    for _ in 0..4 {
        RouteOutlet::present_frame(outlet, runtime, Constraints::tight(SIZE)).unwrap();
    }
}

fn button(node: &FocusNode, ordered: bool, on_press: impl Fn() + 'static) -> Widget {
    let hit_target =
        GestureDetector::new(Widget::box_(Size::new(100., 100.), Color::WHITE)).on_tap(on_press);
    let focus = Focus::new(hit_target).node(node.clone()).autofocus(true);
    if ordered {
        FocusTraversalOrder::new(focus).order(0.).into()
    } else {
        focus.into()
    }
}

fn tap_center(runtime: &mut Runtime) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(SIZE.width / 2., SIZE.height / 2.),
        });
    }
}

fn assert_initial_focus_navigation(ordered: bool) {
    let navigator = Navigator::new();
    let first = FocusNode::new();
    let second = FocusNode::new();
    let next = navigator.clone();
    let return_to = navigator.clone();
    let next_button = second.clone();
    let home = button(&first, ordered, move || {
        let return_to = return_to.clone();
        next.push_page(Page::new(
            "/second",
            Center::new(button(&next_button, ordered, move || {
                return_to.pop();
            })),
        ));
    });
    let home_id = navigator.push_page(Page::new("/", Center::new(home)));
    let (mut runtime, outlet) = build_outlet(&navigator, move |outlet| {
        let group = FocusTraversalGroup::new(outlet.borrow().widget());
        if ordered {
            group.ordered_with_widget_order().into()
        } else {
            group.widget_order().into()
        }
    });

    settle(&mut runtime, &outlet);
    let home_scope = first.host_enclosing_scope().expect("home page focus scope");
    assert!(first.has_primary_focus());
    assert!(home_scope.has_focus());

    tap_center(&mut runtime);
    settle(&mut runtime, &outlet);
    assert_ne!(navigator.current().unwrap().id, home_id);
    assert!(!first.has_focus());
    assert!(second.has_primary_focus());

    tap_center(&mut runtime);
    settle(&mut runtime, &outlet);
    assert_eq!(navigator.current().unwrap().id, home_id);
    assert!(first.has_primary_focus());
    assert!(home_scope.has_focus());
    assert!(!second.has_focus());
}

#[test]
fn widget_order_routes_autofocus_new_page_and_restore_previous_page() {
    assert_initial_focus_navigation(false);
}

#[test]
fn ordered_routes_autofocus_new_page_and_restore_previous_page() {
    assert_initial_focus_navigation(true);
}

#[test]
fn sequential_focus_enters_and_leaves_a_nested_navigator_in_both_directions() {
    let navigator = Navigator::new();
    let [first, middle, last] = std::array::from_fn(|_| FocusNode::new());
    let outer = FocusScopeNode::new();
    let item = |node: &FocusNode| Focus::new(SizedBox::square(100.)).node(node.clone());
    navigator.push_page(Page::new("/nested", item(&middle)));
    let before = first.clone();
    let after = last.clone();
    let (mut runtime, outlet) = build_outlet(&navigator, move |outlet| {
        let nested =
            SizedBox::from_dimensions(Some(100.), Some(100.), Some(outlet.borrow().widget()));
        let children = [
            Widget::from(item(&before)),
            Widget::from(nested),
            Widget::from(item(&after)),
        ];
        Directionality::new(
            TextDirection::Ltr,
            FocusTraversalGroup::new(FocusScope::new(Column::new(children)).node(outer.clone())),
        )
        .into()
    });
    settle(&mut runtime, &outlet);

    let nodes = [first, middle, last];
    let focused = |index| {
        for (i, node) in nodes.iter().enumerate() {
            assert_eq!(
                node.has_primary_focus(),
                i == index,
                "expected focus on {index}; checking {i}"
            );
        }
    };
    nodes[0].request_focus();
    settle(&mut runtime, &outlet);
    focused(0);
    for (from, to) in [(0, 1), (1, 2), (2, 0)] {
        assert!(runtime.next_focus_from(&nodes[from]));
        settle(&mut runtime, &outlet);
        focused(to);
    }
    for (from, to) in [(0, 2), (2, 1), (1, 0)] {
        assert!(runtime.previous_focus_from(&nodes[from]));
        settle(&mut runtime, &outlet);
        focused(to);
    }
}

#[test]
fn a_text_editor_inside_focus_autofocuses_and_receives_input_on_each_route() {
    use incular_runtime::TextShortcutPlatform;
    use incular_widgets::{EditableText, internal::TextEditingController};

    for (platform, expected) in [
        (TextShortcutPlatform::Linux, " again"),
        (TextShortcutPlatform::Android, "home again"),
    ] {
        let navigator = Navigator::new();
        let home = FocusNode::new();
        let incoming = FocusNode::new();
        let home_text = TextEditingController::new();
        let incoming_text = TextEditingController::new();
        let page = |name, focus: &FocusNode, text: &TextEditingController| {
            let editor = EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(160., 32.))
                .autofocus(true);
            Page::new(name, Focus::new(editor))
        };
        let first = navigator.push_page(page("/", &home, &home_text));
        let (mut runtime, outlet) = build_outlet(&navigator, |outlet| outlet.borrow().widget());
        runtime.set_text_shortcut_platform(platform);
        settle(&mut runtime, &outlet);
        assert!(home.has_primary_focus());
        let _ = runtime.handle_input(InputEvent::Text("home".into()));
        assert_eq!(home_text.text(), "home");

        navigator.push_page(page("/editor", &incoming, &incoming_text));
        settle(&mut runtime, &outlet);
        assert!(incoming.has_primary_focus());
        assert!(!home.has_focus());
        let _ = runtime.handle_input(InputEvent::Text("new".into()));
        assert_eq!(incoming_text.text(), "new");
        assert_eq!(home_text.text(), "home");

        navigator.pop();
        settle(&mut runtime, &outlet);
        assert_eq!(navigator.current().unwrap().id, first);
        assert!(home.has_primary_focus());
        assert!(!incoming.has_focus());
        assert_eq!(
            home_text.selection().is_collapsed(),
            platform == TextShortcutPlatform::Android
        );
        let _ = runtime.handle_input(InputEvent::Text(" again".into()));
        assert_eq!(home_text.text(), expected);
        assert_eq!(incoming_text.text(), "new");
    }
}

#[test]
fn a_page_that_opts_out_does_not_steal_focus_with_its_own_autofocus_target() {
    let navigator = Navigator::new();
    let home = FocusNode::new();
    let opted_out = FocusNode::new();
    let first = navigator.push_page(Page::new("/", button(&home, false, || {})));
    let (mut runtime, outlet) = build_outlet(&navigator, |outlet| outlet.borrow().widget());
    settle(&mut runtime, &outlet);
    assert!(home.has_primary_focus());

    navigator
        .push_page(Page::new("/opt-out", button(&opted_out, false, || {})).request_focus(false));
    settle(&mut runtime, &outlet);
    assert_ne!(navigator.current().unwrap().id, first);
    assert!(home.has_primary_focus());
    assert!(!opted_out.has_focus());
}

#[test]
fn a_closed_host_connection_cannot_refocus_the_retained_editor_while_a_route_covers_it() {
    use incular_platform::TextInputCommand;
    use incular_text::TextEditingController;
    use incular_widgets::EditableText;

    let navigator = Navigator::new();
    let node = FocusNode::new();
    let text = TextEditingController::with_text("kept");
    let home = EditableText::new(text.clone())
        .focus_node(node.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .size(Size::new(160., 36.));
    navigator.push_page(Page::new("/", home));
    let (mut runtime, outlet) = build_outlet(&navigator, |outlet| outlet.borrow().widget());
    settle(&mut runtime, &outlet);
    assert!(node.has_primary_focus());
    let target = runtime.focused_element().unwrap();
    let closed = runtime
        .take_text_input_commands()
        .iter()
        .find_map(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
            _ => None,
        })
        .expect("editor was attached");
    assert!(runtime.text_input_connection_closed(closed));
    settle(&mut runtime, &outlet);
    assert!(!node.has_focus());

    navigator.push_page(Page::new("/cover", SizedBox::square(200.)));
    settle(&mut runtime, &outlet);
    assert!(
        runtime.tree().element_exists(target),
        "covered page stays mounted"
    );
    assert!(!runtime.text_input_focus_received(closed));
    assert!(!runtime.request_text_input_focus_for(target));
    assert!(!node.has_focus());
    assert!(runtime.take_text_input_commands().is_empty());

    navigator.pop();
    settle(&mut runtime, &outlet);
    assert!(
        !node.has_focus(),
        "popping the cover does not invent a new request"
    );
    assert!(runtime.text_input_focus_received(closed));
    assert!(node.has_primary_focus());
    assert_eq!(runtime.focused_element(), Some(target));
    assert!(runtime.take_text_input_commands().iter().any(|command| {
        matches!(command, TextInputCommand::SetClient { configuration, state, .. }
            if configuration.client != closed && &*state.text == "kept")
    }));
    assert_eq!(text.text(), "kept");
}

fn assert_navigator_tab_order(widget_order_parent: bool, expected: usize) {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey};
    use incular_widgets::{Builder, FocusTraversalPolicyKind, Positioned, Stack};
    use std::cell::Cell;

    let navigator = Navigator::new();
    let nodes = std::array::from_fn::<_, 3, _>(|_| FocusNode::new());
    let spot = |index: usize, left: f32| -> Widget {
        Positioned::new(Focus::new(SizedBox::square(35.)).node(nodes[index].clone()))
            .left(left)
            .top(10.)
            .into()
    };
    // Give widget declaration order and left-to-right reading order
    // different next stops, so choosing the wrong policy actually fails.
    let observed_policy = Rc::new(Cell::new(None));
    let child = Widget::from(Stack::new([spot(0, 10.), spot(1, 160.), spot(2, 85.)]));
    navigator.push_page(Page::new(
        "/focus-order",
        Builder::new({
            let observed_policy = observed_policy.clone();
            move |context| {
                observed_policy.set(Some(FocusTraversalGroup::of(context).kind()));
                child.clone()
            }
        }),
    ));
    let (mut runtime, outlet) = build_outlet(&navigator, move |outlet| {
        let child = outlet.borrow().widget();
        let child = if widget_order_parent {
            FocusTraversalGroup::new(child).widget_order().into()
        } else {
            child
        };
        Directionality::new(TextDirection::Ltr, child).into()
    });
    settle(&mut runtime, &outlet);
    assert_eq!(
        observed_policy.get(),
        Some(if widget_order_parent {
            FocusTraversalPolicyKind::WidgetOrder
        } else {
            FocusTraversalPolicyKind::ReadingOrder
        }),
        "queried directly by the mounted page during build"
    );
    nodes[0].request_focus();
    settle(&mut runtime, &outlet);
    assert!(nodes[0].has_primary_focus());

    let key = KeyboardKey::Named(NamedKey::Tab);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), Code::Tab)));
    runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, Code::Tab));
    settle(&mut runtime, &outlet);
    for (index, node) in nodes.iter().enumerate() {
        assert_eq!(node.has_primary_focus(), index == expected, "stop {index}");
    }
}

/// navigator_test.dart:5180
#[test]
fn navigator_tab_preserves_an_ancestors_widget_order_policy() {
    assert_navigator_tab_order(true, 1);
}

/// navigator_test.dart:5205
#[test]
fn navigator_tab_uses_visual_reading_order_without_an_ancestor_policy() {
    assert_navigator_tab_order(false, 2);
}

#[test]
fn nested_navigator_applies_all_four_route_arrow_key_edge_policies() {
    verify_route_arrow_boundary(false);
}

#[test]
fn mounted_routes_apply_inherited_arrow_boundary_policies_to_real_keys() {
    verify_route_arrow_boundary(true);
}

fn verify_route_arrow_boundary(inherited: bool) {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey};
    use incular_navigation::Route;
    use incular_widgets::TraversalEdgeBehavior as Edge;

    let navigator = Navigator::new();
    navigator.push_page(Page::new("/", SizedBox::shrink()));
    let nodes = std::array::from_fn::<_, 4, _>(|_| FocusNode::new());
    fn item(node: &FocusNode) -> Focus {
        Focus::new(SizedBox::new().width(110.).height(65.)).node(node.clone())
    }
    let first = nodes[0].clone();
    let last = nodes[3].clone();
    let outer_scope = FocusScopeNode::new();
    let (mut runtime, outlet) = build_outlet(&navigator, move |outlet| {
        let column = Column::new([
            Widget::from(item(&first)),
            Widget::from(SizedBox::from_dimensions(
                Some(SIZE.width),
                Some(165.),
                Some(outlet.borrow().widget()),
            )),
            Widget::from(item(&last)),
        ]);
        Directionality::new(
            TextDirection::Ltr,
            FocusScope::new(column).node(outer_scope.clone()),
        )
        .into()
    });
    settle(&mut runtime, &outlet);

    let actual = || nodes.iter().position(FocusNode::has_primary_focus);
    for (edge, down_target, up_target) in [
        (Edge::Stop, Some(2), Some(1)),
        (Edge::ClosedLoop, Some(1), Some(2)),
        (Edge::ParentScope, Some(3), Some(0)),
        (Edge::LeaveFlutterView, None, None),
    ] {
        let route = Route::new("/edge", Column::new([item(&nodes[1]), item(&nodes[2])]));
        let route = if inherited {
            navigator.set_route_directional_traversal_edge_behavior(edge);
            route
        } else {
            let opposing = if edge == Edge::ClosedLoop {
                Edge::Stop
            } else {
                Edge::ClosedLoop
            };
            navigator.set_route_directional_traversal_edge_behavior(opposing);
            route.directional_traversal_edge_behavior(edge)
        };
        navigator.push(route);
        settle(&mut runtime, &outlet);
        let scope = nodes[1].host_enclosing_scope().unwrap();
        assert_eq!(scope.directional_traversal_edge_behavior(), edge);

        for (start, name, code, target) in [
            (2, NamedKey::ArrowDown, Code::ArrowDown, down_target),
            (1, NamedKey::ArrowUp, Code::ArrowUp, up_target),
        ] {
            nodes[start].request_focus();
            settle(&mut runtime, &outlet);
            assert_eq!(actual(), Some(start));
            let key = KeyboardKey::Named(name);
            runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), code));
            runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, code));
            settle(&mut runtime, &outlet);
            assert_eq!(actual(), target, "{edge:?} from node {start}");
        }
        navigator.pop();
        settle(&mut runtime, &outlet);
    }
}

/// routes_test.dart:2745
#[test]
fn every_mounted_modal_scope_inherits_its_owning_navigators_directional_policy() {
    use incular_navigation::PageRouteBuilder;
    use incular_widgets::TraversalEdgeBehavior as Edge;

    for edge in [
        Edge::ClosedLoop,
        Edge::LeaveFlutterView,
        Edge::ParentScope,
        Edge::Stop,
    ] {
        let navigator = Navigator::new();
        navigator.set_route_directional_traversal_edge_behavior(edge);
        let focus = FocusNode::new();
        let child = Focus::new(SizedBox::expand()).node(focus.clone());
        navigator.push(PageRouteBuilder::new("/", child).build());
        let (mut runtime, outlet) = build_outlet(&navigator, |outlet| outlet.borrow().widget());
        settle(&mut runtime, &outlet);
        let scope = focus.host_enclosing_scope().unwrap();
        assert_eq!(scope.directional_traversal_edge_behavior(), edge);
        assert_eq!(
            scope.traversal_edge_behavior(),
            if cfg!(target_arch = "wasm32") {
                Edge::LeaveFlutterView
            } else {
                Edge::ParentScope
            }
        );
    }
}

#[test]
fn a_same_key_page_installs_the_latest_directional_policy_only_when_mounted() {
    use incular_navigation::PageKey;
    use incular_widgets::TraversalEdgeBehavior as Edge;

    let navigator = Navigator::new();
    let focus = FocusNode::new();
    let page = |edge| {
        let page = Page::new(
            "/settings",
            Focus::new(SizedBox::square(40.)).node(focus.clone()),
        )
        .key(PageKey::new("settings").unwrap());
        match edge {
            Some(edge) => page.directional_traversal_edge_behavior(edge),
            None => page,
        }
    };
    navigator.set_pages([page(None)]).unwrap();
    let (mut runtime, outlet) = build_outlet(&navigator, |outlet| outlet.borrow().widget());
    settle(&mut runtime, &outlet);
    let scope = focus.host_enclosing_scope().unwrap();
    let route = navigator.current().unwrap().id;
    assert_eq!(scope.directional_traversal_edge_behavior(), Edge::Stop);
    let sequential = scope.traversal_edge_behavior();

    navigator.set_pages([page(Some(Edge::ClosedLoop))]).unwrap();
    // Speculative construction must not change a scope the old frame
    // is still using. The property applies during reconciliation.
    let _speculative = outlet.borrow().widget();
    assert_eq!(scope.directional_traversal_edge_behavior(), Edge::Stop);
    settle(&mut runtime, &outlet);
    assert_eq!(navigator.current().unwrap().id, route);
    assert_eq!(focus.host_enclosing_scope().unwrap(), scope);
    assert_eq!(
        scope.directional_traversal_edge_behavior(),
        Edge::ClosedLoop
    );
    assert_eq!(scope.traversal_edge_behavior(), sequential);

    navigator.set_pages([page(None)]).unwrap();
    settle(&mut runtime, &outlet);
    assert_eq!(focus.host_enclosing_scope().unwrap(), scope);
    assert_eq!(scope.directional_traversal_edge_behavior(), Edge::Stop);

    navigator.set_route_directional_traversal_edge_behavior(Edge::ParentScope);
    let _speculative = outlet.borrow().widget();
    assert_eq!(scope.directional_traversal_edge_behavior(), Edge::Stop);
    settle(&mut runtime, &outlet);
    assert_eq!(focus.host_enclosing_scope().unwrap(), scope);
    assert_eq!(
        scope.directional_traversal_edge_behavior(),
        Edge::ParentScope
    );
    assert_eq!(scope.traversal_edge_behavior(), sequential);
}

#[test]
fn covering_a_route_mutes_both_retained_ticker_owners_without_rebuilding_them() {
    use incular_animation::AnimationController;
    use incular_core::time::Instant;
    use incular_navigation::Route;
    use incular_rendering::PaintCommand;
    use incular_text::TextStyle;
    use incular_widgets::{Builder, Text};
    use std::{cell::Cell, time::Duration};

    let navigator = Navigator::new();
    let controllers =
        [(); 2].map(|_| AnimationController::new(Duration::from_secs(10)).with_vsync());
    let builds = [(); 2].map(|_| Rc::new(Cell::new(0)));
    let old_color = Color::rgba(200, 60, 90, 255);
    let new_color = Color::rgba(30, 120, 200, 255);
    let ticking = |index: usize| {
        Widget::from(Builder::new({
            let controller = controllers[index].clone();
            let builds = builds[index].clone();
            move |_| {
                builds.set(builds.get() + 1);
                Widget::animation_ticker(
                    controller.clone(),
                    Text::new("Old route").style(TextStyle::new().color(old_color)),
                )
            }
        }))
    };
    navigator.push(Route::new("/", Column::new([ticking(0), ticking(1)])));
    let (mut runtime, outlet) = build_outlet(&navigator, |outlet| {
        Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into()
    });
    let start = Instant::now();
    for controller in &controllers {
        controller.forward(start);
    }
    let has_label = |list: &incular_rendering::DisplayList, expected| {
        list.expanded().commands().iter().any(
            |command| matches!(command, PaintCommand::GlyphRun { color, .. } if *color == expected),
        )
    };
    let pump = |runtime: &mut Runtime, millis| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            Constraints::tight(SIZE),
            start + Duration::from_millis(millis),
        )
        .unwrap()
        .0
    };
    let old = pump(&mut runtime, 100);
    assert!(has_label(&old, old_color) && !has_label(&old, new_color));
    assert!(controllers.iter().all(|ticker| ticker.value() > 0.));
    assert_eq!(builds.each_ref().map(|counter| counter.get()), [1, 1]);
    navigator.push(Route::new(
        "/second",
        Text::new("New route").style(TextStyle::new().color(new_color)),
    ));
    let new = pump(&mut runtime, 200);
    let stopped = controllers.each_ref().map(AnimationController::value);
    assert!(has_label(&new, new_color) && !has_label(&new, old_color));
    pump(&mut runtime, 300);
    assert_eq!(
        controllers.each_ref().map(AnimationController::value),
        stopped
    );
    assert_eq!(builds.each_ref().map(|counter| counter.get()), [1, 1]);
    for controller in &controllers {
        controller.stop();
    }
}

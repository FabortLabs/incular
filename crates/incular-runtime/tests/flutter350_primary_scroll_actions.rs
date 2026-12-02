//! Mounted keyboard paging and route-owned primary positions.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    Code, KeyboardEvent, KeyboardKey, NamedKey, Offset, Rect, Size, ValueNotifier, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, CustomScrollView, Focus, FocusNode, Positioned, PrimaryScrollController, Row,
    ScrollController, SizedBox, Sliver, SliverToBoxAdapter, Stack, Widget, WidgetsApp,
    internal::{Key, TreeError},
};

const VIEWPORT: Size = Size {
    width: 800.,
    height: 600.,
};

fn box_zero(runtime: &Runtime) -> Rect {
    let id = runtime
        .tree()
        .element_with_key(&Key::from("Box 0"))
        .unwrap();
    runtime.tree().element_bounds(id).unwrap()
}

fn press_and_settle(runtime: &mut Runtime, clock: &mut Instant, name: NamedKey, code: Code) {
    let logical = KeyboardKey::Named(name);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(logical.clone(), code)));
    runtime.dispatch_keyboard_event(KeyboardEvent::key_up(logical, code));
    for elapsed in [0, 50, 100, 120] {
        runtime
            .run_frame_at(
                Constraints::tight(VIEWPORT),
                *clock + Duration::from_millis(elapsed),
            )
            .unwrap();
    }
    *clock += Duration::from_millis(136);
}

fn route_with_primary_scroll(
    captured: Rc<RefCell<Option<ScrollController>>>,
    focus: FocusNode,
    focus_outside: bool,
) -> Widget {
    Builder::new(move |context| {
        *captured.borrow_mut() = PrimaryScrollController::maybe_of(context);
        let list = CustomScrollView::new((0..20).map(|index| {
            let row = Widget::from(SizedBox::new().height(50.))
                .with_key(Key::from(format!("Box {index}").as_str()));
            let child = if index == 0 && !focus_outside {
                Focus::new(row).node(focus.clone()).autofocus(true)
            } else {
                Focus::new(row)
            };
            Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>
        }))
        .primary(true);
        if focus_outside {
            let outside = Focus::new(SizedBox::new().width(1.).height(1.))
                .node(focus.clone())
                .autofocus(true);
            Widget::from(Stack::new([
                Widget::from(list),
                Widget::from(Positioned::new(outside).top(0.).left(0.)),
            ]))
        } else {
            list.into()
        }
    })
    .into()
}

fn verify_primary_key_sequence(focus_outside: bool) {
    let captured = Rc::new(RefCell::new(None));
    let focus = FocusNode::new();
    let home = route_with_primary_scroll(captured.clone(), focus.clone(), focus_outside);
    let mut runtime = Runtime::new(WidgetsApp::new(home).into()).unwrap();
    let mut clock = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(VIEWPORT), clock)
        .unwrap();
    clock += Duration::from_millis(16);
    assert!(focus.has_primary_focus());
    let controller = captured
        .borrow()
        .clone()
        .expect("each route supplies a primary controller");
    assert!(controller.has_clients());
    assert_eq!(controller.offset(), 0.);
    let initial = Rect::from_origin_size(Offset::ZERO, Size::new(800., 50.));
    assert_eq!(box_zero(&runtime), initial);

    press_and_settle(&mut runtime, &mut clock, NamedKey::PageDown, Code::PageDown);
    assert_eq!(controller.offset(), 400.);
    assert_eq!(
        box_zero(&runtime),
        Rect::from_origin_size(Offset::new(0., -400.), Size::new(800., 50.))
    );

    press_and_settle(&mut runtime, &mut clock, NamedKey::PageUp, Code::PageUp);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(box_zero(&runtime), initial);
}

#[test]
fn primary_route_page_actions_move_focused_slivers_by_exactly_four_hundred_pixels() {
    verify_primary_key_sequence(false);
}

#[test]
fn page_actions_from_a_focused_sibling_fall_back_to_the_routes_primary_position() {
    verify_primary_key_sequence(true);
}

#[test]
fn pushing_a_named_route_keeps_its_primary_position_separate_from_home() {
    let home = Rc::new(RefCell::new(None));
    let next = Rc::new(RefCell::new(None));
    let app = WidgetsApp::new(route_with_primary_scroll(
        home.clone(),
        FocusNode::new(),
        true,
    ))
    .route_widget(
        "/next",
        route_with_primary_scroll(next.clone(), FocusNode::new(), true),
    );
    let routes = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    let start = Instant::now();
    let frame = |runtime: &mut Runtime, elapsed| {
        runtime
            .run_frame_at(
                Constraints::tight(VIEWPORT),
                start + Duration::from_millis(elapsed),
            )
            .unwrap()
    };
    frame(&mut runtime, 0);
    let home_position = home.borrow().clone().unwrap();
    assert!(home_position.jump_to(160.));
    frame(&mut runtime, 16);

    routes.push_route("/next").unwrap();
    frame(&mut runtime, 32);
    let next_position = next.borrow().clone().unwrap();
    assert_ne!(next_position, home_position);
    assert_eq!(next_position.offset(), 0.);
    assert!(next_position.jump_to(240.));
    frame(&mut runtime, 48);
    assert_eq!(home_position.offset(), 160.);
    assert_eq!(next_position.offset(), 240.);

    assert!(routes.dispatch_back());
    frame(&mut runtime, 64);
    assert_eq!(home.borrow().as_ref(), Some(&home_position));
    assert_eq!(home_position.offset(), 160.);
    assert!(!next_position.has_clients());
}

#[test]
fn two_primary_sliver_siblings_fail_at_attachment_instead_of_paging_one_arbitrarily() {
    let captured = Rc::new(RefCell::new(None));
    let show_second = ValueNotifier::new(false);
    let root = Builder::new({
        let captured = captured.clone();
        let show_second = show_second.clone();
        move |context| {
            *captured.borrow_mut() = PrimaryScrollController::maybe_of(context);
            let list = |side| {
                let slivers = (0..20).map(|index| {
                    let key = if side == 0 {
                        format!("Box {index}")
                    } else {
                        format!("Sibling {index}")
                    };
                    let child =
                        Widget::from(SizedBox::new().height(50.)).with_key(Key::from(key.as_str()));
                    Box::new(SliverToBoxAdapter::new(Focus::new(child))) as Box<dyn Sliver>
                });
                SizedBox::new()
                    .width(400.)
                    .child(CustomScrollView::new(slivers).primary(true))
                    .into()
            };
            let mut children: Vec<Widget> = vec![list(0)];
            if show_second.value() {
                children.push(list(1));
            }
            Row::new(children).into()
        }
    });
    let mut runtime = Runtime::new(WidgetsApp::new(root).into()).unwrap();
    let mut now = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(VIEWPORT), now)
        .unwrap();
    let initial = Rect::from_origin_size(Offset::ZERO, Size::new(400., 50.));
    assert_eq!(box_zero(&runtime), initial);
    let primary = captured.borrow().as_ref().unwrap().clone();
    assert!(primary.has_clients());
    assert_eq!((primary.offset(), primary.max_offset()), (0., 400.));

    show_second.set_value(true);
    now += Duration::from_millis(16);
    let error = runtime
        .run_frame_at(Constraints::tight(VIEWPORT), now)
        .unwrap_err();
    assert!(
        matches!(
            error,
            TreeError::DuplicateScrollAttachment { owner: Some(owner), attempted, .. }
                if owner != attempted
        ),
        "{error:?}"
    );
    assert_eq!((primary.offset(), primary.max_offset()), (0., 400.));
    assert_eq!(box_zero(&runtime), initial);
}

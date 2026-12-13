//! Geometry dirtied behind a semantic barrier is refreshed when exposed.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, EdgeInsets, RuntimeEnvironment};
use incular_core::{Color, Rect, Size, time::Instant};
use incular_navigation::{ModalBarrier, Navigator, PageRouteBuilder, Route, RoutePresentation};
use incular_runtime::{RouteOutlet, Runtime};
use incular_text::{RichText, TextSpan, TextStyle, WidgetSpan};
use incular_widgets::{
    BlockSemantics, Builder, Column, CrossAxisAlignment, Directionality, Expanded, RichParagraph,
    Semantics, SizedBox, Stack, TextDirection, Widget, WidgetsApp,
};

fn constraints() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn directed(widget: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, widget).into()
}

fn target() -> Widget {
    Semantics::new(Widget::from(SizedBox::new().width(100.).height(20.)).with_key("target"))
        .container(true)
        .label("target")
        .into()
}

fn page(spacer: f32, blocked: bool, text: &str) -> Widget {
    let span = TextSpan::new(text)
        .style(TextStyle::new().font_size(10.))
        .child(WidgetSpan::new(1));
    let paragraph = RichParagraph::new(RichText::new(span)).child(1, SizedBox::square(5.));
    let content = Semantics::new(
        Column::new([
            Widget::from(paragraph),
            SizedBox::new().height(spacer).into(),
            target(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start),
    )
    .container(true)
    .label("page");
    let mut stack = vec![Widget::from(content)];
    if blocked {
        stack.push(
            BlockSemantics::new(
                Semantics::new(SizedBox::expand())
                    .container(true)
                    .label("barrier"),
            )
            .into(),
        );
    }
    directed(Stack::new(stack))
}

fn is_exposed(runtime: &Runtime, label: &str) -> bool {
    runtime
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(label))
}

fn target_box(runtime: &Runtime) -> Rect {
    let tree = runtime.tree();
    let element = tree
        .element_with_key(&"target".into())
        .expect("target remains mounted");
    tree.element_bounds(element).expect("laid out target")
}

fn check_target(runtime: &Runtime) -> Rect {
    let tree = runtime.tree();
    let (_, target) = tree
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("target"))
        .expect("an exposed target");
    assert!(!target.state.hidden);
    assert_eq!(target.bounds, target_box(runtime));
    assert_eq!(target.bounds.size, Size::new(100., 20.));
    target.bounds
}

fn replace(runtime: &mut Runtime, widget: Widget) {
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, widget).unwrap();
    runtime.run_frame(constraints()).unwrap();
}

fn change_behind_barrier() -> (Runtime, Rect) {
    let mut runtime = Runtime::new(page(100., false, "a")).unwrap();
    runtime.run_frame(constraints()).unwrap();
    let before = check_target(&runtime);

    replace(&mut runtime, page(100., true, "a"));
    assert!(!is_exposed(&runtime, "target"));
    assert!(is_exposed(&runtime, "barrier"));
    replace(&mut runtime, page(300., true, "bb"));
    assert!(!is_exposed(&runtime, "target"));
    let covered = target_box(&runtime);
    assert_eq!(covered.size, before.size);
    assert_eq!(covered.origin.y - before.origin.y, 200.);
    (runtime, covered)
}

#[test]
fn a_moved_node_exposes_its_new_bounds_on_the_first_unblocked_frame() {
    let (mut runtime, covered) = change_behind_barrier();
    replace(&mut runtime, page(300., false, "bb"));
    assert_eq!(check_target(&runtime), covered);
    assert!(!is_exposed(&runtime, "barrier"));
}

#[test]
fn removing_a_still_blocked_branch_drops_pending_semantic_geometry() {
    let (mut runtime, _) = change_behind_barrier();
    replace(
        &mut runtime,
        directed(
            Semantics::new(SizedBox::expand())
                .container(true)
                .label("other"),
        ),
    );
    assert!(is_exposed(&runtime, "other"));
    for label in ["target", "page", "barrier"] {
        assert!(!is_exposed(&runtime, label));
    }
    assert!(runtime.tree().element_with_key(&"target".into()).is_none());
}

#[test]
fn closing_a_modal_after_the_platform_keyboard_hides_exposes_new_bounds() {
    let navigator = Navigator::new();
    navigator.push(Route::new(
        "/",
        Builder::new(|context| {
            let inset = context
                .media_query_view_insets()
                .expect("app's live view metrics")
                .bottom;
            Column::new([
                Widget::from(Expanded::new(SizedBox::expand())),
                target(),
                SizedBox::new().height(inset).into(),
            ])
            .into()
        }),
    ));

    let mut runtime = Runtime::new(directed(SizedBox::shrink())).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, directed(WidgetsApp::new(outlet.borrow().widget())))
        .unwrap();
    let environment = |bottom| RuntimeEnvironment {
        viewport: Size::new(800., 600.),
        view_insets: EdgeInsets::only(0., 0., 0., bottom),
        ..RuntimeEnvironment::default()
    };
    assert!(runtime.set_environment(environment(300.)));
    let now = Instant::now();
    runtime.run_frame_at(constraints(), now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let frame = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints(),
            now + Duration::from_millis(ms),
        )
        .unwrap();
    };
    frame(&mut runtime, 16);
    let before = check_target(&runtime);
    assert_eq!(before.origin.y, 280.);

    navigator.push(
        PageRouteBuilder::new(
            "/modal",
            Semantics::new(SizedBox::square(100.))
                .container(true)
                .label("dialog"),
        )
        .presentation(RoutePresentation::modal(ModalBarrier {
            color: Color::from_argb32(0x80000000),
            ..ModalBarrier::default()
        }))
        .build(),
    );
    frame(&mut runtime, 32);
    assert!(is_exposed(&runtime, "dialog"));
    assert!(!is_exposed(&runtime, "target"));

    assert!(runtime.set_environment(environment(0.)));
    frame(&mut runtime, 360);
    assert!(!is_exposed(&runtime, "target"));
    assert_eq!(target_box(&runtime).origin.y, 580.);

    navigator.pop().unwrap();
    frame(&mut runtime, 376);
    frame(&mut runtime, 700);
    assert!(!is_exposed(&runtime, "dialog"));
    assert_eq!(check_target(&runtime).origin.y, 580.);
}

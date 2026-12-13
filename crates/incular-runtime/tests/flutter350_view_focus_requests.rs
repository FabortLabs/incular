use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Size, time::Instant};
use incular_platform::{
    WindowEvent, WindowFocusDirection as Direction, WindowFocusEvent, WindowId,
};
use incular_runtime::{Application, Runtime};
use incular_widgets::{
    Column, Focus, FocusNode, SizedBox, View, ViewController, ViewEvent, ViewId, ViewMetrics,
    ViewSubscription, Widget,
};

type Requests = Rc<RefCell<Vec<(ViewId, Direction)>>>;

fn view(id: u64) -> ViewController {
    ViewController::new(
        ViewId::new(id),
        ViewMetrics::new(800, 600, 1.),
        RuntimeEnvironment::default(),
    )
}

fn leaf(node: &FocusNode) -> Widget {
    Focus::new(SizedBox::new().width(30.).height(20.))
        .node(node.clone())
        .into()
}

fn requests(controller: &ViewController, log: &Requests) -> ViewSubscription {
    let log = log.clone();
    controller.subscribe(move |event| {
        if let ViewEvent::FocusRequested { view_id, direction } = event {
            log.borrow_mut().push((view_id, direction));
        }
    })
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn entering_a_view_with_widget_focus_requests_one_forward_host_activation() {
    let controller = view(5);
    let a = FocusNode::new();
    let b = FocusNode::new();
    let log = Requests::default();
    let _host = requests(&controller, &log);
    let mut runtime = Runtime::new(
        View::with_controller(controller.clone(), Column::new([leaf(&a), leaf(&b)])).into(),
    )
    .unwrap();
    let observed = Rc::new(Cell::new(0));
    let _listener = runtime.observe_primary_focus({
        let seen = observed.clone();
        move || seen.set(seen.get() + 1)
    });
    frame(&mut runtime);
    assert!(log.borrow().is_empty());
    a.request_focus();
    frame(&mut runtime);
    assert!(a.has_primary_focus());
    assert_eq!(observed.get(), 1);
    assert_eq!(log.take(), [(controller.id(), Direction::Forward)]);
    assert!(
        !controller.data().focused,
        "only the host confirms activation"
    );
    b.request_focus();
    frame(&mut runtime);
    assert!(b.has_primary_focus());
    assert!(log.take().is_empty(), "focus remained within the same view");
}

#[test]
fn an_external_blur_and_an_unrelated_host_focus_do_not_echo_requests() {
    let controller = view(6);
    let node = FocusNode::new();
    let log = Requests::default();
    let _host = requests(&controller, &log);
    let runtime =
        Runtime::new(View::with_controller(controller.clone(), leaf(&node)).into()).unwrap();
    let observed = Rc::new(Cell::new(0));
    let _sub = runtime.observe_primary_focus({
        let seen = observed.clone();
        move || seen.set(seen.get() + 1)
    });
    let mut app = Application::from_runtime(runtime, |_| {});
    let window = app.primary_window();
    let frame = |app: &mut Application| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(800., 600.)),
            Instant::now(),
        )
        .unwrap()
        .unwrap();
    };
    frame(&mut app);
    node.request_focus();
    frame(&mut app);
    assert!(node.has_primary_focus());
    assert_eq!(log.take(), [(controller.id(), Direction::Forward)]);
    assert_eq!(observed.replace(0), 1);

    app.handle_window_event(WindowEvent::focus(WindowFocusEvent {
        window_id: window,
        focused: false,
        direction: Direction::Forward,
    }));
    frame(&mut app);
    assert!(!node.has_focus());
    assert!(log.take().is_empty());
    assert_eq!(observed.replace(0), 1);

    app.handle_window_event(WindowEvent::focus(WindowFocusEvent {
        window_id: WindowId::from_parts(100, 0),
        focused: true,
        direction: Direction::Forward,
    }));
    frame(&mut app);
    assert!(!node.has_focus());
    assert!(log.take().is_empty());
    assert_eq!(observed.get(), 0);

    node.request_focus();
    frame(&mut app);
    assert!(node.has_primary_focus());
    assert_eq!(observed.get(), 1);
    assert_eq!(log.take(), [(controller.id(), Direction::Forward)]);
}

#[test]
fn a_nested_view_requests_only_its_own_activation_and_return_requests_the_parent() {
    let parent = view(1);
    let child = view(2);
    let parent_node = FocusNode::new();
    let child_node = FocusNode::new();
    let log = Requests::default();
    let _parent_host = requests(&parent, &log);
    let _child_host = requests(&child, &log);
    let mut runtime = Runtime::new(
        View::with_controller(
            parent.clone(),
            Column::new([
                leaf(&parent_node),
                View::with_controller(child.clone(), leaf(&child_node)).into(),
            ]),
        )
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    child_node.request_focus();
    frame(&mut runtime);
    assert!(child_node.has_primary_focus());
    assert!(!parent_node.has_focus());
    assert_eq!(log.take(), [(child.id(), Direction::Forward)]);
    child.set_focused(true);
    parent_node.request_focus();
    frame(&mut runtime);
    assert!(parent_node.has_primary_focus());
    assert!(!child_node.has_focus());
    assert_eq!(log.take(), [(parent.id(), Direction::Forward)]);
}

//! Exact View scope/owner comparisons, with native window trees driven independently.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Size, time::Instant};
use incular_platform::WindowId;
use incular_runtime::{Application, Runtime};
use incular_widgets::{
    Builder, LayoutBuilder, MediaQuery, SizedBox, View, ViewAnchor, ViewController, ViewId,
    ViewMetrics, Widget,
    internal::{Key, RenderKind},
};

const PRIMARY: ViewId = ViewId::PRIMARY;
const SIDE: ViewId = ViewId::new(100);

fn size() -> Size {
    Size::new(100., 80.)
}

fn aux(child: impl Into<Widget>) -> View {
    View::with_controller(
        ViewController::new(
            SIDE,
            ViewMetrics::new(120, 80, 2.),
            RuntimeEnvironment::default(),
        ),
        child,
    )
}

fn stage(child: impl Into<Widget>) -> Widget {
    let child = child.into();
    Builder::new(move |_| child.clone()).into()
}

fn run(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(size())).unwrap();
}

fn app_frame(app: &mut Application, window: WindowId, extent: Size) {
    app.run_window_frame_at(window, Constraints::tight(extent), Instant::now())
        .unwrap()
        .unwrap();
}

#[test]
fn only_a_child_inside_the_explicit_view_gets_its_metrics_and_view_id() {
    let outside = Rc::new(RefCell::new(Vec::new()));
    let inside = Rc::new(RefCell::new(Vec::new()));
    let root = Builder::new({
        let (outside, inside) = (outside.clone(), inside.clone());
        move |context| {
            outside
                .borrow_mut()
                .push(View::maybe_of(context).map(|data| data.id));
            aux(Builder::new({
                let inside = inside.clone();
                move |context| {
                    let id = View::maybe_of(context).map(|data| data.id);
                    let size = MediaQuery::size_of(context);
                    let ratio = MediaQuery::device_pixel_ratio_of(context);
                    inside.borrow_mut().push((id, size, ratio));
                    SizedBox::new().into()
                }
            }))
            .into()
        }
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    run(&mut runtime);
    assert_eq!(*outside.borrow(), [None]);
    assert_eq!(*inside.borrow(), [(Some(SIDE), Size::new(60., 40.), 2.)]);
}

#[test]
fn an_ancestor_context_finds_the_explicit_view_boundary_not_its_builder_proxy() {
    let view = Widget::from(View::primary(
        Widget::from(SizedBox::new()).with_key("sized child"),
    ))
    .with_key("native view");
    let mut runtime = Runtime::new(stage(view)).unwrap();
    run(&mut runtime);
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    let result = tree.find_render_object(root).unwrap();
    let explicit = tree.element_with_key(&Key::from("native view")).unwrap();
    let leaf = tree.element_with_key(&Key::from("sized child")).unwrap();
    assert_eq!(tree.render_id(root), Some(result));
    assert!(matches!(
        tree.render_object_kind(result),
        Some(RenderKind::LayoutBuilder)
    ));
    assert_ne!(tree.render_id(explicit), Some(result));
    assert_ne!(tree.render_id(leaf), Some(result));
    assert_eq!(
        tree.with_element_context(root, |context| context.find_render_object()),
        Some(tree.render_id(explicit)),
    );
    assert_eq!(
        tree.with_element_context(leaf, |context| View::of(context).id),
        Some(PRIMARY),
    );
}

#[test]
fn an_anchor_ancestor_context_finds_the_body_and_does_not_cross_to_the_side_view() {
    let body = Widget::from(SizedBox::new()).with_key("anchor body");
    let anchor = ViewAnchor::with_view(aux(SizedBox::new()), body);
    let controller = anchor.controller();
    let ancestor = stage(anchor.into_widget()).with_key("anchor ancestor");
    let mut runtime = Runtime::new(View::primary(ancestor).into()).unwrap();
    run(&mut runtime);
    let tree = runtime.tree();
    let root = tree
        .element_with_key(&Key::from("anchor ancestor"))
        .unwrap();
    let result = tree.find_render_object(root).unwrap();
    let body = tree.element_with_key(&Key::from("anchor body")).unwrap();
    let body_render = tree.render_id(body).unwrap();
    assert!(matches!(
        tree.render_object_kind(result),
        Some(RenderKind::LayoutBuilder)
    ));
    assert!(matches!(
        tree.render_object_kind(body_render),
        Some(RenderKind::Constrained { .. })
    ));
    assert_ne!(result, body_render);
    assert_eq!(
        tree.with_element_context(root, |context| context.find_render_object()),
        Some(Some(body_render)),
    );

    let mut app = Application::from_runtime(runtime, |_| {});
    let shell = app.primary_window();
    app_frame(&mut app, shell, size());
    let [side]: [WindowId; 1] = app.auxiliary_window_ids(shell).try_into().unwrap();
    app_frame(&mut app, side, Size::new(60., 40.));
    assert_eq!(app.active_window_ids(), [shell, side]);
    assert!(controller.data().attached);
}

fn spy(log: &Rc<RefCell<Vec<u8>>>, label: u8, child: impl Into<Widget>) -> Widget {
    let log = log.clone();
    let child = child.into();
    LayoutBuilder::new(move |_, _| {
        log.borrow_mut().push(label);
        child.clone()
    })
    .into()
}

#[test]
fn an_application_can_layout_the_auxiliary_window_before_the_anchoring_window() {
    let log: Rc<RefCell<Vec<u8>>> = Rc::default();
    let mut app = Application::new({
        let log = log.clone();
        move |_| {
            let side = spy(&log, 2, SizedBox::new());
            let body = spy(&log, 3, SizedBox::new());
            spy(&log, 1, ViewAnchor::with_view(aux(side), body))
        }
    })
    .unwrap();
    let parent = app.primary_window();
    app_frame(&mut app, parent, size());
    let [side]: [WindowId; 1] = app.auxiliary_window_ids(parent).try_into().unwrap();
    app_frame(&mut app, side, Size::new(60., 40.));
    assert_eq!(log.take(), [1, 3, 2]);

    // Real constraints change in each tree, but their layout order
    // belongs to the application host, not a shared PipelineOwner.
    app_frame(&mut app, side, Size::new(70., 50.));
    app_frame(&mut app, parent, Size::new(150., 100.));
    assert_eq!(log.take(), [2, 1, 3]);
}

#[test]
fn a_real_layout_builder_is_its_own_render_boundary_and_is_not_run_for_lookup() {
    use std::cell::Cell;

    let calls = Rc::new(Cell::new(0));
    let dynamic = Widget::from(LayoutBuilder::new({
        let calls = calls.clone();
        move |_, _| {
            calls.set(calls.get() + 1);
            Widget::from(SizedBox::new()).with_key("layout body")
        }
    }))
    .with_key("dynamic layout");
    let mut runtime = Runtime::new(stage(dynamic)).unwrap();
    let root = runtime.tree().root().unwrap();
    assert_eq!(
        runtime
            .tree()
            .with_element_context(root, |context| context.find_render_object()),
        Some(None),
    );
    assert_eq!(calls.get(), 0);

    run(&mut runtime);
    let tree = runtime.tree();
    let boundary = tree.element_with_key(&Key::from("dynamic layout")).unwrap();
    let body = tree.element_with_key(&Key::from("layout body")).unwrap();
    let expected = tree.render_id(boundary).unwrap();
    assert_ne!(tree.render_id(body), Some(expected));
    for context in [root, boundary] {
        assert_eq!(
            tree.with_element_context(context, |context| context.find_render_object()),
            Some(Some(expected)),
        );
    }
    assert_eq!(calls.get(), 1);
}

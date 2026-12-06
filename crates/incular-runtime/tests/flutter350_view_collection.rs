//! Flutter view collection ownership through Incular's live window command boundary.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, FlutterError, Size, time::Instant};
use incular_platform::{WindowId, WindowOperation};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Application, NativeWindowCommand, Runtime, Signal};
use incular_widgets::{
    Builder, Focus, FocusNode, View, ViewAnchor, ViewCollection, ViewController, ViewId,
    ViewMetrics, Widget, internal::RenderKind,
};

const ROOT: Size = Size {
    width: 800.,
    height: 600.,
};
const LEFT: Size = Size {
    width: 64.,
    height: 40.,
};
const RIGHT: Size = Size {
    width: 80.,
    height: 60.,
};
const PARENT_COLOR: Color = Color::rgba(37, 61, 97, 255);
const LEFT_COLOR: Color = Color::rgba(103, 55, 11, 255);
const RIGHT_COLOR: Color = Color::rgba(9, 107, 77, 255);

fn frame(app: &mut Application, id: WindowId, size: Size) -> DisplayList {
    app.run_window_frame_at(id, Constraints::tight(size), Instant::now())
        .unwrap()
        .expect("the view must still produce a frame")
        .0
}

fn colors(frame: &DisplayList) -> Vec<Color> {
    // Published frames keep content behind picture references.
    frame
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } => {
                Some(*color)
            }
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct Mounts {
    mounted: Cell<u32>,
    retired: Cell<u32>,
}

struct Mount(Rc<Mounts>);
impl Drop for Mount {
    fn drop(&mut self) {
        self.0.retired.set(self.0.retired.get() + 1);
    }
}

fn colored_view(view: ViewId, size: Size, color: Color, mounts: Rc<Mounts>) -> View {
    let controller = ViewController::new(
        view,
        ViewMetrics::new(size.width as u32, size.height as u32, 1.),
        RuntimeEnvironment::default(),
    );
    let child = Widget::with_mounted_value(
        move || {
            mounts.mounted.set(mounts.mounted.get() + 1);
            Mount(mounts.clone())
        },
        move |_, context| {
            assert_eq!(View::of(context).id, view);
            Widget::box_(size, color)
        },
    );
    View::with_controller(controller, child)
}

#[test]
fn explicit_view_entry_mounts_the_view_and_paints_in_the_primary_host() {
    let id = ViewId::new(93);
    let mounts = Rc::new(Mounts::default());
    let view = colored_view(id, ROOT, PARENT_COLOR, mounts.clone());
    let mut app = Application::with_explicit_views(move |_| view.clone()).unwrap();
    let primary = app.primary_window();

    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    assert_eq!(app.active_window_ids(), [primary]);
    assert!(app.auxiliary_window_ids(primary).is_empty());
    assert_eq!(mounts.mounted.get(), 1);
}

#[test]
fn empty_collection_may_mount_without_content_or_auxiliary_windows() {
    let collection = ViewCollection::new([]);
    assert!(collection.views().is_empty());
    let mut app = Application::with_explicit_views(move |_| collection.clone()).unwrap();
    let primary = app.primary_window();
    let _ = app.take_native_window_commands();
    assert!(colors(&frame(&mut app, primary, ROOT)).is_empty());
    assert_eq!(app.active_window_ids(), [primary]);
    assert!(app.auxiliary_window_ids(primary).is_empty());
    assert!(
        !app.take_native_window_commands()
            .iter()
            .any(|command| matches!(command, NativeWindowCommand::Create { .. }))
    );
}

#[test]
fn root_collection_keeps_independent_window_content_through_reorder_and_removal() {
    let stage = Signal::new(0_u8);
    let primary_mounts = Rc::new(Mounts::default());
    let left_mounts = Rc::new(Mounts::default());
    let right_mounts = Rc::new(Mounts::default());
    let main = colored_view(ViewId::PRIMARY, ROOT, PARENT_COLOR, primary_mounts.clone());
    let left = colored_view(ViewId::new(21), LEFT, LEFT_COLOR, left_mounts.clone());
    let right = colored_view(ViewId::new(22), RIGHT, RIGHT_COLOR, right_mounts.clone());
    let mut app = Application::new({
        let stage = stage.clone();
        move |_| {
            let views = match stage.get() {
                0 => vec![main.clone(), left.clone(), right.clone()],
                1 => vec![right.clone(), main.clone(), left.clone()],
                2 => vec![main.clone(), right.clone()],
                _ => vec![],
            };
            ViewCollection::new(views).into()
        }
    })
    .unwrap();
    let primary = app.primary_window();
    let _ = app.take_native_window_commands();
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    let creates: Vec<_> = app
        .take_native_window_commands()
        .into_iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Create { window_id, options } => {
                Some((window_id, options.initial_logical_size))
            }
            _ => None,
        })
        .collect();
    assert_eq!(creates.len(), 2);
    let left_id = creates.iter().find(|(_, size)| *size == LEFT).unwrap().0;
    let right_id = creates.iter().find(|(_, size)| *size == RIGHT).unwrap().0;
    assert_ne!(left_id, right_id);
    assert_eq!(colors(&frame(&mut app, left_id, LEFT)), [LEFT_COLOR]);
    assert_eq!(colors(&frame(&mut app, right_id, RIGHT)), [RIGHT_COLOR]);

    stage.set(1);
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    assert_eq!(colors(&frame(&mut app, left_id, LEFT)), [LEFT_COLOR]);
    assert_eq!(colors(&frame(&mut app, right_id, RIGHT)), [RIGHT_COLOR]);
    assert!(
        !app.take_native_window_commands()
            .iter()
            .any(|command| matches!(
                command,
                NativeWindowCommand::Create { .. }
                    | NativeWindowCommand::Operate(incular_platform::WindowCommand {
                        operation: WindowOperation::Close,
                        ..
                    })
            ))
    );
    for mounts in [&primary_mounts, &left_mounts, &right_mounts] {
        assert_eq!(mounts.mounted.get(), 1);
        assert_eq!(mounts.retired.get(), 0);
    }

    stage.set(2);
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    let commands = app.take_native_window_commands();
    let closed: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if command.operation == WindowOperation::Close =>
            {
                Some(command.window_id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(closed, [left_id]);
    assert_eq!(app.auxiliary_window_ids(primary), [right_id]);
    assert_eq!(left_mounts.retired.get(), 1);
    assert_eq!(colors(&frame(&mut app, right_id, RIGHT)), [RIGHT_COLOR]);
    assert_eq!(right_mounts.mounted.get(), 1);

    stage.set(3);
    assert!(colors(&frame(&mut app, primary, ROOT)).is_empty());
    let _ = app.take_native_window_commands();
    assert_eq!(app.active_window_ids(), [primary]);
    assert_eq!(primary_mounts.retired.get(), 1);
    assert_eq!(right_mounts.retired.get(), 1);
}

fn rejected_collection(root: Widget, error: &str) {
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            let mut app = Application::new(move |_| root.clone()).unwrap();
            let primary = app.primary_window();
            let _ = app.take_native_window_commands();
            let _ = frame(&mut app, primary, ROOT);
            assert!(app.auxiliary_window_ids(primary).is_empty());
            assert!(
                !app.take_native_window_commands()
                    .iter()
                    .any(|command| { matches!(command, NativeWindowCommand::Create { .. }) })
            );
        },
    );
    assert_eq!(*reports.borrow(), [error]);
}

#[test]
fn collection_rejects_an_explicit_view_ancestor() {
    rejected_collection(
        View::primary(ViewCollection::new([View::new(
            ViewId::new(21),
            Widget::box_(LEFT, LEFT_COLOR),
        )]))
        .into(),
        "ViewCollection cannot be mounted within an explicit View",
    );
}

#[test]
fn duplicate_view_ids_are_rejected_before_requesting_an_auxiliary_window() {
    let id = ViewId::new(21);
    rejected_collection(
        ViewCollection::new([
            View::new(id, Widget::box_(LEFT, LEFT_COLOR)),
            View::new(id, Widget::box_(RIGHT, RIGHT_COLOR)),
        ])
        .into(),
        "ViewCollection contains view 21 more than once",
    );
}

#[test]
fn anchored_collection_removes_its_side_windows_without_replacing_the_focused_body() {
    let phase = Signal::new(0_u8);
    let retained_focus = FocusNode::new();
    let body_mounts = Rc::new(Mounts::default());
    let body = Widget::from(
        Focus::new(Widget::with_mounted_value(
            {
                let body_mounts = body_mounts.clone();
                move || {
                    body_mounts.mounted.set(body_mounts.mounted.get() + 1);
                    Mount(body_mounts.clone())
                }
            },
            |_, context| {
                assert_eq!(View::of(context).id, ViewId::PRIMARY);
                Widget::box_(ROOT, PARENT_COLOR)
            },
        ))
        .node(retained_focus.clone()),
    );
    let main = ViewController::new(
        ViewId::PRIMARY,
        ViewMetrics::new(800, 600, 1.),
        RuntimeEnvironment::default(),
    );
    let left = colored_view(ViewId::new(31), LEFT, LEFT_COLOR, Rc::default());
    let right = colored_view(ViewId::new(32), RIGHT, RIGHT_COLOR, Rc::default());
    let mut app = Application::new({
        let phase = phase.clone();
        move |_| {
            let side = match phase.get() {
                0 => ViewCollection::new([left.clone()])
                    .with_group(ViewCollection::new([right.clone()])),
                1 => ViewCollection::new([left.clone(), left.clone()]),
                _ => ViewCollection::default(),
            };
            View::with_controller(
                main.clone(),
                ViewAnchor::with_view_collection(side, body.clone()),
            )
            .into()
        }
    })
    .unwrap();
    let primary = app.primary_window();
    let _ = app.take_native_window_commands();
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    let creates: Vec<_> = app
        .take_native_window_commands()
        .into_iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Create { window_id, options } => {
                Some((window_id, options.initial_logical_size))
            }
            _ => None,
        })
        .collect();
    assert_eq!(creates.len(), 2);
    for (id, size) in &creates {
        let expected = if *size == LEFT {
            LEFT_COLOR
        } else {
            assert_eq!(*size, RIGHT);
            RIGHT_COLOR
        };
        assert_eq!(colors(&frame(&mut app, *id, *size)), [expected]);
    }

    retained_focus.request_focus();
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    assert!(retained_focus.has_primary_focus());
    let _ = app.take_native_window_commands();

    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            phase.set(1);
            assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
            assert!(retained_focus.has_primary_focus());
            assert_eq!(app.auxiliary_window_ids(primary).len(), 2);
            assert!(
                creates
                    .iter()
                    .all(|(id, _)| app.auxiliary_window_ids(primary).contains(id))
            );
        },
    );
    assert_eq!(
        *reports.borrow(),
        ["ViewCollection contains view 31 more than once"]
    );
    assert!(
        !app.take_native_window_commands()
            .iter()
            .any(|command| matches!(
                command,
                NativeWindowCommand::Create { .. }
                    | NativeWindowCommand::Operate(incular_platform::WindowCommand {
                        operation: WindowOperation::Close,
                        ..
                    })
            ))
    );

    phase.set(2);
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    assert!(retained_focus.has_primary_focus());
    let commands = app.take_native_window_commands();
    let closed: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if command.operation == WindowOperation::Close =>
            {
                Some(command.window_id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(closed.len(), creates.len());
    assert!(creates.iter().all(|(id, _)| closed.contains(id)));
    assert_eq!(app.active_window_ids(), [primary]);
    assert_eq!(body_mounts.mounted.get(), 1);
    assert_eq!(body_mounts.retired.get(), 0);
}

#[test]
fn moving_views_between_root_and_nested_groups_keeps_their_live_content() {
    let swapped = Signal::new(false);
    let primary_mounts = Rc::new(Mounts::default());
    let side_mounts = Rc::new(Mounts::default());
    let primary_view = colored_view(ViewId::PRIMARY, ROOT, PARENT_COLOR, primary_mounts.clone());
    let side = colored_view(ViewId::new(41), LEFT, LEFT_COLOR, side_mounts.clone());
    let mut app = Application::new({
        let swapped = swapped.clone();
        move |_| {
            let (direct, grouped) = if swapped.get() {
                (side.clone(), primary_view.clone())
            } else {
                (primary_view.clone(), side.clone())
            };
            ViewCollection::new([direct])
                .with_group(ViewCollection::new([grouped]))
                .into()
        }
    })
    .unwrap();
    let primary = app.primary_window();
    let _ = app.take_native_window_commands();
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    let side = app.auxiliary_window_ids(primary)[0];
    assert_eq!(colors(&frame(&mut app, side, LEFT)), [LEFT_COLOR]);
    let _ = app.take_native_window_commands();
    for value in [true, false] {
        swapped.set(value);
        assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
        assert_eq!(app.auxiliary_window_ids(primary), [side]);
        assert_eq!(colors(&frame(&mut app, side, LEFT)), [LEFT_COLOR]);
        assert!(!app.take_native_window_commands().iter().any(|command| {
            matches!(
                command,
                NativeWindowCommand::Create { .. }
                    | NativeWindowCommand::Operate(incular_platform::WindowCommand {
                        operation: WindowOperation::Close,
                        ..
                    })
            )
        }));
        assert_eq!(primary_mounts.mounted.get(), 1);
        assert_eq!(primary_mounts.retired.get(), 0);
        assert_eq!(side_mounts.mounted.get(), 1);
        assert_eq!(side_mounts.retired.get(), 0);
    }
}

#[test]
fn duplicate_view_ids_are_rejected_across_nested_groups_before_attach() {
    let id = ViewId::new(21);
    rejected_collection(
        ViewCollection::new([View::new(id, Widget::box_(LEFT, LEFT_COLOR))])
            .with_group(ViewCollection::new([View::new(
                id,
                Widget::box_(RIGHT, RIGHT_COLOR),
            )]))
            .into(),
        "ViewCollection contains view 21 more than once",
    );
}

#[test]
fn collection_visits_mounted_member_slots_through_one_native_stack() {
    let keep_sides = Signal::new(true);
    let parent = View::primary(Widget::box_(ROOT, PARENT_COLOR));
    let left = View::new(ViewId::new(11), Widget::box_(LEFT, LEFT_COLOR));
    let right = View::new(ViewId::new(12), Widget::box_(RIGHT, RIGHT_COLOR));
    let builds = Rc::new(Cell::new(0));
    let root = Builder::new({
        let keep_sides = keep_sides.clone();
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            let members = if keep_sides.get() {
                vec![parent.clone(), left.clone(), right.clone()]
            } else {
                vec![parent.clone()]
            };
            ViewCollection::new(members).into()
        }
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    let inspect = |runtime: &Runtime| {
        let tree = runtime.tree();
        let root = tree.root().unwrap();
        let render = tree
            .with_element_context(root, |context| context.find_render_object())
            .unwrap()
            .expect("Incular's collection uses a retained Stack render boundary");
        assert!(matches!(
            tree.render_object_kind(render),
            Some(RenderKind::Stack { .. })
        ));
        let stack = tree.element_for_render(render).unwrap();
        let mut members = Vec::new();
        tree.with_element_context(stack, |context| {
            context.visit_child_elements(|id, _| members.push(id));
        })
        .unwrap();
        (render, members)
    };

    let (paint, _) = runtime.run_frame(Constraints::tight(ROOT)).unwrap();
    assert_eq!(colors(&paint), [PARENT_COLOR]);
    let before = builds.get();
    let (render, before_slots) = inspect(&runtime);
    assert_eq!(before_slots.len(), 3);
    assert_eq!(builds.get(), before, "inspection must not run a builder");

    keep_sides.set(false);
    let (paint, _) = runtime.run_frame(Constraints::tight(ROOT)).unwrap();
    assert_eq!(colors(&paint), [PARENT_COLOR]);
    let (after_render, after_slots) = inspect(&runtime);
    assert_eq!(render, after_render);
    assert_eq!(after_slots, [before_slots[0]]);
}

#[test]
fn invalid_collection_updates_keep_the_previously_attached_window_live() {
    let phase = Signal::new(0_u8);
    let side_mounts = Rc::new(Mounts::default());
    let id = ViewId::new(51);
    let side = colored_view(id, LEFT, LEFT_COLOR, side_mounts.clone());
    let conflicting = colored_view(id, RIGHT, RIGHT_COLOR, Rc::default());
    let main = View::primary(Widget::box_(ROOT, PARENT_COLOR));
    let mut app = Application::new({
        let phase = phase.clone();
        move |_| {
            let views = match phase.get() {
                0 => vec![main.clone(), side.clone()],
                1 => vec![main.clone(), side.clone(), side.clone()],
                2 => vec![main.clone(), side.clone(), conflicting.clone()],
                _ => vec![main.clone()],
            };
            ViewCollection::new(views).into()
        }
    })
    .unwrap();
    let primary = app.primary_window();
    let _ = app.take_native_window_commands();
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    let side = app.auxiliary_window_ids(primary)[0];
    assert_eq!(colors(&frame(&mut app, side, LEFT)), [LEFT_COLOR]);
    let _ = app.take_native_window_commands();
    let reports = Rc::new(RefCell::new(Vec::new()));

    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            for invalid in [1, 2] {
                phase.set(invalid);
                let paint = frame(&mut app, primary, ROOT);
                let commands = app.take_native_window_commands();
                assert_eq!(app.auxiliary_window_ids(primary), [side]);
                assert!(!commands.iter().any(|command| matches!(
                    command,
                    NativeWindowCommand::Create { .. }
                        | NativeWindowCommand::Operate(incular_platform::WindowCommand {
                            operation: WindowOperation::Close,
                            ..
                        })
                )));
                assert_eq!(colors(&paint), [PARENT_COLOR]);
                assert_eq!(colors(&frame(&mut app, side, LEFT)), [LEFT_COLOR]);
                assert_eq!(side_mounts.mounted.get(), 1);
                assert_eq!(side_mounts.retired.get(), 0);
            }
        },
    );
    assert_eq!(
        *reports.borrow(),
        ["ViewCollection contains view 51 more than once"; 2]
    );
    assert!(!app.close_window(WindowId::from_parts(900, 0)));
    assert_eq!(app.auxiliary_window_ids(primary), [side]);

    phase.set(3);
    assert_eq!(colors(&frame(&mut app, primary, ROOT)), [PARENT_COLOR]);
    let _ = app.take_native_window_commands();
    assert!(app.auxiliary_window_ids(primary).is_empty());
    assert_eq!(side_mounts.retired.get(), 1);
    assert!(!app.close_window(side));
}

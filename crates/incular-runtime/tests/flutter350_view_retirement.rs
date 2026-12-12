//! Pinned Flutter ViewAnchor and ViewCollection lifetime comparisons.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_platform::{WindowId, WindowOperation, WindowOptions};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Application, NativeWindowCommand, Signal};
use incular_widgets::{
    ColoredBox, GlobalKey, SizedBox, View, ViewAnchor, ViewController, ViewId, ViewMetrics, Widget,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const YELLOW: Color = Color::rgba(255, 253, 231, 255);

#[derive(Default)]
struct Lifetimes {
    mounted: Cell<u32>,
    retired: Cell<u32>,
}

struct Bound(Rc<Lifetimes>);

impl Drop for Bound {
    fn drop(&mut self) {
        self.0.retired.set(self.0.retired.get() + 1);
    }
}

fn observed(lifetimes: &Rc<Lifetimes>, color: Color) -> Widget {
    Widget::with_mounted_value(
        {
            let lifetimes = lifetimes.clone();
            move || {
                lifetimes.mounted.set(lifetimes.mounted.get() + 1);
                Bound(lifetimes.clone())
            }
        },
        move |_, _| ColoredBox::new(color, SizedBox::square(20.)).into(),
    )
}

fn side_view(child: Widget) -> View {
    View::with_controller(
        ViewController::new(
            ViewId::new(107),
            ViewMetrics::new(60, 40, 1.),
            RuntimeEnvironment::default(),
        ),
        child,
    )
}

fn frame(app: &mut Application, id: WindowId) -> DisplayList {
    app.run_window_frame_at(id, Constraints::tight(Size::new(60., 40.)), Instant::now())
        .unwrap()
        .unwrap()
        .0
}

fn contains(list: &DisplayList, expected: Color) -> bool {
    list.expanded().commands().iter().any(|op| matches!(
        op, PaintCommand::Rect{color, ..} | PaintCommand::HardEdgeRect{color,..} if *color == expected
    ))
}

#[test]
fn removing_the_side_view_from_a_live_anchor_retires_its_state_and_render_surface() {
    let show = Signal::new(true);
    let lifetimes = Rc::new(Lifetimes::default());
    let side = side_view(observed(&lifetimes, YELLOW));
    let mut app = Application::new({
        let show = show.clone();
        move |_| {
            let body = ColoredBox::new(RED, SizedBox::square(10.));
            let anchor = if show.get() {
                ViewAnchor::with_view(side.clone(), body)
            } else {
                ViewAnchor::new(body)
            };
            ColoredBox::new(GREEN, anchor.into_widget()).into()
        }
    })
    .unwrap();
    let parent = app.primary_window();
    assert!(contains(&frame(&mut app, parent), RED));
    let [child]: [WindowId; 1] = app.auxiliary_window_ids(parent).try_into().unwrap();
    assert!(contains(&frame(&mut app, child), YELLOW));
    assert_eq!(lifetimes.mounted.get(), 1);
    assert_eq!(lifetimes.retired.get(), 0);

    show.set(false);
    let remaining = frame(&mut app, parent);
    let close = app
        .take_native_window_commands()
        .into_iter()
        .filter_map(|request| match request {
            NativeWindowCommand::Operate(command)
                if matches!(command.operation, WindowOperation::Close) =>
            {
                Some(command.window_id)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(close, [child]);
    assert!(contains(&remaining, RED));
    assert!(!contains(&remaining, YELLOW));
    assert_eq!(app.active_window_ids(), [parent]);
    assert!(app.auxiliary_window_ids(parent).is_empty());
    assert_eq!(lifetimes.retired.get(), 1);
    assert!(
        app.run_window_frame_at(
            child,
            Constraints::tight(Size::new(60., 40.)),
            Instant::now()
        )
        .unwrap()
        .is_none()
    );
}

#[test]
fn removing_one_explicit_native_window_disposes_only_its_content() {
    let primary_life = Rc::new(Lifetimes::default());
    let secondary_life = Rc::new(Lifetimes::default());
    let primary = observed(&primary_life, RED);
    let mut app = Application::new(move |_| primary.clone()).unwrap();
    let a = app.primary_window();
    let b = app
        .open_window(WindowOptions::default(), observed(&secondary_life, GREEN))
        .unwrap()
        .id();
    assert!(contains(&frame(&mut app, a), RED));
    assert!(contains(&frame(&mut app, b), GREEN));
    assert_eq!(secondary_life.mounted.get(), 1);

    assert!(app.close_window(b));
    assert_eq!(app.active_window_ids(), [a]);
    assert_eq!(secondary_life.retired.get(), 1);
    assert_eq!(primary_life.retired.get(), 0);
    assert!(
        app.run_window_frame_at(b, Constraints::tight(Size::new(60., 40.)), Instant::now())
            .unwrap()
            .is_none()
    );
}

fn wrap_anchor_round_trip(keyed: bool) {
    let wrapped = Signal::new(false);
    let lifetimes = Rc::new(Lifetimes::default());
    let anchor = ViewAnchor::with_view(
        side_view(observed(&lifetimes, YELLOW)),
        ColoredBox::empty(GREEN),
    );
    let controller = anchor.controller();
    let anchor = Widget::from(anchor);
    let anchor = if keyed {
        anchor.with_key(GlobalKey::new())
    } else {
        anchor
    };
    let mut app = Application::new({
        let wrapped = wrapped.clone();
        move |_| {
            if wrapped.get() {
                ColoredBox::new(RED, anchor.clone()).into()
            } else {
                anchor.clone()
            }
        }
    })
    .unwrap();
    let parent = app.primary_window();
    assert!(contains(&frame(&mut app, parent), GREEN));
    let [previous]: [WindowId; 1] = app.auxiliary_window_ids(parent).try_into().unwrap();
    let mut lease = controller.active_handle().unwrap();
    assert!(contains(&frame(&mut app, previous), YELLOW));
    let _ = app.take_native_window_commands();

    for should_wrap in [true, false] {
        wrapped.set(should_wrap);
        let root_paint = frame(&mut app, parent);
        assert!(contains(&root_paint, GREEN));
        assert_eq!(contains(&root_paint, RED), should_wrap);
        let commands = app.take_native_window_commands();
        let [current]: [WindowId; 1] = app.auxiliary_window_ids(parent).try_into().unwrap();
        assert_eq!(app.active_window_ids(), [parent, current]);
        assert!(contains(&frame(&mut app, current), YELLOW));
        let created = commands
            .iter()
            .filter_map(|command| match command {
                NativeWindowCommand::Create { window_id, .. } => Some(*window_id),
                _ => None,
            })
            .collect::<Vec<_>>();
        let closed = commands
            .iter()
            .filter_map(|command| match command {
                NativeWindowCommand::Operate(command)
                    if matches!(command.operation, WindowOperation::Close) =>
                {
                    Some(command.window_id)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(current, previous);
        assert!(created.is_empty() && closed.is_empty());
        assert_eq!(lifetimes.mounted.get(), 1);
        assert_eq!(lifetimes.retired.get(), 0);
        let new_lease = controller.active_handle().unwrap();
        assert_eq!(new_lease == lease, keyed);
        lease = new_lease;
    }
}

#[test]
fn an_unkeyed_anchor_transfers_its_side_lease_without_reopening_the_window() {
    wrap_anchor_round_trip(false);
}

#[test]
fn an_explicit_global_key_preserves_the_side_state_and_handle_through_root_wraps() {
    wrap_anchor_round_trip(true);
}

#[test]
fn another_controller_cannot_inherit_a_parked_views_window_or_mounted_state() {
    let replace = Signal::new(false);
    let old_life = Rc::new(Lifetimes::default());
    let new_life = Rc::new(Lifetimes::default());
    let old = side_view(observed(&old_life, YELLOW));
    let next = side_view(observed(&new_life, RED));
    assert_eq!(old.data().id, next.data().id);
    let mut app = Application::new({
        let replace = replace.clone();
        move |_| {
            if replace.get() {
                SizedBox::new()
                    .child(ViewAnchor::with_view(
                        next.clone(),
                        ColoredBox::empty(GREEN),
                    ))
                    .into()
            } else {
                ViewAnchor::with_view(old.clone(), ColoredBox::empty(GREEN)).into()
            }
        }
    })
    .unwrap();
    let primary = app.primary_window();
    assert!(contains(&frame(&mut app, primary), GREEN));
    let previous = app.auxiliary_window_ids(primary)[0];
    assert!(contains(&frame(&mut app, previous), YELLOW));
    let _ = app.take_native_window_commands();

    replace.set(true);
    assert!(contains(&frame(&mut app, primary), GREEN));
    let _ = app.take_native_window_commands();
    let [current]: [WindowId; 1] = app.auxiliary_window_ids(primary).try_into().unwrap();
    assert_ne!(previous, current);
    assert_eq!(old_life.retired.get(), 1);
    assert!(contains(&frame(&mut app, current), RED));
    assert_eq!(new_life.mounted.get(), 1);
}

#[test]
fn positioned_parent_data_keeps_anchored_text_at_bottom_right_after_rebuild() {
    use incular_accessibility::MobileAccessibilityProjection;
    use incular_widgets::{Directionality, Positioned, Stack, Text, TextDirection};

    let second = Signal::new(false);
    let side = side_view(Directionality::new(TextDirection::Ltr, Text::new("Side-view")).into());
    let mut app = Application::new({
        let second = second.clone();
        move |_| {
            let label = if second.get() {
                "bottom-right-again"
            } else {
                "bottom-right"
            };
            Directionality::new(
                TextDirection::Ltr,
                Stack::new([Positioned::new(ViewAnchor::with_view(
                    side.clone(),
                    Text::new(label),
                ))
                .right(0.)
                .bottom(0.)]),
            )
            .into()
        }
    })
    .unwrap();

    let primary = app.primary_window();
    app.set_semantics_enabled(primary, true);
    let primary_frame = |app: &mut Application| {
        app.run_window_frame_at(
            primary,
            Constraints::tight(Size::new(800., 600.)),
            Instant::now(),
        )
        .unwrap()
        .unwrap();
    };
    let primary_text = |app: &mut Application, label: &str| {
        let snapshot = app
            .sync_semantics_projection(primary, &mut MobileAccessibilityProjection::new())
            .unwrap();
        let labels: Vec<_> = snapshot
            .nodes
            .iter()
            .filter_map(|node| node.semantic.label.as_deref().map(|label| (label, node)))
            .collect();
        let [(actual, node)] = labels.as_slice() else {
            panic!("expected only the positioned text in the primary surface: {labels:?}");
        };
        assert_eq!(*actual, label);
        let bounds = node.semantic.bounds;
        assert!(bounds.size.width > 0. && bounds.size.height > 0.);
        assert_eq!(bounds.origin.x + bounds.size.width, 800.);
        assert_eq!(bounds.origin.y + bounds.size.height, 600.);
        (node.native_id, bounds.size.width)
    };

    primary_frame(&mut app);
    let original = primary_text(&mut app, "bottom-right");
    let [auxiliary]: [WindowId; 1] = app.auxiliary_window_ids(primary).try_into().unwrap();
    app.set_semantics_enabled(auxiliary, true);
    let _ = frame(&mut app, auxiliary);
    let side = app
        .sync_semantics_projection(auxiliary, &mut MobileAccessibilityProjection::new())
        .unwrap();
    assert!(
        side.nodes
            .iter()
            .any(|node| node.semantic.label.as_deref() == Some("Side-view"))
    );
    let _ = app.take_native_window_commands();

    second.set(true);
    primary_frame(&mut app);
    let rebuilt = primary_text(&mut app, "bottom-right-again");
    assert_eq!(rebuilt.0, original.0);
    assert!(rebuilt.1 > original.1);
    assert_eq!(app.auxiliary_window_ids(primary), [auxiliary]);
    assert!(app.take_native_window_commands().is_empty());
}

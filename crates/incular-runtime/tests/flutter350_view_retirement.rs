//! Pinned Flutter ViewAnchor and ViewCollection lifetime comparisons.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_platform::{WindowId, WindowOperation, WindowOptions};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Application, NativeWindowCommand, Signal};
use incular_widgets::{
    ColoredBox, SizedBox, View, ViewAnchor, ViewController, ViewId, ViewMetrics, Widget,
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
    list.commands().iter().any(|op| matches!(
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

#[test]
fn a_root_builder_rejects_a_different_wrapper_type_without_retiring_the_live_side_view() {
    let wrapped = Signal::new(false);
    let lifetimes = Rc::new(Lifetimes::default());
    let anchor = Widget::from(ViewAnchor::with_view(
        side_view(observed(&lifetimes, YELLOW)),
        ColoredBox::empty(GREEN),
    ));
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
    let [side]: [WindowId; 1] = app.auxiliary_window_ids(parent).try_into().unwrap();
    assert!(contains(&frame(&mut app, side), YELLOW));

    wrapped.set(true);
    let error = app
        .run_window_frame_at(
            parent,
            Constraints::tight(Size::new(60., 40.)),
            Instant::now(),
        )
        .unwrap_err();
    assert!(
        error.to_string().contains(
            "cannot directly update a mounted LayoutBuilder with a different widget type"
        )
    );
    assert_eq!(app.auxiliary_window_ids(parent), [side]);
    assert!(contains(&frame(&mut app, side), YELLOW));
    assert_eq!(lifetimes.mounted.get(), 1);
    assert_eq!(lifetimes.retired.get(), 0);
}

//! Pinned Flutter 3.50.0 widgets/mouse_region_test.dart comparisons.
//! Pointer samples and effective cursor observations are headless.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Alignment, Constraints};
use incular_core::{InputEvent, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_platform::{HoverDeviceChange, HoverDeviceEvent, PlatformEvent};
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{
    Align, CustomPaint, CustomPainter, MouseCursor, MouseRegion, MouseTrackerAnnotation, SizedBox,
    Stack, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn move_mouse(runtime: &mut Runtime, x: f32, y: f32) {
    let _ = runtime.handle_platform_event(PlatformEvent::Input(InputEvent::PointerWithMetadata {
        pointer: 0,
        device: 1,
        kind: PointerDeviceKind::Mouse,
        buttons: 0,
        button: None,
        sample: Default::default(),
        phase: PointerPhase::Move,
        position: Offset::new(x, y),
    }));
}

fn top_left(child: impl Into<Widget>) -> Widget {
    Align::new(Alignment::TOP_LEFT, child).into()
}

#[test]
fn tracker_annotation_diagnostics_describe_the_callbacks_and_cursor_that_route() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let annotation = MouseTrackerAnnotation::new()
        .on_enter({
            let log = log.clone();
            move |event| log.borrow_mut().push(event.phase)
        })
        .on_exit({
            let log = log.clone();
            move |event| log.borrow_mut().push(event.phase)
        });
    let description = |annotation: &MouseTrackerAnnotation, details: &str| {
        assert_eq!(
            annotation.to_string(),
            format!(
                "MouseTrackerAnnotation#{:05x}({details})",
                annotation.short_id()
            )
        );
    };
    description(&annotation, "callbacks: [enter, exit]");
    description(&MouseTrackerAnnotation::new(), "callbacks: <none>");
    let grab = MouseTrackerAnnotation::new()
        .on_enter(|_| {})
        .cursor(MouseCursor::Grab);
    description(&grab, "callbacks: [enter], cursor: SystemMouseCursor(grab)");
    assert_eq!(grab.clone().to_string(), grab.to_string());
    assert_ne!(grab.short_id(), annotation.short_id());
    assert!(
        log.borrow().is_empty(),
        "diagnostics must not invoke callbacks"
    );

    let annotation = annotation.cursor(MouseCursor::Grab);
    let region = MouseRegion::new(SizedBox::square(40.)).with_annotation(&annotation);
    let mut runtime = Runtime::new(top_left(region)).unwrap();
    frame(&mut runtime);
    move_mouse(&mut runtime, 100., 100.);
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Basic);
    move_mouse(&mut runtime, 20., 20.);
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Grab);
    move_mouse(&mut runtime, 30., 30.);
    assert_eq!(*log.borrow(), [PointerPhase::Enter]);
    move_mouse(&mut runtime, 100., 100.);
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Basic);
    assert_eq!(*log.borrow(), [PointerPhase::Enter, PointerPhase::Exit]);
}

fn update(runtime: &mut Runtime, widget: Widget) {
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, widget).unwrap();
    frame(runtime);
}

type PaintLog = Rc<RefCell<Vec<&'static str>>>;

struct TracedPainter(PaintLog);

impl CustomPainter for TracedPainter {
    fn paint(&self, _size: Size) -> DisplayList {
        self.0.borrow_mut().push("paint");
        DisplayList::default()
    }

    fn should_repaint(&self, _old: &Self) -> bool {
        false
    }
}

fn painted_child(log: &PaintLog) -> CustomPaint {
    CustomPaint::from_painter(Size::new(10., 10.), TracedPainter(log.clone()))
}

fn connect_mouse(runtime: &mut Runtime, position: Offset) {
    let _ = runtime.handle_platform_event(PlatformEvent::HoverDevice(HoverDeviceEvent {
        pointer: 0,
        device: 1,
        kind: PointerDeviceKind::Mouse,
        position,
        change: HoverDeviceChange::Added,
    }));
}

#[test]
fn a_mouse_region_paints_its_child_once_with_or_without_a_connected_pointer() {
    for connected in [false, true] {
        let log = PaintLog::default();
        let mut runtime = Runtime::new(
            MouseRegion::new(painted_child(&log))
                .on_enter(|_| {})
                .into(),
        )
        .unwrap();
        if connected {
            connect_mouse(&mut runtime, Offset::ZERO);
        }
        frame(&mut runtime);
        assert_eq!(log.take(), ["paint"]);
    }
}

#[test]
fn replacing_only_hover_callbacks_uses_the_new_handler_without_repainting() {
    let log = PaintLog::default();
    let make = |version| {
        let paint = MouseRegion::new(painted_child(&log));
        let callbacks = |action| {
            let log = log.clone();
            move |_| log.borrow_mut().push(action)
        };
        let region = match version {
            1 => paint
                .on_enter(callbacks("enter1"))
                .on_hover(callbacks("hover1"))
                .on_exit(callbacks("exit1")),
            2 => paint
                .on_enter(callbacks("enter2"))
                .on_hover(callbacks("hover2"))
                .on_exit(callbacks("exit2")),
            _ => paint.opaque(false),
        };
        top_left(SizedBox::square(10.).child(region))
    };
    let mut runtime = Runtime::new(make(1)).unwrap();
    connect_mouse(&mut runtime, Offset::new(20., 20.));
    frame(&mut runtime);
    assert_eq!(log.take(), ["paint"]);
    move_mouse(&mut runtime, 5., 5.);
    assert_eq!(log.take(), ["enter1", "hover1"]);
    update(&mut runtime, make(2));
    assert!(log.take().is_empty());
    move_mouse(&mut runtime, 6., 6.);
    assert_eq!(log.take(), ["hover2"]);
    update(&mut runtime, make(0));
    assert_eq!(log.take(), ["paint"]);
}

#[test]
fn opacity_change_repaints_before_the_stationary_pointer_enters_the_uncovered_region() {
    let log = PaintLog::default();
    let make = |opaque| {
        let beneath = MouseRegion::new(SizedBox::expand()).on_enter({
            let log = log.clone();
            move |_| log.borrow_mut().push("hover-enter")
        });
        let top = MouseRegion::new(painted_child(&log))
            .opaque(opaque)
            .on_hover(|_| {});
        Widget::from(Stack::new([
            beneath.into(),
            top_left(SizedBox::square(10.).child(top)),
        ]))
    };
    let mut runtime = Runtime::new(make(true)).unwrap();
    connect_mouse(&mut runtime, Offset::new(5., 5.));
    frame(&mut runtime);
    assert_eq!(log.take(), ["paint"]);
    update(&mut runtime, make(false));
    assert_eq!(log.take(), ["paint", "hover-enter"]);
}

// Upstream :667. A positioned sample establishes the simulated mouse in
// Incular; the cursor is the runtime's effective native-boundary result.
#[test]
fn cursor_uses_basic_outside_and_text_inside_the_region() {
    let root = top_left(
        MouseRegion::new(SizedBox::new().width(10.).height(10.)).cursor(MouseCursor::Text),
    );
    let mut runtime = Runtime::new(root).unwrap();
    frame(&mut runtime);
    move_mouse(&mut runtime, 100., 100.);
    frame(&mut runtime);
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Basic);
    move_mouse(&mut runtime, 5., 5.);
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Text);
    move_mouse(&mut runtime, 100., 100.);
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Basic);
}

#[derive(Default)]
struct Logs {
    enters: Cell<usize>,
    paints: Cell<usize>,
}

struct CountingPainter(Rc<Logs>);
impl CustomPainter for CountingPainter {
    fn paint(&self, _: Size) -> DisplayList {
        self.0.paints.set(self.0.paints.get() + 1);
        DisplayList::default()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false // Flutter's delegates in both registrations use the same null key.
    }
}

fn paint_region(
    logs: &Rc<Logs>,
    child_cursor: Option<MouseCursor>,
    nested: bool,
    observe_enter: bool,
) -> Widget {
    let mut region = MouseRegion::new(CustomPaint::from_painter(
        Size::new(10., 10.),
        CountingPainter(logs.clone()),
    ));
    if let Some(cursor) = child_cursor {
        region = region.cursor(cursor);
    }
    if observe_enter {
        let logs = logs.clone();
        region = region.on_enter(move |_| logs.enters.set(logs.enters.get() + 1));
    }
    if nested {
        top_left(MouseRegion::new(region).cursor(MouseCursor::NotAllowed))
    } else {
        top_left(region)
    }
}

fn sample(runtime: &Runtime, logs: &Logs) -> (MouseCursor, usize, usize) {
    (
        runtime.effective_mouse_cursor(),
        logs.enters.replace(0),
        logs.paints.replace(0),
    )
}

// Upstream :1665.
#[test]
fn changing_cursor_under_stationary_mouse_updates_it_without_reentering() {
    let logs = Rc::new(Logs::default());
    let mut runtime = Runtime::new(paint_region(
        &logs,
        Some(MouseCursor::NotAllowed),
        false,
        true,
    ))
    .unwrap();
    move_mouse(&mut runtime, 100., 100.);
    frame(&mut runtime);
    move_mouse(&mut runtime, 5., 5.);
    let before = sample(&runtime, &logs);

    update(
        &mut runtime,
        paint_region(&logs, Some(MouseCursor::Text), false, true),
    );
    let after = sample(&runtime, &logs);
    assert_eq!(
        [before, after],
        [(MouseCursor::NotAllowed, 1, 1), (MouseCursor::Text, 0, 1)]
    );
}

// Upstream :1726. Omission uses the default defer cursor.
#[test]
fn default_cursor_defers_to_parent_under_stationary_mouse() {
    let logs = Rc::new(Logs::default());
    let mut runtime =
        Runtime::new(paint_region(&logs, Some(MouseCursor::Text), true, true)).unwrap();
    move_mouse(&mut runtime, 100., 100.);
    frame(&mut runtime);
    move_mouse(&mut runtime, 5., 5.);
    let explicit = sample(&runtime, &logs);

    update(&mut runtime, paint_region(&logs, None, true, true));
    let deferred = sample(&runtime, &logs);
    update(
        &mut runtime,
        paint_region(&logs, Some(MouseCursor::Text), true, false),
    );
    let restored = sample(&runtime, &logs);
    assert_eq!(
        [explicit, deferred, restored],
        [
            (MouseCursor::Text, 1, 1),
            (MouseCursor::NotAllowed, 0, 1),
            (MouseCursor::Text, 0, 1),
        ]
    );
}

// Upstream :1971.
#[test]
fn mouse_move_with_no_callback_side_effects_does_not_request_another_frame() {
    let root = Align::new(
        Alignment::CENTER,
        MouseRegion::new(SizedBox::new().width(100.).height(100.))
            .on_enter(|_| {})
            .on_hover(|_| {})
            .on_exit(|_| {}),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    move_mouse(&mut runtime, 400., 300.);
    frame(&mut runtime);
    assert!(!runtime.frame_requested(), "initial pointer is settled");
    move_mouse(&mut runtime, 410., 310.);
    assert!(!runtime.frame_requested(), "pointer move is visually inert");
}

#[test]
fn cursor_changes_repaint_the_shared_layer_but_not_its_nested_boundary() {
    use incular_widgets::{Column, RepaintBoundary};

    let logs: [Rc<Logs>; 3] = std::array::from_fn(|_| Rc::new(Logs::default()));
    let scene = |cursor| {
        let painter = |i: usize| {
            CustomPaint::from_painter(Size::new(10., 10.), CountingPainter(logs[i].clone()))
        };
        top_left(RepaintBoundary::new(Column::new([
            Widget::from(MouseRegion::new(painter(0)).cursor(cursor)),
            Widget::from(painter(1)),
            RepaintBoundary::new(painter(2)).into(),
        ])))
    };
    let counts = || std::array::from_fn::<_, 3, _>(|i| logs[i].paints.replace(0));
    let mut runtime = Runtime::new(scene(MouseCursor::NotAllowed)).unwrap();
    frame(&mut runtime);
    assert_eq!(counts(), [1, 1, 1]);

    update(&mut runtime, scene(MouseCursor::Text));
    assert_eq!(counts(), [1, 1, 0]);
    update(&mut runtime, scene(MouseCursor::Text));
    assert_eq!(counts(), [0, 0, 0]);
}

#[test]
fn editable_cursor_override_then_default_wins_over_a_hovered_ancestor() {
    use incular_text::TextEditingController;
    use incular_widgets::{EditableText, FocusNode, TextDirection, internal::Key};

    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let build = |override_cursor| {
        let field = EditableText::new(controller.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(150., 30.));
        let field = match override_cursor {
            Some(cursor) => field.mouse_cursor(cursor),
            None => field,
        };
        top_left(
            MouseRegion::new(Widget::from(field).with_key("raw editable"))
                .cursor(MouseCursor::NotAllowed),
        )
    };
    let mut runtime = Runtime::new(build(Some(MouseCursor::Click))).unwrap();
    frame(&mut runtime);
    let key = Key::from("raw editable");
    let element = runtime.tree().element_with_key(&key).unwrap();
    let bounds = runtime.tree().element_bounds(element).unwrap();
    connect_mouse(&mut runtime, bounds.origin + Offset::new(12., 10.));
    frame(&mut runtime);
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Click);

    update(&mut runtime, build(None));
    assert_eq!(runtime.tree().element_with_key(&key), Some(element));
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::Text);
    assert!(!focus.has_focus());

    update(&mut runtime, build(Some(MouseCursor::Defer)));
    assert_eq!(runtime.effective_mouse_cursor(), MouseCursor::NotAllowed);
}

#[test]
fn detached_mouse_region_can_replace_callbacks_and_opacity_before_mounting() {
    let log = PaintLog::default();
    let track = |action| {
        let log = log.clone();
        move |_| log.borrow_mut().push(action)
    };
    // No runtime, render arena or mouse-tracker owner exists yet.
    let detached = MouseRegion::new(SizedBox::square(20.))
        .on_enter(track("discarded enter"))
        .on_hover(track("discarded hover"))
        .on_exit(track("discarded exit"));
    let detached = detached
        .opaque(false)
        .on_enter(track("new enter"))
        .on_hover(track("new hover"))
        .on_exit(track("new exit"));
    assert!(log.take().is_empty());

    let bottom = MouseRegion::new(SizedBox::square(20.)).on_enter(track("lower enter"));
    let mut runtime =
        Runtime::new(Stack::new([top_left(bottom), top_left(detached)]).into()).unwrap();
    frame(&mut runtime);
    assert!(log.take().is_empty());
    connect_mouse(&mut runtime, Offset::new(40., 40.));
    move_mouse(&mut runtime, 5., 5.);
    let mut inside = log.take();
    inside.sort_unstable();
    assert_eq!(inside, ["lower enter", "new enter", "new hover"]);
    move_mouse(&mut runtime, 40., 40.);
    assert_eq!(log.take(), ["new exit"]);
}

#[test]
fn mouse_region_preserves_a_childs_independent_repaint_boundary() {
    use incular_core::Color;
    use incular_widgets::{ColoredBox, RepaintBoundary};
    let scene = |boundary| {
        let child = Widget::from(ColoredBox::new(Color::BLACK, SizedBox::square(20.)));
        let child = if boundary {
            Widget::from(RepaintBoundary::new(child))
        } else {
            child
        };
        top_left(
            Widget::from(MouseRegion::new(child.with_key("child")).on_enter(|_| {}))
                .with_key("region"),
        )
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    frame(&mut runtime);
    let child_layer = |runtime: &Runtime| {
        let tree = runtime.tree();
        tree.render_compositing_layer(tree.element_with_key(&"child".into()).unwrap())
    };
    let region = runtime.tree().element_with_key(&"region".into()).unwrap();
    let region_render = runtime.tree().render_id(region).unwrap();
    assert_eq!(runtime.tree().render_compositing_layer(region), None);
    assert!(child_layer(&runtime).is_some());
    update(&mut runtime, scene(false));
    assert!(child_layer(&runtime).is_none());
    assert_eq!(runtime.tree().render_id(region), Some(region_render));
    assert_eq!(runtime.tree().render_compositing_layer(region), None);
}

#[test]
fn changing_a_scaled_empty_regions_hover_callback_never_creates_a_layer_it_owns() {
    use incular_widgets::Transform;
    let scene = |with_callback| {
        let region = MouseRegion::without_child().opaque(false);
        let region = if with_callback {
            region.on_hover(|_| {})
        } else {
            region
        };
        Widget::from(Transform::scale(
            2.,
            Widget::from(region).with_key("scaled region"),
        ))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    connect_mouse(&mut runtime, Offset::new(400., 300.));
    frame(&mut runtime);
    let region_layer = |runtime: &Runtime| {
        let tree = runtime.tree();
        tree.render_compositing_layer(tree.element_with_key(&"scaled region".into()).unwrap())
    };
    assert_eq!(region_layer(&runtime), None);
    let before = runtime.tree().compositor_debug_tree();
    // Incular retains three logical transforms; unlike a Flutter
    // TransformLayer count, this includes coordinate-space nodes.
    assert_eq!(before.matches("Transform(local=").count(), 3);
    update(&mut runtime, scene(true));
    assert_eq!(region_layer(&runtime), None);
    assert_eq!(runtime.tree().compositor_debug_tree(), before);
}

#[test]
fn default_mouse_region_reports_unlaid_out_geometry_and_no_callbacks() {
    assert_eq!(
        MouseRegion::without_child()
            .render_diagnostics()
            .properties(),
        [
            "parentData: MISSING",
            "constraints: MISSING",
            "size: MISSING",
            "behavior: opaque",
            "listeners: <none>",
        ],
    );
}

#[test]
fn region_diagnostics_report_real_handler_flags_cursor_and_geometry() {
    use incular_widgets::Padding;
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = |label| {
        let seen = seen.clone();
        move |_| seen.borrow_mut().push(label)
    };
    let region = MouseRegion::new(SizedBox::expand())
        .on_exit(record("exit"))
        .on_enter(record("enter"))
        .on_hover(record("hover"))
        .cursor(MouseCursor::Click);
    assert_eq!(
        region.render_diagnostics().properties(),
        [
            "parentData: MISSING",
            "constraints: MISSING",
            "size: MISSING",
            "behavior: opaque",
            "listeners: enter, hover, exit",
            "cursor: SystemMouseCursor(click)",
        ],
    );

    let root = Padding::all(
        5.,
        Widget::from(region.clone()).with_key("diagnosed region"),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let element = tree.element_with_key(&"diagnosed region".into()).unwrap();
    let diagnostics = tree.mouse_region_diagnostics(element).unwrap();
    assert_eq!(diagnostics.parent_offset, Some(Offset::new(5., 5.)));
    assert_eq!(diagnostics.size, Some(Size::new(790., 590.)));
    assert_eq!(
        diagnostics.constraints,
        Some(Constraints::tight(Size::new(790., 590.)))
    );
    assert_eq!(diagnostics.listeners, ["enter", "hover", "exit"]);
    assert_eq!(diagnostics.cursor, MouseCursor::Click);
    connect_mouse(&mut runtime, Offset::new(20., 20.));
    move_mouse(&mut runtime, 21., 21.);
    move_mouse(&mut runtime, 2., 2.);
    assert_eq!(*seen.borrow(), ["enter", "hover", "exit"]);

    // A live pointer is still over the render object when it retires. The
    // old identity must not report diagnostics or receive a late exit.
    move_mouse(&mut runtime, 20., 20.);
    seen.borrow_mut().clear();
    update(&mut runtime, Padding::all(5., SizedBox::shrink()).into());
    assert!(runtime.tree().mouse_region_diagnostics(element).is_none());
    move_mouse(&mut runtime, 21., 21.);
    assert!(seen.borrow().is_empty());

    update(
        &mut runtime,
        Padding::all(5., Widget::from(region).with_key("diagnosed region")).into(),
    );
    let remounted = runtime
        .tree()
        .element_with_key(&"diagnosed region".into())
        .unwrap();
    assert_ne!(remounted, element);
    assert!(runtime.tree().mouse_region_diagnostics(remounted).is_some());
    assert_eq!(*seen.borrow(), ["enter"]);
}

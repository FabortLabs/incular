//! Flow paint scheduling, input order, opacity and degenerate geometry.
use incular_animation::AnimationController;
use incular_config::Constraints;
use incular_core::{Color, FlutterError, Offset, PointerPhase, Size, Transform};
use incular_gestures::PointerEvent;
use incular_rendering::{LayerKind, PaintCommand};
use incular_widgets::{
    Flow, FlowDelegate, FlowPaintingContext, GestureDetector, Placeholder, Widget,
    internal::WidgetTree,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Layout {
    shift: Rc<Cell<f32>>,
    order: Vec<usize>,
    spacing: f32,
    alpha: f32,
}
impl FlowDelegate for Layout {
    fn get_constraints_for_child(&self, _: usize, constraints: Constraints) -> Constraints {
        constraints.loosen()
    }
    fn paint_children(&self, ctx: &mut FlowPaintingContext<'_>) {
        let mut y = self.shift.get();
        for &id in &self.order {
            ctx.paint_child(id, Transform::translation(Offset::new(0., y)), self.alpha);
            y += self.spacing * ctx.get_child_size(id).unwrap().height;
        }
    }
    fn should_repaint(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.shift, &old.shift) || self.order != old.order || self.alpha != old.alpha
    }
}

fn layout(tree: &mut WidgetTree, size: Size) {
    tree.layout(Constraints::tight(size)).unwrap();
    let _ = tree.paint();
}
fn clickable(index: usize, log: Rc<RefCell<Vec<usize>>>) -> Widget {
    let color = if index == 0 {
        Color::WHITE
    } else {
        Color::BLACK
    };
    GestureDetector::new(Widget::box_(Size::new(100., 100.), color))
        .on_tap(move || log.borrow_mut().push(index))
        .into()
}
fn tap(tree: &mut WidgetTree, point: Offset, start: Instant, number: u64) {
    for (phase, delay) in [(PointerPhase::Down, 0), (PointerPhase::Up, 8)] {
        tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            position: point,
            phase,
            time: start + Duration::from_millis(number * 40 + delay),
        });
    }
}

fn flow(shift: Rc<Cell<f32>>, order: Vec<usize>, spacing: f32, children: Vec<Widget>) -> Widget {
    Flow::new(
        Layout {
            shift,
            order,
            spacing,
            alpha: 1.,
        },
        children,
    )
    .into()
}

#[test]
fn flow_repaint_moves_overlap_hit_without_replacing_the_delegate() {
    struct OffsetFlow(AnimationController);
    impl FlowDelegate for OffsetFlow {
        fn get_constraints_for_child(&self, _: usize, constraints: Constraints) -> Constraints {
            constraints.loosen()
        }
        fn paint_children(&self, ctx: &mut FlowPaintingContext<'_>) {
            let mut y = self.0.value();
            for index in 0..ctx.child_count() {
                ctx.paint_child(index, Transform::translation(Offset::new(0., y)), 1.);
                y += 0.75 * ctx.get_child_size(index).unwrap().height;
            }
        }
        fn should_repaint(&self, old: &Self) -> bool {
            self.0 == old.0
        }
    }
    let hits = Rc::new(RefCell::new(Vec::new()));
    let shift = AnimationController::unbounded();
    let children = (0..7)
        .map(|i| clickable(i, hits.clone()))
        .collect::<Vec<_>>();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Flow::new(OffsetFlow(shift.clone()), children.clone())
                .repaint(shift.clone())
                .into(),
        )
        .unwrap();
    let viewport = Size::new(800., 600.);
    layout(&mut tree, viewport);
    let clock = Instant::now();
    for (step, y) in [50., 125., 200., 90.].into_iter().enumerate() {
        tap(&mut tree, Offset::new(20., y), clock, step as u64);
    }
    assert_eq!(hits.take(), [0, 1, 2, 1]);

    let before = tree.diagnostics();
    shift.set_value(50.);
    layout(&mut tree, viewport);
    let after = tree.diagnostics();
    assert_eq!(after.rebuilds, before.rebuilds, "no builder called");
    assert_eq!(after.layouts, before.layouts, "no render boxes measured");
    tap(&mut tree, Offset::new(20., 90.), clock, 5);
    let same_delegate = hits.take();
    tree.update(
        root,
        flow(Rc::new(Cell::new(50.)), (0..7).collect(), 0.75, children),
    )
    .unwrap();
    layout(&mut tree, viewport);
    tap(&mut tree, Offset::new(20., 90.), clock, 6);
    assert_eq!(hits.take(), [0], "explicit new delegate control");
    assert_eq!(
        same_delegate,
        [0],
        "pinned delegate's repaint Listenable does not need replacement"
    );
}

#[test]
fn duplicate_child_paint_reports_once_and_keeps_the_previous_scene_until_recovery() {
    let mut tree = WidgetTree::new();
    let white = Widget::box_(Size::new(100., 100.), Color::WHITE);
    let black = Widget::box_(Size::new(100., 100.), Color::BLACK);
    let descriptor = |order: Vec<usize>| {
        Flow::new(
            Layout {
                shift: Rc::new(Cell::new(0.)),
                order,
                spacing: 0.,
                alpha: 1.,
            },
            [white.clone(), black.clone()],
        )
        .into()
    };
    let root = tree.mount(descriptor(vec![0, 1])).unwrap();
    let dimension = Constraints::tight(Size::new(800., 600.));
    tree.layout(dimension).unwrap();
    let previous = tree.try_paint().unwrap();
    tree.update(root, descriptor(vec![0, 1, 0])).unwrap();
    tree.layout(dimension).unwrap();
    let reports = Rc::new(RefCell::new(Vec::new()));
    let rejected = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.flutter_error().unwrap().to_string())
            }
        },
        || tree.try_paint().unwrap(),
    );
    let errors = reports.borrow();
    let [error] = errors.as_slice() else {
        panic!("reports: {errors:?}")
    };
    assert!(error.starts_with("Cannot call paintChild twice for the same child."));
    assert!(error.contains("Layout attempted to paint child 0 multiple times."));
    assert_eq!(
        previous.expanded().commands(),
        rejected.expanded().commands(),
        "no partial paint replaces the good scene"
    );

    tree.update(root, descriptor(vec![1, 0])).unwrap();
    tree.layout(dimension).unwrap();
    let corrected = tree.try_paint().unwrap();
    let ink: Vec<_> = corrected
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. } => {
                Some(*color)
            }
            _ => None,
        })
        .collect();
    assert_eq!(ink, [Color::BLACK, Color::WHITE]);
    tree.verify_invariants().unwrap();
}

#[test]
fn flow_child_is_painted_with_requested_twenty_percent_opacity() {
    let mut tree = WidgetTree::new();
    let descriptor = Layout {
        shift: Rc::new(Cell::new(12.)),
        order: vec![0],
        spacing: 0.,
        alpha: 0.2,
    };
    tree.mount(
        Flow::new(
            descriptor,
            [Widget::box_(Size::new(100., 100.), Color::WHITE)],
        )
        .into(),
    )
    .unwrap();
    layout(&mut tree, Size::new(800., 600.));
    let picture = tree.paint();
    let alphas: Vec<_> = picture
        .expanded()
        .commands()
        .iter()
        .filter_map(|c| match c {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect();
    assert_eq!(alphas, [0.2]);
    let layers = tree.compositor_layers();
    let target = Transform::translation(Offset::new(0., 12.));
    let mut pending = vec![(layers.root().unwrap(), false)];
    let mut retained_opacity = Vec::new();
    while let Some((id, below_delegate_transform)) = pending.pop() {
        let (kind, children) = layers.layer(id).unwrap();
        let below_delegate_transform = below_delegate_transform
            || matches!(kind, LayerKind::Transform { transform, .. } if *transform == target);
        if let LayerKind::Opacity { alpha } = kind {
            retained_opacity.push((*alpha, below_delegate_transform));
        }
        pending.extend(
            children
                .iter()
                .map(|&child| (child, below_delegate_transform)),
        );
    }
    assert_eq!(retained_opacity, [(51. / 255., true)]);
}

#[test]
fn flow_zero_area_lays_out_and_paints_its_placeholder() {
    let mut tree = WidgetTree::new();
    let descriptor = Layout {
        shift: Rc::new(Cell::new(0.)),
        order: vec![0],
        spacing: 0.,
        alpha: 0.2,
    };
    let root = tree
        .mount(Flow::new(descriptor, [Placeholder::new()]).into())
        .unwrap();
    layout(&mut tree, Size::ZERO);
    assert_eq!(tree.element_bounds(root).unwrap().size, Size::ZERO);
}

#[test]
fn overlap_dispatches_to_the_last_child_in_delegate_paint_order() {
    let mut seen = Vec::new();
    for order in [vec![0, 1], vec![1, 0]] {
        let colors: Vec<_> = order
            .iter()
            .map(|index| {
                if *index == 0 {
                    Color::WHITE
                } else {
                    Color::BLACK
                }
            })
            .collect();
        let hits = Rc::new(RefCell::new(Vec::new()));
        let mut tree = WidgetTree::new();
        tree.mount(flow(
            Rc::new(Cell::new(0.)),
            order,
            0.,
            (0..2).map(|i| clickable(i, hits.clone())).collect(),
        ))
        .unwrap();
        layout(&mut tree, Size::new(800., 600.));
        let actual = tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, colors);
        tap(&mut tree, Offset::new(20., 20.), Instant::now(), 1);
        seen.push(hits.take());
    }
    assert_eq!(seen, [vec![1], vec![0]]);
}

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Weak},
};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{DisplayList, LayerImageScene, PaintCommand};
use incular_widgets::{
    Center, CustomPaint, CustomPainter, MediaQuery, SizedBox, SnapshotController, SnapshotPainter,
    SnapshotPainterHandle, SnapshotWidget, Widget, internal::WidgetTree,
};

type RasterLog = Vec<((u32, u32), f64, Weak<LayerImageScene>)>;

#[derive(Default)]
struct Observations {
    live: Cell<usize>,
    snapshots: RefCell<RasterLog>,
    comparisons: Cell<usize>,
}

struct TestPainter {
    log: Rc<Observations>,
    paint_child: bool,
    repaint: bool,
}

impl SnapshotPainter for TestPainter {
    fn paint(&self, _: Size, child: &mut dyn FnMut() -> DisplayList) -> DisplayList {
        self.log.live.set(self.log.live.get() + 1);
        if self.paint_child {
            child()
        } else {
            DisplayList::new()
        }
    }

    fn paint_snapshot(&self, _: Size, image: &Arc<LayerImageScene>) -> DisplayList {
        self.log.snapshots.borrow_mut().push((
            image.physical_size(),
            image.pixel_ratio(),
            Arc::downgrade(image),
        ));
        DisplayList::new()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        self.log.comparisons.set(self.log.comparisons.get() + 1);
        self.repaint
    }
}

struct OtherPainter(Rc<Cell<usize>>);
impl SnapshotPainter for OtherPainter {
    fn paint(&self, _: Size, child: &mut dyn FnMut() -> DisplayList) -> DisplayList {
        self.0.set(self.0.get() + 1);
        child()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn new_painter(log: &Rc<Observations>, paint_child: bool) -> SnapshotPainterHandle {
    SnapshotPainterHandle::new(TestPainter {
        log: log.clone(),
        paint_child,
        repaint: false,
    })
}

fn scene(
    dpr: f64,
    ctrl: &SnapshotController,
    painter: &SnapshotPainterHandle,
    child: Widget,
) -> Widget {
    MediaQuery::new(
        RuntimeEnvironment {
            scale_factor: dpr,
            ..Default::default()
        },
        Center::new(SnapshotWidget::with_controller(ctrl.clone(), child).painter(painter.clone())),
    )
    .into()
}

fn frame(tree: &mut WidgetTree) -> DisplayList {
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.try_paint().unwrap()
}

#[test]
fn a_disabled_snapshot_painter_does_not_repaint_on_a_dpr_change() {
    let log = Rc::new(Observations::default());
    let painter = new_painter(&log, true);
    let controller = SnapshotController::new();
    let child = Widget::from(SizedBox::square(100.));
    let make = |ratio| scene(ratio, &controller, &painter, child.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(1.)).unwrap();
    frame(&mut tree);
    assert_eq!(log.live.get(), 1);

    tree.update(root, make(2.)).unwrap();
    frame(&mut tree);
    assert_eq!(log.live.get(), 1);
    assert!(log.snapshots.borrow().is_empty());
}

#[test]
fn dpr_regenerates_the_image_but_a_painter_notification_reuses_it() {
    let log = Rc::new(Observations::default());
    let painter = new_painter(&log, false);
    let controller = SnapshotController::with_allow_snapshotting(true);
    let child = Widget::from(SizedBox::square(100.));
    let make = |ratio| scene(ratio, &controller, &painter, child.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(1.)).unwrap();
    frame(&mut tree);
    assert_eq!(log.snapshots.borrow().len(), 1);
    assert_eq!(log.snapshots.borrow()[0].0, (100, 100));
    assert!(log.snapshots.borrow()[0].2.upgrade().is_some());

    tree.update(root, make(2.)).unwrap();
    frame(&mut tree);
    assert_eq!(log.snapshots.borrow().len(), 2);
    assert!(log.snapshots.borrow()[0].2.upgrade().is_none());
    assert_eq!(log.snapshots.borrow()[1].0, (200, 200));
    assert_eq!(log.snapshots.borrow()[1].1, 2.0);

    painter.notify_listeners();
    frame(&mut tree);
    let images = log.snapshots.borrow();
    assert_eq!(images.len(), 3);
    assert!(images[1].2.ptr_eq(&images[2].2));
    assert_eq!(log.live.get(), 0);
}

#[test]
fn same_type_replacement_can_skip_paint_and_different_type_does_not_downcast() {
    let controller = SnapshotController::new();
    let a = Rc::new(Observations::default());
    let b = Rc::new(Observations::default());
    let c = Rc::new(Cell::new(0));
    let first = new_painter(&a, true);
    let second = new_painter(&b, true);
    let third = SnapshotPainterHandle::new(OtherPainter(c.clone()));
    let child = Widget::from(SizedBox::square(100.));
    let make = |painter| scene(1., &controller, painter, child.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(&first)).unwrap();
    frame(&mut tree);
    assert_eq!(a.live.get(), 1);

    tree.update(root, make(&second)).unwrap();
    frame(&mut tree);
    assert_eq!(b.comparisons.get(), 1);
    assert_eq!(b.live.get(), 0);
    first.notify_listeners();
    frame(&mut tree);
    assert_eq!(
        b.live.get(),
        0,
        "the previous handle no longer observes this widget"
    );
    second.notify_listeners();
    frame(&mut tree);
    assert_eq!(b.live.get(), 1);

    tree.update(root, make(&third)).unwrap();
    frame(&mut tree);
    assert_eq!(c.get(), 1);

    controller.set_allow_snapshotting(true);
    let tiny = Widget::from(SizedBox::shrink());
    tree.update(root, scene(1., &controller, &second, tiny.clone()))
        .unwrap();
    frame(&mut tree);
    tree.update(root, scene(1., &controller, &third, tiny))
        .unwrap();
    frame(&mut tree);
    assert_eq!(c.get(), 1, "an empty snapshot does not invoke its delegate");
}

struct ChildPaint(Rc<Cell<usize>>);
impl CustomPainter for ChildPaint {
    fn paint(&self, _: Size) -> DisplayList {
        self.0.set(self.0.get() + 1);
        DisplayList::new()
    }
    fn should_repaint(&self, _: &Self) -> bool {
        true
    }
}

#[test]
fn a_live_snapshot_painter_can_omit_or_record_the_real_child() {
    let controller = SnapshotController::new();
    let log = Rc::new(Observations::default());
    let calls = Rc::new(Cell::new(0));
    let child: Widget = SizedBox::square(100.)
        .child(CustomPaint::from_painter_filling(ChildPaint(calls.clone())))
        .into();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(scene(
            1.,
            &controller,
            &new_painter(&log, false),
            child.clone(),
        ))
        .unwrap();
    assert!(
        frame(&mut tree)
            .expanded()
            .commands()
            .iter()
            .all(|command| matches!(
                command,
                PaintCommand::PushTransform { .. } | PaintCommand::PopTransform
            ))
    );
    assert_eq!(calls.get(), 0);

    // Turning on snapshotting invokes the real child before presenting
    // the raster, even if the custom image painter leaves it invisible.
    controller.set_allow_snapshotting(true);
    frame(&mut tree);
    assert_eq!(calls.get(), 1);
    assert_eq!(log.snapshots.borrow().len(), 1);
    controller.set_allow_snapshotting(false);
    tree.update(
        root,
        scene(
            1.,
            &controller,
            &SnapshotPainterHandle::new(OtherPainter(Rc::new(Cell::new(0)))),
            Widget::box_(Size::new(100., 100.), Color::WHITE),
        ),
    )
    .unwrap();
    let live = frame(&mut tree);
    assert!(
        live.expanded()
            .commands()
            .iter()
            .any(|command| matches!(command,
                PaintCommand::Rect { color, .. } if *color == Color::WHITE
            ))
    );
}

#[cfg(debug_assertions)]
#[test]
fn a_snapshot_painter_reports_its_typed_creation_and_disposal_once() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    let events = Rc::new(RefCell::new(Vec::new()));
    let _observe = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "TestPainter" {
                events.borrow_mut().push(event);
            }
        }
    });
    let painter = new_painter(&Rc::new(Observations::default()), true);
    let alias = painter.clone();
    assert_eq!(events.borrow().len(), 1);
    alias.dispose();
    drop((painter, alias));
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
}

#[test]
fn replacing_an_enabled_controller_keeps_the_image_until_the_new_owner_clears() {
    let log = Rc::new(Observations::default());
    let painter = new_painter(&log, false);
    let first = SnapshotController::with_allow_snapshotting(true);
    let second = SnapshotController::with_allow_snapshotting(true);
    let child = Widget::from(SizedBox::square(100.));
    let make = |controller| scene(1., controller, &painter, child.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(&first)).unwrap();
    frame(&mut tree);
    let original = log.snapshots.borrow()[0].2.clone();

    tree.update(root, make(&second)).unwrap();
    frame(&mut tree);
    first.clear();
    frame(&mut tree);
    assert_eq!(log.snapshots.borrow().len(), 1);
    assert!(original.upgrade().is_some());

    second.clear();
    frame(&mut tree);
    assert_eq!(log.snapshots.borrow().len(), 2);
    assert!(original.upgrade().is_none());
}

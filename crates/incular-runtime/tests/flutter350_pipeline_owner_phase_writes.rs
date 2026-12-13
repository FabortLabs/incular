//! Native counterpart to guarded parent writes during a child pipeline phase.
//! App state remains writable while retained render objects are not exposed
//! to a second view's layout or paint callbacks.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_platform::WindowOptions;
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Application, Signal};
use incular_widgets::{
    CustomPaint, CustomPainter, CustomSingleChildLayout, SingleChildLayoutDelegate, Widget,
};

const BEFORE: Color = Color::rgba(41, 88, 133, 255);
const AFTER: Color = Color::rgba(149, 66, 27, 255);
const CHILD: Color = Color::rgba(16, 175, 70, 255);

#[derive(Clone, Copy, Debug)]
enum Phase {
    Layout,
    Paint,
}

#[derive(Clone)]
struct Write {
    value: Signal<Color>,
    did_write: Rc<Cell<u32>>,
}

impl Write {
    fn run(&self) {
        self.did_write.set(self.did_write.get() + 1);
        assert!(self.value.set(AFTER));
        assert!(!self.value.set(AFTER));
    }
}

struct LayoutWrite(Option<Write>);

impl SingleChildLayoutDelegate for LayoutWrite {
    fn get_size(&self, constraints: Constraints) -> Size {
        constraints.biggest()
    }

    fn get_constraints_for_child(&self, constraints: Constraints) -> Constraints {
        if let Some(write) = &self.0 {
            write.run();
        }
        constraints
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }
}

struct PaintWrite(Option<Write>);

impl CustomPainter for PaintWrite {
    fn paint(&self, size: Size) -> DisplayList {
        if let Some(write) = &self.0 {
            write.run();
        }
        let mut result = DisplayList::new();
        result.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: CHILD,
        });
        result
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn contains(list: &DisplayList, wanted: Color) -> bool {
    list.expanded().commands().iter().any(|command| {
        matches!(
            command,
            PaintCommand::Rect { color, .. } if *color == wanted
        )
    })
}

fn observe(phase: Phase) {
    let value = Signal::new(BEFORE);
    let builds = Rc::new(Cell::new(0));
    let mut app = Application::new({
        let builds = builds.clone();
        let value = value.clone();
        move |_| {
            builds.set(builds.get() + 1);
            Widget::box_(Size::new(42., 26.), value.get())
        }
    })
    .unwrap();
    let main = app.primary_window();
    let bounds = Constraints::tight(Size::new(42., 26.));
    let now = Instant::now();
    let initial = app
        .run_window_frame_at(main, bounds, now)
        .unwrap()
        .unwrap()
        .0;
    assert!(contains(&initial, BEFORE));
    assert_eq!(builds.get(), 1);
    assert!(!app.frame_requested(main));

    let did_write = Rc::new(Cell::new(0));
    let write = Write {
        value,
        did_write: did_write.clone(),
    };
    let child = app
        .open_window(
            WindowOptions::default(),
            CustomSingleChildLayout::new(
                LayoutWrite(matches!(phase, Phase::Layout).then(|| write.clone())),
                CustomPaint::from_painter(
                    Size::new(42., 26.),
                    PaintWrite(matches!(phase, Phase::Paint).then_some(write)),
                ),
            )
            .into(),
        )
        .unwrap()
        .id();
    assert_eq!(did_write.get(), 0);

    let other = app
        .run_window_frame_at(child, bounds, now)
        .unwrap()
        .unwrap()
        .0;
    assert!(contains(&other, CHILD));
    assert!(!contains(&other, AFTER));
    assert_eq!(did_write.get(), 1);
    assert_eq!(
        builds.get(),
        1,
        "the second pipeline must not re-enter the first"
    );
    assert!(
        app.frame_requested(main),
        "the subscribed view must still wake"
    );

    let next = app
        .run_window_frame_at(main, bounds, now)
        .unwrap()
        .unwrap()
        .0;
    assert!(contains(&next, AFTER));
    assert!(!contains(&next, BEFORE));
    assert_eq!(builds.get(), 2);
    assert!(!app.frame_requested(main));
    assert!(!app.frame_requested(child));
    // App hosts may explicitly submit an idle frame; it must not rebuild
    // either view or turn the duplicate write into fresh demand.
    let _ = app.run_window_frame_at(main, bounds, now).unwrap();
    assert_eq!(builds.get(), 2);
    assert!(!app.frame_requested(main));
    assert!(!app.frame_requested(child));
}

#[test]
fn a_layout_state_write_wakes_the_other_view_without_reentrant_layout() {
    observe(Phase::Layout);
}

#[test]
fn a_paint_state_write_wakes_the_other_view_without_reentrant_paint() {
    observe(Phase::Paint);
}

#[test]
fn a_semantics_builder_cannot_dirty_another_views_label_during_collection() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use incular_accessibility::MobileAccessibilityProjection;
    use incular_widgets::{CustomPainterSemantics, Semantics, SemanticsBuilder};

    struct PublishChild {
        parent_label: Signal<&'static str>,
        calls: Rc<Cell<usize>>,
        rejected: Rc<Cell<bool>>,
        painted: Rc<Cell<bool>>,
    }

    impl CustomPainter for PublishChild {
        fn paint(&self, _: Size) -> DisplayList {
            self.painted.set(true);
            DisplayList::new()
        }

        fn should_repaint(&self, _: &Self) -> bool {
            false
        }

        fn semantics_builder(&self) -> Option<SemanticsBuilder> {
            let parent_label = self.parent_label.clone();
            let calls = self.calls.clone();
            let rejected = self.rejected.clone();
            let painted = self.painted.clone();
            Some(Rc::new(move |size| {
                calls.set(calls.get() + 1);
                // Incular materializes painter semantic regions in layout,
                // before paint, rather than permitting a render mutation
                // from a native semantics publication callback.
                assert!(!painted.get());
                let error = catch_unwind(AssertUnwindSafe(|| parent_label.set("parent after")))
                    .expect_err("a signal write must be rejected before mutation");
                let reason = error
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| error.downcast_ref::<&str>().copied());
                assert_eq!(
                    reason,
                    Some("reactive mutation during a pure build or memo evaluation")
                );
                rejected.set(true);
                vec![
                    CustomPainterSemantics::new(
                        Rect::from_origin_size(Offset::ZERO, size),
                        Semantics::builder().label("child only").build(),
                    )
                    .key(1_u64),
                ]
            }))
        }
    }

    let parent_label = Signal::new("parent before");
    let builds = Rc::new(Cell::new(0));
    let mut app = Application::new({
        let parent_label = parent_label.clone();
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            Semantics::new(Widget::box_(Size::new(42., 26.), BEFORE))
                .label(parent_label.get())
                .container(true)
                .into()
        }
    })
    .unwrap();
    let main = app.primary_window();
    let bounds = Constraints::tight(Size::new(42., 26.));
    let stamp = Instant::now();
    let mut parent_projection = MobileAccessibilityProjection::new();
    app.set_semantics_enabled(main, true);
    app.run_window_frame_at(main, bounds, stamp).unwrap();
    let published = app
        .sync_semantics_projection(main, &mut parent_projection)
        .unwrap();
    let parent_id = published
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("parent before"))
        .expect("main view initial label")
        .native_id;
    assert_eq!(builds.get(), 1);

    let calls = Rc::new(Cell::new(0));
    let rejected = Rc::new(Cell::new(false));
    let painted = Rc::new(Cell::new(false));
    let child = app
        .open_window(
            WindowOptions::default(),
            CustomPaint::from_painter(
                Size::new(42., 26.),
                PublishChild {
                    parent_label: parent_label.clone(),
                    calls: calls.clone(),
                    rejected: rejected.clone(),
                    painted: painted.clone(),
                },
            )
            .into(),
        )
        .unwrap()
        .id();
    app.set_semantics_enabled(child, true);
    let mut child_projection = MobileAccessibilityProjection::new();
    assert_eq!(calls.get(), 0);
    app.run_window_frame_at(child, bounds, stamp).unwrap();
    assert_eq!(calls.get(), 1);
    assert!(rejected.get());
    assert!(painted.get());
    assert_eq!(parent_label.get(), "parent before");
    assert_eq!(builds.get(), 1);
    let child_update = app
        .sync_semantics_projection(child, &mut child_projection)
        .unwrap();
    assert!(
        child_update
            .nodes
            .iter()
            .any(|node| node.semantic.label.as_deref() == Some("child only"))
    );
    assert!(
        child_update
            .nodes
            .iter()
            .all(|node| node.semantic.label.as_deref() != Some("parent after"))
    );
    assert!(
        app.sync_semantics_projection(main, &mut parent_projection)
            .is_none()
    );
    assert!(!app.frame_requested(main));

    assert!(parent_label.set("parent after"));
    assert!(app.frame_requested(main));
    app.run_window_frame_at(main, bounds, stamp).unwrap();
    assert_eq!(builds.get(), 2);
    assert_eq!(calls.get(), 1);
    let update = app
        .sync_semantics_projection(main, &mut parent_projection)
        .unwrap();
    assert_eq!(update.nodes.len(), 1);
    assert_eq!(update.nodes[0].native_id, parent_id);
    assert_eq!(
        update.nodes[0].semantic.label.as_deref(),
        Some("parent after")
    );
    assert!(
        app.sync_semantics_projection(child, &mut child_projection)
            .is_none()
    );
}

#[test]
fn a_semantics_publication_callback_queues_the_other_views_update_without_reentry() {
    use incular_accessibility::MobileAccessibilityProjection;
    use incular_runtime::Runtime;
    use incular_widgets::{Semantics, SizedBox};

    let label = Signal::new("parent before");
    let builds = Rc::new(Cell::new(0));
    let mut parent = Application::new({
        let label = label.clone();
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            Semantics::new(SizedBox::expand()).label(label.get()).into()
        }
    })
    .unwrap();
    let main = parent.primary_window();
    parent.set_semantics_enabled(main, true);
    let bounds = Constraints::tight(Size::new(42., 26.));
    let stamp = Instant::now();
    let mut main_projection = MobileAccessibilityProjection::new();
    parent
        .run_window_frame_at(main, bounds, stamp)
        .unwrap()
        .unwrap();
    let prior = parent
        .sync_semantics_projection(main, &mut main_projection)
        .unwrap();
    let [node] = prior.nodes.as_slice() else {
        panic!("one mounted parent label")
    };
    let parent_id = node.native_id;
    assert_eq!(node.semantic.label.as_deref(), Some("parent before"));

    let mut child = Runtime::new(
        Semantics::new(SizedBox::expand())
            .label("child label")
            .into(),
    )
    .unwrap();
    let calls = Rc::new(Cell::new(0));
    child.set_semantics_update_handler({
        let calls = calls.clone();
        move |update| {
            calls.set(calls.get() + 1);
            assert!(
                update
                    .nodes
                    .iter()
                    .any(|node| node.semantic.label.as_deref() == Some("child label"))
            );
            assert!(label.set("parent after"));
        }
    });
    let _lease = child.ensure_semantics_publication().unwrap();
    assert_eq!(calls.get(), 0);
    child.run_frame_at(bounds, stamp).unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(builds.get(), 1);
    assert!(
        parent
            .sync_semantics_projection(main, &mut main_projection)
            .is_none()
    );
    assert!(parent.frame_requested(main));
    assert!(!child.send_semantics_update());

    parent
        .run_window_frame_at(main, bounds, stamp)
        .unwrap()
        .unwrap();
    assert_eq!(builds.get(), 2);
    let next = parent
        .sync_semantics_projection(main, &mut main_projection)
        .unwrap();
    let [node] = next.nodes.as_slice() else {
        panic!("publish only the parent label change")
    };
    assert_eq!(node.native_id, parent_id);
    assert_eq!(node.semantic.label.as_deref(), Some("parent after"));
    assert_eq!(calls.get(), 1);
}

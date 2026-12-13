//! Flutter Viewport restarts layout immediately when a sliver asks for a
//! scroll offset correction rather than returning its regular geometry.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Axis, Constraints, EdgeInsets};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_scroll::{ScrollController, SliverConstraints, SliverGeometry};
use incular_widgets::internal::{
    Key, RenderSliver, SliverChildId, SliverChildLayout, SliverChildPlacement, SliverLayout,
    SliverScrollDependency, WidgetTree,
};
use incular_widgets::{CustomScrollView, Sliver, SliverPadding, Widget};

#[derive(Clone)]
struct CorrectionSliver(Rc<RefCell<Vec<f32>>>);

impl Sliver for CorrectionSliver {
    fn build(&self, _: &ScrollController) -> Widget {
        Widget::box_(Size::new(800., 400.), Color::WHITE)
    }

    fn create_render_sliver(
        &self,
        _: &ScrollController,
        _: Axis,
        _: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(self.clone())
    }
}

impl RenderSliver for CorrectionSliver {
    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::ScrollOffset
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        self.0.borrow_mut().push(constraints.scroll_offset);
        if constraints.scroll_offset != 200. {
            return SliverLayout {
                geometry: SliverGeometry {
                    scroll_offset_correction: Some(200. - constraints.scroll_offset),
                    ..SliverGeometry::ZERO
                },
                children: Vec::new(),
                absorbed_overlap: 0.,
            };
        }
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, 1000.),
            children: vec![SliverChildLayout {
                id: SliverChildId(0),
                widget: Widget::box_(Size::new(800., 400.), Color::WHITE)
                    .with_key(Key::from("corrected")),
                semantic_index: None,
                offset: 0.,
                cross_offset: 0.,
                constraints: Constraints::tight(Size::new(800., 400.)),
                extent: 400.,
                placement: SliverChildPlacement::Flow,
            }],
            absorbed_overlap: 0.,
        }
    }
}

#[test]
fn viewport_applies_a_forward_correction_before_publishing_first_frame_geometry() {
    let controller = ScrollController::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let sliver = SliverPadding::new(EdgeInsets::ZERO, CorrectionSliver(log.clone()));
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(sliver)];
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new(slivers)
            .controller(controller.clone())
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(
        controller.offset(),
        200.,
        "attempted offsets {:?}",
        log.borrow()
    );
    assert_eq!(log.borrow().first(), Some(&0.));
    assert!(log.borrow().iter().skip(1).all(|offset| *offset == 200.));

    let child = tree
        .element_with_key(&Key::from("corrected"))
        .expect("present in the first layout");
    assert_eq!(
        tree.element_bounds(child).unwrap().origin,
        Offset::new(0., -200.)
    );

    // A negative correction must also settle in this same layout.
    log.borrow_mut().clear();
    assert!(controller.jump_to(350.));
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(controller.offset(), 200.);
    assert_eq!(log.borrow().first(), Some(&350.));
    assert!(log.borrow().iter().skip(1).all(|offset| *offset == 200.));
    assert_eq!(
        tree.element_bounds(child).unwrap().origin,
        Offset::new(0., -200.)
    );
}

#[derive(Clone)]
struct RepeatedCorrectionSliver {
    remaining: usize,
    emitted: Rc<std::cell::Cell<usize>>,
}

impl Sliver for RepeatedCorrectionSliver {
    fn build(&self, _: &ScrollController) -> Widget {
        incular_widgets::SizedBox::shrink().into()
    }

    fn create_render_sliver(
        &self,
        _: &ScrollController,
        _: Axis,
        _: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(self.clone())
    }
}

impl RenderSliver for RepeatedCorrectionSliver {
    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::ScrollOffset
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let geometry = if self.remaining == 0 {
            SliverGeometry::from_scroll_extent(constraints, 5.)
        } else {
            self.remaining -= 1;
            self.emitted.set(self.emitted.get() + 1);
            SliverGeometry {
                scroll_offset_correction: Some(1.),
                ..SliverGeometry::ZERO
            }
        };
        SliverLayout {
            geometry,
            children: Vec::new(),
            absorbed_overlap: 0.,
        }
    }
}

fn check_correction_budget(
    count: usize,
    per_child: usize,
) -> (Result<(), String>, usize, f32, f32, bool) {
    let controller = ScrollController::new();
    let emitted = Rc::new(std::cell::Cell::new(0));
    let slivers = (0..count).map(|_| -> Box<dyn Sliver> {
        Box::new(RepeatedCorrectionSliver {
            remaining: per_child,
            emitted: emitted.clone(),
        })
    });
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomScrollView::new(slivers)
            .controller(controller.clone())
            .into(),
    )
    .unwrap();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let result = tree.layout(constraints).map_err(|error| error.to_string());
    let at_layout = controller.offset();
    let pending = controller.has_pending_settle();
    if result.is_ok() {
        assert_eq!(controller.min_offset(), 0.);
        assert_eq!(controller.max_offset(), 0.);
        let start = Instant::now();
        for frame in 0..120 {
            let running = tree.pump_scroll_flings(start + Duration::from_millis(frame * 16), false);
            tree.layout(constraints).unwrap();
            if !running {
                break;
            }
        }
    }
    (
        result,
        emitted.get(),
        at_layout,
        controller.offset(),
        pending,
    )
}

#[test]
fn viewport_layout_retries_scale_with_top_level_sliver_count() {
    let (result, attempts, at_layout, settled, pending) = check_correction_budget(30, 5);
    assert_eq!(result, Ok(()));
    assert_eq!(attempts, 150, "all 30 slivers requested five corrections");
    assert_eq!(
        at_layout, 150.,
        "cold layout first publishes the corrected position"
    );
    assert!(
        pending,
        "idle position must recover against the measured short range"
    );
    assert_eq!(
        settled, 0.,
        "the actual frame clock settles against that range"
    );

    let (result, attempts, at_layout, settled, pending) = check_correction_budget(1, 15);
    assert!(
        result
            .unwrap_err()
            .contains("scroll offset correction did not converge")
    );
    assert_eq!(attempts, 10);
    assert_eq!(
        at_layout, 0.,
        "do not leave unvalidated corrections installed"
    );
    assert_eq!(settled, 0.);
    assert!(
        !pending,
        "a failed layout must not queue a recovery animation"
    );
}

#[test]
fn viewport_attempt_limit_includes_the_layout_that_accepts_the_offset() {
    let (last_allowed, attempts, _, _, _) = check_correction_budget(1, 9);
    assert_eq!(last_allowed, Ok(()));
    assert_eq!(attempts, 9);
    let (not_allowed, attempts, offset, _, _) = check_correction_budget(1, 10);
    assert!(
        not_allowed.is_err(),
        "an eleventh attempt would be required"
    );
    assert_eq!(attempts, 10);
    assert_eq!(offset, 0.);
}

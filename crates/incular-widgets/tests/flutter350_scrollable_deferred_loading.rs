use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_animation::Curve;
use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::Size;
use incular_scroll::{ScrollController, ScrollMetrics, ScrollPhysics};
use incular_widgets::{
    Builder, Directionality, ListView, Scrollable, SizedBox, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
thread_local! {
    static OVERRIDE_CALLS: Cell<usize> = const { Cell::new(0) };
}

fn low_cutoff(velocity: f32, metrics: ScrollMetrics, physical_longest_side: f32) -> bool {
    assert_eq!(metrics.device_pixel_ratio, 3.);
    assert_eq!(physical_longest_side, 2400.);
    OVERRIDE_CALLS.with(|count| count.set(count.get() + 1));
    velocity > 1.
}

fn always_defer(_: f32, _: ScrollMetrics, _: f32) -> bool {
    true
}

struct Trial {
    tree: WidgetTree,
    controller: ScrollController,
    trace: Rc<RefCell<Vec<(usize, bool)>>>,
    clock: Instant,
}

impl Trial {
    fn new(physics: ScrollPhysics) -> Self {
        let controller = ScrollController::new();
        let trace = Rc::new(RefCell::new(Vec::new()));
        // The Flutter fixture does not set itemCount and never returns
        // null. Exercise the matching optional, uncounted delegate.
        let list = ListView::builder_unbounded({
            let trace = trace.clone();
            move |index| {
                let trace = trace.clone();
                Some(Builder::new(move |context| {
                    let defer = Scrollable::recommend_deferred_loading_for_context(context);
                    trace.borrow_mut().push((index, defer));
                    Widget::from(SizedBox::new().height(50.)).with_key(Self::key(index, defer))
                }))
            }
        })
        .controller(controller.clone())
        .physics(physics);
        let mut tree = WidgetTree::new();
        tree.set_environment(RuntimeEnvironment {
            viewport: VIEW,
            scale_factor: 3.,
            ..Default::default()
        });
        tree.mount(Directionality::new(TextDirection::Ltr, list).into())
            .unwrap();
        let mut trial = Self {
            tree,
            controller,
            trace,
            clock: Instant::now(),
        };
        trial.frame(0);
        trial
    }

    fn key(index: usize, defer: bool) -> Key {
        Key::Value(2000 + index as u64 * 2 + u64::from(defer))
    }

    fn frame(&mut self, at: u64) -> bool {
        let time = self.clock + Duration::from_millis(at);
        let active = self.tree.pump_scroll_flings(time, false);
        self.tree.layout(Constraints::tight(VIEW)).unwrap();
        self.tree.update_compositor(time).unwrap();
        active
    }

    fn finish(&mut self, at: u64) {
        for millis in (at..=at + 6000).step_by(100) {
            if !self.frame(millis) {
                return;
            }
        }
        panic!("ballistic did not settle");
    }

    fn counts(&self) -> (usize, usize) {
        let trace = self.trace.borrow();
        let cheap = trace.iter().filter(|(_, cheap)| *cheap).count();
        (trace.len() - cheap, cheap)
    }

    fn has(&self, index: usize, cheap: bool) -> bool {
        self.tree
            .element_with_key(&Self::key(index, cheap))
            .is_some()
    }
}

#[test]
fn driven_fast_scroll_uses_cheap_content_then_returns_to_expensive_content_at_rest() {
    let mut trial = Trial::new(ScrollPhysics::CLAMPING);
    let initial = trial.counts();
    assert_eq!(initial, (17, 0));
    assert!(
        trial
            .controller
            .animate_to(5000., Duration::from_secs(2), Curve::Linear)
    );
    trial.frame(0);
    trial.frame(500);
    let underway = trial.counts();
    assert_eq!(trial.controller.offset(), 1250.);
    assert_eq!(underway, (17, 23));
    let cheap_before_settle = trial
        .trace
        .borrow()
        .iter()
        .skip(17)
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(
        cheap_before_settle,
        (19..42).map(|index| (index, true)).collect::<Vec<_>>(),
        "the extent index seeks directly to the first cache row"
    );
    trial.finish(600);
    let final_counts = trial.counts();
    assert_eq!(trial.controller.offset(), 5000.);
    assert_eq!(final_counts, (22, 93));
    let trace = trial.trace.borrow();
    assert_eq!(
        *trace,
        (0..17)
            .map(|index| (index, false))
            .chain((19..112).map(|index| (index, true)))
            .chain((112..117).map(|index| (index, false)))
            .collect::<Vec<_>>(),
        "no intervening rows outside the first driven cache are built"
    );
    assert!(trial.has(116, false));
}

#[test]
fn ballistic_can_use_default_and_custom_deferred_loading_heuristics() {
    let cases = [
        (ScrollPhysics::CLAMPING, false, false, (17, 0), (40, 21), 0),
        (
            ScrollPhysics::CLAMPING.with_deferred_loading_heuristic(low_cutoff),
            false,
            true,
            (17, 0),
            (17, 44),
            61,
        ),
        (
            ScrollPhysics::CLAMPING.with_deferred_loading_heuristic(always_defer),
            true,
            true,
            (0, 17),
            (0, 61),
            0,
        ),
    ];
    for (physics, starts_cheap, target_cheap, expected_start, expected_end, calls) in cases {
        OVERRIDE_CALLS.with(|calls| calls.set(0));
        let mut trial = Trial::new(physics);
        assert_eq!(trial.counts(), expected_start);
        assert!(trial.has(0, starts_cheap));
        assert!(!trial.has(52, target_cheap));
        trial.controller.request_ballistic(4000., physics);
        trial.finish(100);
        assert_eq!(trial.counts(), expected_end);
        assert!(!trial.has(0, starts_cheap));
        assert!(
            trial.has(52, target_cheap),
            "final offset: {}",
            trial.controller.offset()
        );
        assert_eq!(OVERRIDE_CALLS.with(Cell::get), calls);
    }
}

fn never_defer(_: f32, _: ScrollMetrics, _: f32) -> bool {
    false
}

#[test]
fn explicit_clamping_still_inherits_the_views_loading_recommendation() {
    use incular_widgets::{ScrollBehavior, ScrollConfiguration, SingleChildScrollView};

    let controller = ScrollController::new();
    let samples = Rc::new(RefCell::new(Vec::new()));
    let scene = |local: ScrollPhysics| {
        let samples = samples.clone();
        let scroll = SingleChildScrollView::new(Builder::new(move |context| {
            let deferred = Scrollable::recommend_deferred_loading_for_context(context);
            samples.borrow_mut().push(deferred);
            Widget::from(SizedBox::new().height(1200.))
        }))
        .controller(controller.clone())
        .physics(local);
        Widget::from(
            ScrollConfiguration::new(scroll)
                .behavior(ScrollBehavior::new().physics(
                    ScrollPhysics::BOUNCING.with_deferred_loading_heuristic(always_defer),
                )),
        )
    };
    let bounds = Constraints::tight(VIEW);
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(ScrollPhysics::CLAMPING)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(samples.borrow().last(), Some(&true));
    let lease = controller.attachment_id().unwrap();
    let metrics = controller.metrics();
    assert_eq!(
        controller
            .attached_physics()
            .apply_boundary_conditions(metrics, -10.),
        Ok(-10.),
    );
    assert_eq!(
        controller
            .attached_physics()
            .release_for_metrics(metrics, 500.)
            .unwrap()
            .kind(),
        incular_scroll::FlingSimulationKind::Clamping,
    );

    tree.update(
        root,
        scene(ScrollPhysics::CLAMPING.with_deferred_loading_heuristic(never_defer)),
    )
    .unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(samples.borrow().last(), Some(&false));
    assert_eq!(controller.attachment_id(), Some(lease));
}

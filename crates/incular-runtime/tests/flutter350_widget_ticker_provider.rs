//! Mounted widget ticker scheduling compared to the pinned Flutter tests.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_animation::{AnimationController, scheduler::transient_callback_count};
use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, Page, RouteAnimation, RouteTransition};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Builder, Column, Directionality, SizedBox, Text, TickerMode, Widget};

const SIZE: Size = Size {
    width: 160.,
    height: 120.,
};

fn ticking(controller: &AnimationController) -> Widget {
    Widget::animation_ticker(controller.clone(), SizedBox::expand())
}

#[test]
fn ticker_mode_changes_the_actual_pending_widget_ticker_count_from_zero_to_one_to_zero() {
    let duration = Duration::from_secs(1);
    let controller = AnimationController::new(duration).with_vsync();
    let scene = |enabled| TickerMode::new(enabled, ticking(&controller));
    assert!(format!("{:?}", scene(false)).contains("TickerMode"));
    let time = Instant::now();
    let bounds = Constraints::tight(SIZE);
    let mut runtime = Runtime::new(scene(false).into()).unwrap();
    runtime.run_frame_at(bounds, time).unwrap();
    let _run = controller.repeat(time, false);
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(16))
        .unwrap();
    assert_eq!(transient_callback_count(), 0);
    assert_eq!(controller.value(), 0.);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true).into()).unwrap();
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(32))
        .unwrap();
    assert_eq!(transient_callback_count(), 1);

    runtime.schedule_update(root, scene(false).into()).unwrap();
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(48))
        .unwrap();
    assert_eq!(transient_callback_count(), 0);
    let last_enabled_value = controller.value();
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(64))
        .unwrap();
    assert_eq!(controller.value(), last_enabled_value);
    assert!(!runtime.frame_requested());
    controller.dispose();
}

#[test]
fn route_navigation_mutes_a_covered_ticker_and_restarts_it_after_pop() {
    let bounds = Constraints::tight(SIZE);
    let time = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(1)).with_vsync();
    let nav = Navigator::new();
    nav.push_page(Page::new("/", ticking(&controller)));
    let bounded = |child: Option<Widget>| {
        SizedBox::from_dimensions(Some(SIZE.width), Some(SIZE.height), child)
    };
    let mut runtime = Runtime::new(bounded(None).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || {
                bounded(Some(
                    Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into(),
                ))
                .into()
            }
        })
        .unwrap();
    runtime.run_frame_at(bounds, time).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let pump = |runtime: &mut Runtime, millis| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            bounds,
            time + Duration::from_millis(millis),
        )
        .unwrap();
        transient_callback_count()
    };
    assert_eq!(pump(&mut runtime, 1), 0);
    let _run = controller.repeat(time + Duration::from_millis(1), false);
    assert_eq!(pump(&mut runtime, 17), 1);

    let duration = Duration::from_millis(300);
    let transition = RouteAnimation::new(duration, duration, |_, _, child| child);
    nav.push_page(
        Page::new("/test", Text::new("hello"))
            .transition(RouteTransition::Animated(transition.clone())),
    );
    let push_after_request = transient_callback_count();
    let pushed = pump(&mut runtime, 32);
    let covered = pump(&mut runtime, 5032);
    let covered_value = controller.value();
    assert_eq!(pump(&mut runtime, 5048), 0);
    assert_eq!(controller.value(), covered_value);

    nav.pop().unwrap();
    let pop_after_request = transient_callback_count();
    let popping = pump(&mut runtime, 5064);
    let uncovered = pump(&mut runtime, 10_064);
    assert_eq!(pump(&mut runtime, 10_080), 1);
    assert_ne!(controller.value(), covered_value);
    let counts = [
        push_after_request,
        pushed,
        covered,
        pop_after_request,
        popping,
        uncovered,
    ];
    // Pinned Flutter schedules during push/pop itself. Native applies route
    // changes on the outlet's next presented frame; the active and settled
    // phases have the same ticker counts, while the request-time counts differ.
    assert_eq!(counts, [1, 2, 0, 0, 2, 1]);
    controller.dispose();
}

struct DeferredTickers {
    count_at_disposal: usize,
    controllers: OnceCell<Vec<AnimationController>>,
    created: Rc<Cell<usize>>,
    dropped: Rc<Cell<usize>>,
}

impl Drop for DeferredTickers {
    fn drop(&mut self) {
        if self.count_at_disposal != 0 {
            for controller in self.controllers.get_or_init(|| {
                self.created.set(self.count_at_disposal);
                (0..self.count_at_disposal)
                    .map(|_| AnimationController::new(Duration::from_secs(1)).with_vsync())
                    .collect()
            }) {
                controller.dispose();
            }
        }
        self.dropped.set(self.dropped.get() + 1);
    }
}

fn verify_mount_lifetime_without_running_tickers(count_at_disposal: usize) {
    let created = Rc::new(Cell::new(0));
    let dropped = Rc::new(Cell::new(0));
    let owner = Rc::new(DeferredTickers {
        count_at_disposal,
        controllers: OnceCell::new(),
        created: created.clone(),
        dropped: dropped.clone(),
    });
    let weak = Rc::downgrade(&owner);
    let child = Builder::new(move |_| {
        assert!(
            owner.controllers.get().is_none(),
            "must remain lazy in build"
        );
        SizedBox::shrink().into()
    });
    let bounds = Constraints::tight(SIZE);
    let now = Instant::now();
    let mut runtime = Runtime::new(SizedBox::expand().child(child).into()).unwrap();
    runtime.run_frame_at(bounds, now).unwrap();
    assert_eq!(transient_callback_count(), 0);
    assert_eq!(created.get(), 0);
    assert_eq!(dropped.get(), 0);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, SizedBox::expand().into())
        .unwrap();
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(16))
        .unwrap();
    assert!(
        weak.upgrade().is_none(),
        "unmount must release the retained closure"
    );
    assert_eq!(created.get(), count_at_disposal);
    assert_eq!(dropped.get(), 1);
    assert_eq!(transient_callback_count(), 0);
}

#[test]
fn an_unused_mounted_ticker_owner_releases_without_scheduling_any_frames() {
    verify_mount_lifetime_without_running_tickers(0);
}

#[test]
fn lazy_single_and_multiple_controllers_can_first_be_created_and_disposed_at_unmount() {
    for count in [1, 2] {
        verify_mount_lifetime_without_running_tickers(count);
    }
}

#[test]
fn unmounting_a_subtree_that_owns_running_tickers_drops_its_scheduler_callbacks() {
    for count in [1, 2] {
        let bounds = Constraints::tight(SIZE);
        let now = Instant::now();
        let mut runtime = Runtime::new(SizedBox::expand().into()).unwrap();
        let root = runtime.tree().root().unwrap();
        runtime.run_frame_at(bounds, now).unwrap();
        let controllers = (0..count)
            .map(|_| AnimationController::new(Duration::from_secs(1)).with_vsync())
            .collect::<Vec<_>>();
        let child = Column::new(controllers.iter().map(ticking));
        runtime
            .schedule_update(root, SizedBox::expand().child(child).into())
            .unwrap();
        runtime
            .run_frame_at(bounds, now + Duration::from_millis(16))
            .unwrap();
        for controller in &controllers {
            let _ = controller.repeat(now + Duration::from_millis(16), false);
        }
        runtime
            .run_frame_at(bounds, now + Duration::from_millis(32))
            .unwrap();
        assert_eq!(transient_callback_count(), count);
        drop(controllers);
        runtime
            .schedule_update(root, SizedBox::expand().into())
            .unwrap();
        runtime
            .run_frame_at(bounds, now + Duration::from_millis(48))
            .unwrap();
        assert_eq!(transient_callback_count(), 0);
    }
}

/// navigator_test.dart:3290
#[test]
fn wrapping_ticker_mode_mutes_a_real_route_then_delivers_one_tick_per_frame() {
    use incular_widgets::Stack;

    let bounds = Constraints::tight(SIZE);
    let now = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(20)).with_vsync();
    let navigator = Navigator::new();
    navigator.push_page(Page::new(
        "root",
        ticking(&controller).with_key("retained route ticker"),
    ));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    let scene = |enabled, outlet: &Rc<RefCell<RouteOutlet>>| {
        Widget::from(Stack::new([TickerMode::new(
            enabled,
            outlet.borrow().widget(),
        )]))
    };
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || scene(false, &outlet)
        })
        .unwrap();
    runtime.run_frame_at(bounds, now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime, elapsed| {
        RouteOutlet::present_frame_at(&outlet, runtime, bounds, now + elapsed).unwrap();
    };
    draw(&mut runtime, Duration::from_millis(1));
    let key = "retained route ticker".into();
    let retained = runtime.tree().element_with_key(&key).unwrap();
    let _run = controller.repeat(now + Duration::from_millis(1), false);
    let ticks = Rc::new(Cell::new(0));
    controller.add_listener({
        let ticks = ticks.clone();
        move |_| ticks.set(ticks.get() + 1)
    });

    assert_eq!(ticks.get(), 0);
    for seconds in 1..=4 {
        draw(&mut runtime, Duration::from_secs(seconds));
        assert_eq!(ticks.get(), 0);
    }
    runtime.schedule_update(root, scene(true, &outlet)).unwrap();
    draw(&mut runtime, Duration::from_millis(4001));
    assert_eq!(ticks.get(), 0, "enabling only schedules the next tick");
    assert_eq!(runtime.tree().element_with_key(&key), Some(retained));
    for seconds in 5..=8 {
        draw(&mut runtime, Duration::from_secs(seconds));
        assert_eq!(ticks.get(), seconds - 4);
    }
    controller.dispose();
}

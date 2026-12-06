//! Flutter's `TickerMode`: a disabled subtree's animations stop ticking but
//! keep time, nested modes combine, and `TickerMode::of` reports the mode a
//! build runs under.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::{AnimationController, AnimationStatus};
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Builder, TickerMode, Widget};

fn mount(widget: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree
}

fn ticking(controller: &AnimationController) -> Widget {
    Widget::animation_ticker(
        controller.clone(),
        Widget::box_(Size::new(10., 10.), Color::WHITE),
    )
}

#[test]
fn a_disabled_ticker_mode_mutes_its_animations_until_enabled() {
    let controller = AnimationController::new(Duration::from_millis(100));
    let enabled = Rc::new(Cell::new(false));
    let mut tree = mount(Builder::new({
        let (controller, enabled) = (controller.clone(), enabled.clone());
        move |_| TickerMode::new(enabled.get(), ticking(&controller)).into()
    }));
    let start = Instant::now();
    controller.forward(start);
    tree.tick_animations(start + Duration::from_millis(50));
    let _ = tree.update_compositor(start + Duration::from_millis(50));
    assert_eq!(controller.value(), 0.0, "muted: no ticks");
    assert_eq!(controller.status(), AnimationStatus::Forward);

    // Enabled again, the controller catches up with the time that passed.
    enabled.set(true);
    let mut tree = mount(TickerMode::new(true, ticking(&controller)));
    tree.tick_animations(start + Duration::from_millis(60));
    assert!((controller.value() - 0.6).abs() < 1e-5);
}

#[test]
fn nested_ticker_modes_combine() {
    let controller = AnimationController::new(Duration::from_millis(100));
    let mut tree = mount(TickerMode::new(
        false,
        TickerMode::new(true, ticking(&controller)),
    ));
    let start = Instant::now();
    controller.forward(start);
    tree.tick_animations(start + Duration::from_millis(50));
    let _ = tree.update_compositor(start + Duration::from_millis(50));
    assert_eq!(controller.value(), 0.0, "an outer disabled mode wins");
}

#[test]
fn ticker_mode_of_reports_the_enclosing_mode() {
    let seen = Rc::new(Cell::new(None));
    let probe = |seen: &Rc<Cell<Option<bool>>>| {
        let seen = seen.clone();
        Builder::new(move |context| {
            seen.set(Some(TickerMode::of(context)));
            Widget::box_(Size::new(1., 1.), Color::WHITE)
        })
    };
    mount(probe(&seen));
    assert_eq!(seen.get(), Some(true), "enabled without a TickerMode");
    mount(TickerMode::new(false, TickerMode::new(true, probe(&seen))));
    assert_eq!(seen.get(), Some(false));
    mount(TickerMode::new(true, probe(&seen)));
    assert_eq!(seen.get(), Some(true));
}

/// anim_core-005: a self-ticking (`with_vsync`) controller follows the
/// `TickerMode` around the node that ticks it, as Flutter's state-created
/// tickers do (widgets/ticker_provider.dart `_WidgetTickerProviderStateMixin`
/// updates `ticker.muted` from `TickerMode.getNotifier`).
#[test]
fn a_vsync_controller_follows_the_enclosing_ticker_mode() {
    use incular_animation::scheduler;
    let controller = AnimationController::new(Duration::from_millis(100)).with_vsync();
    let start = Instant::now();
    let tree = {
        let mut tree = mount(TickerMode::new(false, ticking(&controller)));
        controller.forward(start);
        let _ = tree.update_compositor(start);
        tree
    };
    scheduler::begin_frame(start + Duration::from_millis(50));
    scheduler::end_frame(start + Duration::from_millis(50));
    assert_eq!(
        controller.value(),
        0.0,
        "the scheduler skips a muted ticker"
    );
    assert!(
        !scheduler::has_scheduled_frame(),
        "a muted ticker asks for no frame"
    );
    drop(tree);

    let mut tree = mount(TickerMode::new(true, ticking(&controller)));
    let _ = tree.update_compositor(start + Duration::from_millis(60));
    scheduler::begin_frame(start + Duration::from_millis(70));
    scheduler::end_frame(start + Duration::from_millis(70));
    assert!(
        (controller.value() - 0.7).abs() < 1e-5,
        "{}",
        controller.value()
    );
}

fn pump_mode(tree: &mut WidgetTree, now: Instant) {
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    tree.update_compositor(now).unwrap();
}

#[test]
fn nested_ticker_modes_allow_exactly_the_enclosing_enabled_ticks() {
    use incular_widgets::{Row, TextDirection};

    let controllers =
        std::array::from_fn::<_, 2, _>(|_| AnimationController::new(Duration::from_secs(100)));
    let ticks = std::array::from_fn::<_, 2, _>(|_| Rc::new(Cell::new(0)));
    let start = Instant::now();
    for (controller, ticks) in controllers.iter().zip(&ticks) {
        controller.add_listener({
            let ticks = ticks.clone();
            move |_| ticks.set(ticks.get() + 1)
        });
        controller.forward(start);
    }
    let child = controllers.each_ref().map(ticking);
    let scene = |outer, inner| {
        TickerMode::new(
            outer,
            Row::new([
                child[0].clone(),
                TickerMode::new(inner, child[1].clone()).into(),
            ])
            .text_direction(TextDirection::Rtl),
        )
        .into()
    };
    let mut tree = mount(scene(false, true));
    let root = tree.root().unwrap();
    let mut seconds = 0;
    for (outer, inner, expected) in [
        (false, true, [0, 0]),
        (true, false, [4, 0]),
        (true, true, [4, 4]),
        (false, false, [0, 0]),
    ] {
        tree.update(root, scene(outer, inner)).unwrap();
        pump_mode(&mut tree, start + Duration::from_secs(seconds));
        for counter in &ticks {
            counter.set(0);
        }
        for _ in 0..4 {
            seconds += 1;
            tree.tick_animations(start + Duration::from_secs(seconds));
        }
        assert_eq!(ticks.each_ref().map(|count| count.get()), expected);
    }
}

fn assert_force_frames_propagates_without_rebuilding(count: usize) {
    use incular_widgets::{Column, TickerModeData};

    let controllers: Vec<_> = (0..count)
        .map(|_| AnimationController::new(Duration::from_secs(10)).with_vsync())
        .collect();
    let builds = Rc::new(Cell::new(0));
    let seen = Rc::new(Cell::new(TickerModeData::FALLBACK));
    let steady = Column::new([
        Widget::from(Builder::new({
            let builds = builds.clone();
            let controllers = controllers.clone();
            move |_| {
                builds.set(builds.get() + 1);
                Column::new(controllers.iter().map(ticking)).into()
            }
        })),
        Widget::from(Builder::new({
            let seen = seen.clone();
            move |context| {
                seen.set(TickerMode::values_of(context));
                Widget::box_(Size::new(1., 1.), Color::WHITE)
            }
        })),
    ]);
    let child: Widget = steady.into();
    let configure = |force_frames| {
        TickerMode::new(true, child.clone())
            .force_frames(force_frames)
            .into()
    };
    let mut tree = mount(configure(false));
    let root = tree.root().unwrap();
    let now = Instant::now();
    for force_frames in [false, true, false] {
        tree.update(root, configure(force_frames)).unwrap();
        pump_mode(&mut tree, now);
        assert_eq!(builds.get(), 1);
        for controller in &controllers {
            assert_eq!(controller.ticker_force_frames(), force_frames);
        }
        assert_eq!(
            seen.get(),
            TickerModeData {
                enabled: true,
                force_frames
            }
        );
    }
}

#[test]
fn one_retained_vsync_ticker_inherits_force_frames_without_a_build() {
    assert_force_frames_propagates_without_rebuilding(1);
}

#[test]
fn multiple_retained_vsync_tickers_inherit_force_frames_without_a_build() {
    assert_force_frames_propagates_without_rebuilding(2);
}

#[test]
fn nearest_and_outer_force_frames_combine_with_or() {
    use incular_widgets::Column;

    let [outer, inner] =
        [(); 2].map(|_| AnimationController::new(Duration::from_secs(10)).with_vsync());
    let scene = |outer_force, inner_force| {
        TickerMode::new(
            true,
            Column::new([
                ticking(&outer),
                TickerMode::new(true, ticking(&inner))
                    .force_frames(inner_force)
                    .into(),
            ]),
        )
        .force_frames(outer_force)
        .into()
    };
    let mut tree = mount(scene(false, false));
    let root = tree.root().unwrap();
    let now = Instant::now();
    for (outer_force, inner_force) in [(false, false), (true, false), (false, true), (true, true)] {
        tree.update(root, scene(outer_force, inner_force)).unwrap();
        pump_mode(&mut tree, now);
        assert_eq!(outer.ticker_force_frames(), outer_force);
        assert_eq!(inner.ticker_force_frames(), outer_force || inner_force);
    }
}

#[test]
fn values_of_keeps_enabled_and_force_frames_independent() {
    use incular_widgets::TickerModeData;

    let seen = Rc::new(Cell::new(TickerModeData::FALLBACK));
    let probe = Builder::new({
        let seen = seen.clone();
        move |context| {
            seen.set(TickerMode::values_of(context));
            Widget::box_(Size::new(1., 1.), Color::WHITE)
        }
    });
    mount(TickerMode::new(false, probe).force_frames(true));
    assert_eq!(
        seen.get(),
        TickerModeData {
            enabled: false,
            force_frames: true
        }
    );
}

fn assert_merged_mode(
    ambient: Option<bool>,
    local_enabled: Option<bool>,
    local_force: Option<bool>,
    enabled: bool,
    forced: bool,
) {
    use incular_animation::scheduler;
    use incular_widgets::TickerModeData;

    let now = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(10)).with_vsync();
    let child: Widget = TickerMode::merge(ticking(&controller))
        .enabled(local_enabled.unwrap_or(true))
        .force_frames(local_force.unwrap_or(false))
        .into();
    let scene = match ambient {
        Some(ambient) => TickerMode::new(ambient, child).into(),
        None => child,
    };
    let mut tree = mount(scene);
    controller.forward(now);
    pump_mode(&mut tree, now);
    assert_eq!(controller.ticker_force_frames(), forced);
    scheduler::begin_frame(now + Duration::from_millis(500));
    scheduler::end_frame(now + Duration::from_millis(500));
    assert_eq!(controller.value() > 0., enabled);

    // A merge with no overrides is exactly the fallback when no scope exists.
    let seen = Rc::new(Cell::new(None));
    mount(Builder::new({
        let seen = seen.clone();
        move |context| {
            seen.set(Some(TickerMode::values_of(context)));
            Widget::box_(Size::new(1., 1.), Color::WHITE)
        }
    }));
    assert_eq!(seen.get(), Some(TickerModeData::FALLBACK));
}

#[test]
fn merge_force_frames_does_not_unmute_an_ambient_disabled_ticker() {
    assert_merged_mode(Some(false), None, Some(true), false, true);
}

#[test]
fn merge_enabled_true_cannot_overrule_a_disabled_ancestor() {
    assert_merged_mode(Some(false), Some(true), None, false, false);
}

#[test]
fn merge_can_locally_disable_a_ticker() {
    assert_merged_mode(Some(true), Some(false), None, false, false);
}

#[test]
fn merge_uses_fallback_without_an_ancestor() {
    assert_merged_mode(None, None, Some(true), true, true);
}

fn assert_muting_retains_ticking_widgets(ticker_count: usize, replace_scope: bool) {
    use incular_animation::scheduler;
    use incular_widgets::{Column, GlobalKey, internal::Key};

    let controllers: Vec<_> = (0..ticker_count)
        .map(|_| AnimationController::new(Duration::from_secs(10)).with_vsync())
        .collect();
    let count = Rc::new(Cell::new(0));
    let retained = GlobalKey::new();
    let child = Widget::from(Builder::new({
        let controllers = controllers.clone();
        let count = count.clone();
        move |_| {
            count.set(count.get() + 1);
            Column::new(controllers.iter().map(ticking)).into()
        }
    }))
    .with_key(retained);
    let scene = |enabled, replacement| {
        let scope: Widget = TickerMode::new(enabled, child.clone()).into();
        let key = if replacement {
            "second scope"
        } else {
            "first scope"
        };
        Widget::from(Column::new([scope.with_key(key)]))
    };
    let mut tree = mount(scene(true, false));
    let root = tree.root().unwrap();
    let start = Instant::now();
    for controller in &controllers {
        controller.forward(start);
    }
    pump_mode(&mut tree, start);
    let widget = tree.element_with_key(&Key::Global(retained)).unwrap();
    let scope = tree.element_with_key(&"first scope".into()).unwrap();
    let mut millis = 0;
    for (enabled, replacement) in [(true, false), (false, replace_scope), (true, replace_scope)] {
        tree.update(root, scene(enabled, replacement)).unwrap();
        pump_mode(&mut tree, start + Duration::from_millis(millis));
        let previous: Vec<_> = controllers.iter().map(AnimationController::value).collect();
        millis += 100;
        scheduler::begin_frame(start + Duration::from_millis(millis));
        scheduler::end_frame(start + Duration::from_millis(millis));
        assert_eq!(tree.element_with_key(&Key::Global(retained)), Some(widget));
        if replacement {
            assert_ne!(tree.element_with_key(&"second scope".into()), Some(scope));
        }
        assert_eq!(
            count.get(),
            1,
            "a retained builder with no ticker-mode dependency is not rebuilt"
        );
        for (controller, old_value) in controllers.iter().zip(previous) {
            assert_eq!(controller.value() > old_value, enabled);
        }
    }
    for controller in &controllers {
        controller.stop();
    }
}

#[test]
fn changing_enabled_does_not_rebuild_a_single_ticker_owner() {
    assert_muting_retains_ticking_widgets(1, false);
}

#[test]
fn changing_enabled_does_not_rebuild_a_multiple_ticker_owner() {
    assert_muting_retains_ticking_widgets(2, false);
}

#[test]
fn moving_a_single_ticker_owner_to_a_new_scope_keeps_the_owner_and_updates_muting() {
    assert_muting_retains_ticking_widgets(1, true);
}

#[test]
fn moving_a_multiple_ticker_owner_to_a_new_scope_keeps_the_owner_and_updates_muting() {
    assert_muting_retains_ticking_widgets(2, true);
}

#[test]
fn ticker_mode_data_equality_and_hash_include_both_policy_fields() {
    use incular_widgets::TickerModeData;
    use std::hash::{DefaultHasher, Hash, Hasher};

    let fallback = TickerModeData::FALLBACK;
    assert_eq!(fallback, TickerModeData::default());
    assert_ne!(
        fallback,
        TickerModeData {
            enabled: false,
            force_frames: false
        }
    );
    assert_ne!(
        fallback,
        TickerModeData {
            enabled: true,
            force_frames: true
        }
    );
    let digest = |mode: TickerModeData| {
        let mut hasher = DefaultHasher::new();
        mode.hash(&mut hasher);
        hasher.finish()
    };
    assert_eq!(digest(fallback), digest(TickerModeData::default()));
}

#[test]
fn a_retained_ticker_only_follows_its_new_scope_when_the_old_scope_is_still_mounted() {
    use incular_animation::scheduler;
    use incular_widgets::{Column, GlobalKey, TickerModeData, internal::Key};

    let controller = AnimationController::new(Duration::from_secs(1)).with_vsync();
    let owner_key = Key::Global(GlobalKey::new());
    let owner = ticking(&controller).with_key(owner_key.clone());
    let scene = |in_b: bool, a: TickerModeData, b: TickerModeData| -> Widget {
        let scope = |key: &str, mode: TickerModeData, has_owner| {
            Widget::from(
                TickerMode::new(
                    mode.enabled,
                    if has_owner {
                        owner.clone()
                    } else {
                        Widget::box_(Size::ZERO, Color::WHITE)
                    },
                )
                .force_frames(mode.force_frames),
            )
            .with_key(key)
        };
        Column::new([scope("A", a, !in_b), scope("B", b, in_b)]).into()
    };
    let forced = TickerModeData {
        enabled: true,
        force_frames: true,
    };
    let muted = TickerModeData {
        enabled: false,
        force_frames: false,
    };
    let mut tree = mount(scene(false, forced, muted));
    let root = tree.root().unwrap();
    let old_owner = tree.element_with_key(&owner_key).unwrap();
    let a_element = tree.element_with_key(&Key::from("A")).unwrap();
    let b_element = tree.element_with_key(&Key::from("B")).unwrap();

    let start = Instant::now();
    let frame = |tree: &mut WidgetTree, millis| {
        let now = start + Duration::from_millis(millis);
        pump_mode(tree, now);
        scheduler::begin_frame(now);
        scheduler::end_frame(now);
    };
    controller.forward(start);
    frame(&mut tree, 0);
    frame(&mut tree, 100);
    let before = controller.value();
    assert!((before - 0.1).abs() < 0.001);
    assert!(controller.ticker_force_frames());

    for (millis, policy_a) in [(110, forced), (200, muted), (300, forced)] {
        tree.update(root, scene(true, policy_a, muted)).unwrap();
        frame(&mut tree, millis);
        assert_eq!(tree.element_with_key(&owner_key), Some(old_owner));
        assert_eq!(tree.element_with_key(&Key::from("A")), Some(a_element));
        assert_eq!(tree.element_with_key(&Key::from("B")), Some(b_element));
        assert_eq!(
            controller.value(),
            before,
            "the old scope must not unmute the ticker"
        );
        assert!(
            !controller.ticker_force_frames(),
            "the old scope must not force frames"
        );
    }

    tree.update(root, scene(true, muted, TickerModeData::FALLBACK))
        .unwrap();
    frame(&mut tree, 400);
    frame(&mut tree, 450);
    assert!(
        (controller.value() - 0.45).abs() < 0.001,
        "elapsed time was not reset"
    );
    assert!(!controller.ticker_force_frames());

    tree.update(root, scene(true, muted, forced)).unwrap();
    frame(&mut tree, 500);
    assert!(
        controller.ticker_force_frames(),
        "only the current scope can force frames"
    );
    controller.stop();
}

#[test]
fn a_reparented_builder_with_a_real_ticker_dependency_observes_the_new_scope() {
    use incular_widgets::{Column, GlobalKey, internal::Key};
    use std::cell::RefCell;

    let controller = AnimationController::new(Duration::from_secs(10)).with_vsync();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let retained = GlobalKey::new();
    let child = Widget::from(Builder::new({
        let controller = controller.clone();
        let observed = observed.clone();
        move |context| {
            observed.borrow_mut().push(TickerMode::of(context));
            ticking(&controller)
        }
    }))
    .with_key(retained);
    let scene = |enabled, key: &'static str| {
        Widget::from(Column::new([Widget::from(TickerMode::new(
            enabled,
            child.clone(),
        ))
        .with_key(key)]))
    };
    let mut tree = mount(scene(true, "old scope"));
    let root = tree.root().unwrap();
    let owner = tree.element_with_key(&Key::Global(retained));
    assert!(owner.is_some());
    let now = Instant::now();
    assert_eq!(*observed.borrow(), [true]);
    for (enabled, values) in [
        (false, &[true, false][..]),
        (true, &[true, false, true][..]),
    ] {
        tree.update(root, scene(enabled, "new scope")).unwrap();
        pump_mode(&mut tree, now);
        assert_eq!(tree.element_with_key(&Key::Global(retained)), owner);
        assert_eq!(&observed.borrow()[..], values);
    }
}

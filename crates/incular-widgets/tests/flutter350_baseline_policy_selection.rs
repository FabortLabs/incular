//! The distinct alphabetic and ideographic child metrics from baseline_test.dart:56.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_text::TextBaseline::{self, Alphabetic, Ideographic};
use incular_widgets::{
    Baseline, CustomSingleChildLayout, LayoutRelayout, SingleChildLayoutDelegate, Widget,
    internal::WidgetTree,
};

struct MeasuredChild {
    baselines: Rc<Cell<[Option<f32>; 2]>>,
    relayout: LayoutRelayout,
    wet_calls: Rc<Cell<usize>>,
    dry_calls: Rc<Cell<usize>>,
}

impl SingleChildLayoutDelegate for MeasuredChild {
    fn should_relayout(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.baselines, &old.baselines)
    }

    fn relayout(&self) -> Option<LayoutRelayout> {
        Some(self.relayout.clone())
    }

    fn get_size(&self, _: Constraints) -> Size {
        self.wet_calls.set(self.wet_calls.get() + 1);
        Size::new(100., 100.)
    }

    fn get_dry_size(&self, _: Constraints) -> Option<Size> {
        self.dry_calls.set(self.dry_calls.get() + 1);
        Some(Size::new(100., 100.))
    }

    fn baseline_for_size(&self, size: Size, policy: TextBaseline) -> Option<f32> {
        assert_eq!(size, Size::new(100., 100.));
        self.baselines.get()[match policy {
            Alphabetic => 0,
            Ideographic => 1,
        }]
    }
}

#[test]
fn baseline_queries_keep_the_requested_policy_separate_without_running_live_layout() {
    let key = "custom measured baseline";
    let wet_calls = Rc::new(Cell::new(0));
    let dry_calls = Rc::new(Cell::new(0));
    let baselines = Rc::new(Cell::new([Some(50.), Some(60.)]));
    let relayout = LayoutRelayout::default();
    let scene = |policy| -> Widget {
        let child = CustomSingleChildLayout::without_child(MeasuredChild {
            baselines: baselines.clone(),
            relayout: relayout.clone(),
            wet_calls: wet_calls.clone(),
            dry_calls: dry_calls.clone(),
        });
        Baseline::new(1., Widget::from(child).with_key(key))
            .baseline_type(policy)
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Alphabetic)).unwrap();
    let bounds = Constraints::at_most(300., 300.);
    tree.layout(bounds).unwrap();
    let original_child = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(root).unwrap();
    let unlimited = Constraints::unbounded();
    let mut previous_policy = Alphabetic;
    for (metrics, policy, top, expected_alpha, expected_ideo) in [
        (
            [Some(50.), Some(60.)],
            Alphabetic,
            -49.,
            Some(1.),
            Some(11.),
        ),
        (
            [Some(50.), Some(60.)],
            Ideographic,
            -59.,
            Some(-9.),
            Some(1.),
        ),
        ([Some(50.), None], Alphabetic, -49., Some(1.), None),
        ([None, Some(60.)], Alphabetic, -99., None, None),
        ([None, None], Alphabetic, -99., None, None),
    ] {
        if metrics != baselines.get() {
            baselines.set(metrics);
            relayout.notify();
        }
        if policy != previous_policy {
            tree.update(root, scene(policy)).unwrap();
            previous_policy = policy;
        }
        tree.layout(bounds).unwrap();
        assert_eq!(tree.element_with_key(&key.into()), Some(original_child));
        assert_eq!(tree.render_id(root), Some(render));
        let before = tree.element_bounds(original_child).unwrap();
        assert_eq!(before.origin.y, top);
        assert_eq!(
            tree.baseline_for(render, Alphabetic),
            metrics[0].map(|value| value + top)
        );
        assert_eq!(
            tree.baseline_for(render, Ideographic),
            metrics[1].map(|value| value + top)
        );
        let wet = wet_calls.get();

        // Query the other baseline first. Cached values must not replace each other.
        assert_eq!(
            tree.try_dry_baseline(render, unlimited, Ideographic)
                .unwrap(),
            expected_ideo
        );
        assert_eq!(
            tree.dry_alphabetic_baseline(render, unlimited),
            expected_alpha
        );
        let dry = dry_calls.get();
        assert_eq!(
            tree.dry_baseline(render, unlimited, Ideographic),
            expected_ideo
        );
        assert_eq!(
            tree.dry_baseline(render, unlimited, Alphabetic),
            expected_alpha
        );
        assert_eq!(dry_calls.get(), dry);
        assert_eq!(wet_calls.get(), wet);
        assert_eq!(tree.element_bounds(original_child), Some(before));
        assert_eq!(
            tree.baseline_for(render, Ideographic),
            metrics[1].map(|value| value + top)
        );
    }
    assert!(dry_calls.get() >= 2);
}

#[test]
fn flex_dry_baseline_uses_the_requested_policy_unless_layout_is_baseline_aligned() {
    use incular_config::{CrossAxisAlignment, TextDirection};
    use incular_widgets::{Directionality, Row};

    let bounds = Constraints::at_most(300., 300.);
    for (alignment, configured, alpha, ideo) in [
        (CrossAxisAlignment::Center, Alphabetic, 50., 60.),
        (CrossAxisAlignment::Baseline, Ideographic, 60., 60.),
    ] {
        let wet = Rc::new(Cell::new(0));
        let child = CustomSingleChildLayout::without_child(MeasuredChild {
            baselines: Rc::new(Cell::new([Some(50.), Some(60.)])),
            relayout: LayoutRelayout::default(),
            wet_calls: wet.clone(),
            dry_calls: Rc::new(Cell::new(0)),
        });
        let key = "flex with distinct dry metrics";
        let row = Widget::from(
            Row::new([child])
                .cross_axis_alignment(alignment)
                .text_baseline(configured),
        )
        .with_key(key);
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, row).into())
            .unwrap();
        tree.layout(bounds).unwrap();
        let render = tree
            .render_id(tree.element_with_key(&key.into()).unwrap())
            .unwrap();
        let calls = wet.get();
        assert_eq!(tree.dry_baseline(render, bounds, Ideographic), Some(ideo));
        assert_eq!(tree.dry_baseline(render, bounds, Alphabetic), Some(alpha));
        assert_eq!(tree.baseline_for(render, Ideographic), Some(60.));
        assert_eq!(tree.baseline_for(render, Alphabetic), Some(50.));
        assert_eq!(wet.get(), calls);
    }
}

#[test]
fn shifted_wrappers_forward_each_real_baseline_with_their_own_offsets() {
    use incular_config::{Alignment, EdgeInsets};
    use incular_widgets::{Align, Padding};

    let baselines = Rc::new(Cell::new([Some(50.), Some(60.)]));
    let relayout = LayoutRelayout::default();
    let child = CustomSingleChildLayout::without_child(MeasuredChild {
        baselines: baselines.clone(),
        relayout: relayout.clone(),
        wet_calls: Rc::new(Cell::new(0)),
        dry_calls: Rc::new(Cell::new(0)),
    });
    let scene = Align::new(
        Alignment::CENTER,
        Padding::new(
            EdgeInsets::only(0., 10., 0., 20.),
            Widget::from(child).with_key("shifted custom child"),
        ),
    )
    .height_factor(1.5);
    let bounds = Constraints::at_most(300., 300.);
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene.into()).unwrap();
    let render = tree.render_id(root).unwrap();
    let child = tree
        .element_with_key(&"shifted custom child".into())
        .unwrap();
    for metrics in [[Some(50.), Some(60.)], [None, Some(60.)], [Some(50.), None]] {
        baselines.set(metrics);
        relayout.notify();
        tree.layout(bounds).unwrap();
        assert_eq!(
            tree.element_with_key(&"shifted custom child".into()),
            Some(child)
        );
        assert_eq!(tree.element_bounds(child).unwrap().origin.y, 42.5);
        for (policy, value) in [Alphabetic, Ideographic].into_iter().zip(metrics) {
            let expected = value.map(|local| local + 42.5);
            assert_eq!(tree.dry_baseline(render, bounds, policy), expected);
            assert_eq!(tree.baseline_for(render, policy), expected);
        }
    }
}

struct Metrics([Option<f32>; 2]);
impl SingleChildLayoutDelegate for Metrics {
    fn get_size(&self, constraints: Constraints) -> Size {
        constraints.constrain(Size::new(100., 100.))
    }
    fn get_dry_size(&self, constraints: Constraints) -> Option<Size> {
        Some(self.get_size(constraints))
    }
    fn baseline_for_size(&self, _: Size, policy: TextBaseline) -> Option<f32> {
        self.0[usize::from(policy == Ideographic)]
    }
    fn should_relayout(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

#[test]
fn overflow_wrappers_offset_each_baseline_and_keep_missing_values_missing() {
    use incular_widgets::{FractionallySizedBox, OverflowBox, SizedOverflowBox};

    type Wrap = fn(Widget) -> Widget;
    let wrappers: [(f32, Wrap); 3] = [
        (30., |child| {
            OverflowBox::new(child)
                .min_height(0.)
                .max_height(40.)
                .into()
        }),
        (-15., |child| {
            SizedOverflowBox::new(Size::new(50., 40.), child).into()
        }),
        (10., |child| {
            FractionallySizedBox::new(child).height_factor(0.5).into()
        }),
    ];
    let bounds = Constraints::new(0., 120., 70., 100.);
    for (dy, wrap) in wrappers {
        let scene = |metrics| {
            wrap(
                Widget::from(CustomSingleChildLayout::without_child(Metrics(metrics)))
                    .with_key("overflow child"),
            )
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene([Some(50.), Some(60.)])).unwrap();
        let render = tree.render_id(root).unwrap();
        let child = tree.element_with_key(&"overflow child".into()).unwrap();
        for metrics in [[Some(50.), Some(60.)], [None, Some(60.)], [Some(50.), None]] {
            tree.update(root, scene(metrics)).unwrap();
            tree.layout(bounds).unwrap();
            assert_eq!(tree.render_id(root), Some(render));
            assert_eq!(tree.element_with_key(&"overflow child".into()), Some(child));
            assert_eq!(tree.element_bounds(child).unwrap().origin.y, dy);
            for (policy, value) in [Alphabetic, Ideographic].into_iter().zip(metrics) {
                let expected = value.map(|local| local + dy);
                assert_eq!(tree.dry_baseline(render, bounds, policy), expected, "{dy}");
                assert_eq!(tree.baseline_for(render, policy), expected, "{dy}");
            }
        }
    }
}

#[test]
fn constraint_and_fit_wrappers_keep_both_baselines_in_layout_space() {
    use incular_widgets::{
        AspectRatio, Clip, ConstrainedBox, FittedBox, LimitedBox, UnconstrainedBox,
    };
    type Wrap = fn(Widget) -> Widget;
    let bounds = Constraints::at_most(80., 70.);
    let wrappers: [(Constraints, Size, f32, Wrap); 5] = [
        (bounds, Size::new(60., 30.), 0., |child| {
            ConstrainedBox::new(Constraints::tight(Size::new(60., 30.)), child).into()
        }),
        (
            Constraints::at_most(80., f32::INFINITY),
            Size::new(80., 40.),
            0.,
            |child| LimitedBox::new(child).max_height(40.).into(),
        ),
        (bounds, Size::new(100., 100.), 0., |child| {
            FittedBox::new(child).into()
        }),
        (bounds, Size::new(80., 40.), 0., |child| {
            AspectRatio::new(2., child).into()
        }),
        (bounds, Size::new(100., 100.), -15., |child| {
            UnconstrainedBox::new(child)
                .clip_behavior(Clip::HardEdge)
                .into()
        }),
    ];
    for (bounds, child_size, dy, wrap) in wrappers {
        let scene = |metrics| {
            wrap(
                Widget::from(CustomSingleChildLayout::without_child(Metrics(metrics)))
                    .with_key("constraint child"),
            )
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene([Some(50.), Some(60.)])).unwrap();
        let render = tree.render_id(root).unwrap();
        let child = tree.element_with_key(&"constraint child".into()).unwrap();
        for metrics in [[Some(50.), Some(60.)], [None, Some(60.)], [Some(50.), None]] {
            tree.update(root, scene(metrics)).unwrap();
            tree.layout(bounds).unwrap();
            assert_eq!(tree.render_id(root), Some(render));
            let rect = tree.element_bounds(child).unwrap();
            // FittedBox applies a paint transform, so read the retained size
            // and compare baselines in the wrapper's untransformed coordinates.
            assert_eq!(tree.element_layout_size(child), Some(child_size));
            if dy != 0. {
                assert_eq!(rect.origin.y, dy);
            }
            for (policy, value) in [Alphabetic, Ideographic].into_iter().zip(metrics) {
                let expected = value.map(|local| local + dy);
                assert_eq!(
                    tree.dry_baseline(render, bounds, policy),
                    expected,
                    "{child_size:?}"
                );
                assert_eq!(
                    tree.baseline_for(render, policy),
                    expected,
                    "{child_size:?}"
                );
            }
        }
    }
}

#[test]
fn size_observer_and_ticker_keep_child_baselines_and_real_resize_notifications() {
    use incular_animation::AnimationController;
    use incular_widgets::{ConstrainedBox, SizeChangedLayoutNotifier, TickerMode};

    let bounds = Constraints::at_most(120., 100.);
    for with_notifier in [false, true] {
        let reports = Rc::new(Cell::new(0));
        let controller = AnimationController::new(std::time::Duration::from_millis(100));
        let scene = |height, metrics| {
            let child = ConstrainedBox::new(
                Constraints::tight(Size::new(80., height)),
                CustomSingleChildLayout::without_child(Metrics(metrics)),
            );
            let ticker =
                TickerMode::new(false, Widget::animation_ticker(controller.clone(), child));
            if with_notifier {
                SizeChangedLayoutNotifier::new(
                    {
                        let reports = reports.clone();
                        move |size| {
                            assert_eq!(size, Size::new(80., 45.));
                            reports.set(reports.get() + 1);
                        }
                    },
                    ticker,
                )
                .into()
            } else {
                ticker.into()
            }
        };

        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(30., [Some(50.), Some(60.)])).unwrap();
        let render = tree.render_id(root).unwrap();
        for (height, metrics, notifications) in [
            (30., [Some(50.), Some(60.)], 0),
            (30., [None, Some(60.)], 0),
            (45., [Some(50.), None], 1),
            (45., [Some(50.), Some(60.)], 1),
        ] {
            tree.update(root, scene(height, metrics)).unwrap();
            tree.layout(bounds).unwrap();
            assert_eq!(tree.render_id(root), Some(render));
            assert_eq!(tree.root_layout_size(), Some(Size::new(80., height)));
            for (policy, expected) in [Alphabetic, Ideographic].into_iter().zip(metrics) {
                assert_eq!(
                    tree.dry_baseline(render, bounds, policy),
                    expected,
                    "{with_notifier} {policy:?}"
                );
                assert_eq!(
                    tree.baseline_for(render, policy),
                    expected,
                    "{with_notifier} {policy:?}"
                );
            }
            assert_eq!(reports.get(), if with_notifier { notifications } else { 0 });
        }
    }
}

#[test]
fn stacks_and_wraps_choose_each_baseline_after_positioning() {
    use incular_config::{Alignment, TextDirection};
    use incular_widgets::{ConstrainedBox, Directionality, IndexedStack, Positioned, Stack, Wrap};

    let first = || CustomSingleChildLayout::without_child(Metrics([Some(50.), Some(20.)]));
    let second = || CustomSingleChildLayout::without_child(Metrics([Some(10.), Some(60.)]));
    let fixed = |child| ConstrainedBox::new(Constraints::tight(Size::new(40., 30.)), child);
    let bounds = Constraints::at_most(70., 150.);
    let cases: [(Widget, [Option<f32>; 2]); 4] = [
        (
            Stack::new([
                Widget::from(first()),
                Positioned::new(second()).top(12.).into(),
            ])
            .alignment(Alignment::TOP_LEFT)
            .into(),
            [Some(22.), Some(20.)],
        ),
        (
            IndexedStack::new([first(), second()]).index(1).into(),
            [Some(10.), Some(60.)],
        ),
        (
            IndexedStack::new([first(), second()])
                .index(None::<usize>)
                .into(),
            [None, None],
        ),
        (
            Wrap::new([fixed(first()), fixed(second())])
                .run_spacing(4.)
                .into(),
            [Some(44.), Some(20.)],
        ),
    ];
    for (scene, metrics) in cases {
        let scene = Directionality::new(TextDirection::Ltr, scene.with_key("aggregate"));
        let mut tree = WidgetTree::new();
        tree.mount(scene.into()).unwrap();
        tree.layout(bounds).unwrap();
        let id = tree
            .render_id(tree.element_with_key(&"aggregate".into()).unwrap())
            .unwrap();
        for (policy, value) in [Alphabetic, Ideographic].into_iter().zip(metrics) {
            assert_eq!(tree.dry_baseline(id, bounds, policy), value, "{policy:?}");
            assert_eq!(tree.baseline_for(id, policy), value, "{policy:?}");
        }
    }
}

#[test]
fn table_positions_baseline_cells_using_its_configured_policy() {
    use incular_config::TextDirection;
    use incular_widgets::{
        ConstrainedBox, Table, TableCell, TableCellVerticalAlignment, TableColumnWidth,
    };

    let cell = |key: &'static str, alpha, ideo| {
        Widget::from(ConstrainedBox::new(
            Constraints::tight(Size::new(30., 40.)),
            CustomSingleChildLayout::without_child(Metrics([alpha, ideo])),
        ))
        .with_key(key)
    };
    let scene = |policy, ai, bi| {
        Table::new(
            2,
            [
                Widget::from(
                    TableCell::new(cell("A", Some(10.), ai))
                        .vertical_alignment(TableCellVerticalAlignment::Baseline),
                ),
                cell("B", Some(35.), bi),
            ],
        )
        .default_column_width(TableColumnWidth::Fixed(30.))
        .default_vertical_alignment(TableCellVerticalAlignment::Baseline)
        .text_direction(TextDirection::Ltr)
        .text_baseline(policy)
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Ideographic, Some(30.), Some(5.))).unwrap();
    let id = tree.render_id(root).unwrap();
    let bounds = Constraints::at_most(120., 150.);
    for (policy, ai, bi, row, ay, by) in [
        (Ideographic, Some(30.), Some(5.), Some(30.), 0., 25.),
        (Alphabetic, Some(30.), Some(5.), Some(35.), 25., 0.),
        (Ideographic, Some(30.), None, Some(30.), 0., 30.),
        (Ideographic, None, None, None, 0., 0.),
    ] {
        tree.update(root, scene(policy, ai, bi)).unwrap();
        tree.layout(bounds).unwrap();
        assert_eq!(tree.render_id(root), Some(id));
        for text in [Alphabetic, Ideographic] {
            assert_eq!(tree.baseline_for(id, text), row, "{policy:?}");
        }
        for (key, expected_y) in [("A", ay), ("B", by)] {
            let child = tree.element_with_key(&key.into()).unwrap();
            assert_eq!(
                tree.element_bounds(child).unwrap().origin.y,
                expected_y,
                "{policy:?} {key}"
            );
        }
    }
}

#[test]
fn list_body_uses_actual_child_order_and_dry_axis_specific_order() {
    use incular_config::{Axis, TextDirection};
    use incular_widgets::{Directionality, ListBody};

    for (axis, reverse, actual, dry) in [
        (Axis::Vertical, false, [50., 160.], [50., 160.]),
        (Axis::Vertical, true, [150., 60.], [10., 60.]),
        (Axis::Horizontal, false, [50., 60.], [10., 60.]),
        (Axis::Horizontal, true, [50., 60.], [10., 60.]),
    ] {
        let bounds = if axis == Axis::Vertical {
            Constraints::at_most(120., f32::INFINITY)
        } else {
            Constraints::at_most(f32::INFINITY, 80.)
        };
        let scene = ListBody::new([
            CustomSingleChildLayout::without_child(Metrics([Some(50.), None])),
            CustomSingleChildLayout::without_child(Metrics([Some(10.), Some(60.)])),
        ])
        .main_axis(axis)
        .reverse(reverse);
        let mut tree = WidgetTree::new();
        tree.mount(
            Directionality::new(TextDirection::Ltr, Widget::from(scene).with_key("body")).into(),
        )
        .unwrap();
        tree.layout(bounds).unwrap();
        let id = tree
            .render_id(tree.element_with_key(&"body".into()).unwrap())
            .unwrap();
        for (index, policy) in [Alphabetic, Ideographic].into_iter().enumerate() {
            assert_eq!(
                tree.baseline_for(id, policy),
                Some(actual[index]),
                "actual {axis:?} {reverse} {policy:?}"
            );
            assert_eq!(
                tree.dry_baseline(id, bounds, policy),
                Some(dry[index]),
                "dry {axis:?} {reverse} {policy:?}"
            );
        }
        assert_eq!(tree.dry_layout_size(id, bounds), tree.render_size(id));
    }
}

#[test]
fn overflow_bar_keeps_distinct_live_baselines_when_wrapping_or_reversing() {
    use incular_config::{TextDirection, VerticalDirection};
    use incular_widgets::{ConstrainedBox, Directionality, OverflowBar};

    let scene = |direction| {
        let child = |metrics| {
            ConstrainedBox::new(
                Constraints::tight(Size::new(40., 30.)),
                CustomSingleChildLayout::without_child(Metrics(metrics)),
            )
        };
        Directionality::new(
            TextDirection::Ltr,
            Widget::from(
                OverflowBar::new([child([Some(50.), Some(20.)]), child([Some(10.), Some(60.)])])
                    .overflow_spacing(4.)
                    .overflow_direction(direction),
            )
            .with_key("bar"),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(VerticalDirection::Down)).unwrap();
    let mut original = None;
    for (width, direction, actual, dry) in [
        (100., VerticalDirection::Down, [10., 20.], [10., 20.]),
        (60., VerticalDirection::Down, [44., 20.], [50., 20.]),
        (60., VerticalDirection::Up, [10., 54.], [10., 60.]),
    ] {
        tree.update(root, scene(direction)).unwrap();
        let bounds = Constraints::at_most(width, 150.);
        tree.layout(bounds).unwrap();
        let id = tree
            .render_id(tree.element_with_key(&"bar".into()).unwrap())
            .unwrap();
        assert_eq!(id, *original.get_or_insert(id));
        for (index, policy) in [Alphabetic, Ideographic].into_iter().enumerate() {
            assert_eq!(
                tree.baseline_for(id, policy),
                Some(actual[index]),
                "{policy:?}"
            );
            assert_eq!(
                tree.dry_baseline(id, bounds, policy),
                Some(dry[index]),
                "{policy:?}"
            );
        }
    }
}

#[test]
fn intrinsic_and_semantics_proxies_preserve_only_real_baselines() {
    use incular_widgets::{
        BlockSemantics, ConstrainedBox, IgnoreBaseline, IntrinsicHeight, IntrinsicWidth, Semantics,
    };

    type Wrap = fn(Widget) -> Widget;
    let variants: [(Wrap, f32, bool); 5] = [
        (
            |child| IntrinsicWidth::new(child).step_width(16.).into(),
            48.,
            true,
        ),
        (|child| IntrinsicHeight::new(child).into(), 40., true),
        (
            |child| {
                Semantics::new(child)
                    .container(true)
                    .tag_for_children(None)
                    .into()
            },
            40.,
            true,
        ),
        (|child| BlockSemantics::new(child).into(), 40., true),
        (|child| IgnoreBaseline::new(child).into(), 40., false),
    ];
    let bounds = Constraints::at_most(120., 90.);
    for (wrap, width, exposes_baseline) in variants {
        let scene = |metrics| {
            wrap(
                ConstrainedBox::new(
                    Constraints::tight(Size::new(40., 30.)),
                    CustomSingleChildLayout::without_child(Metrics(metrics)),
                )
                .into(),
            )
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene([Some(50.), Some(60.)])).unwrap();
        let render = tree.render_id(root).unwrap();
        for metrics in [[Some(50.), Some(60.)], [None, Some(60.)], [Some(50.), None]] {
            tree.update(root, scene(metrics)).unwrap();
            tree.layout(bounds).unwrap();
            assert_eq!(tree.render_id(root), Some(render));
            assert_eq!(tree.root_layout_size(), Some(Size::new(width, 30.)));
            for (policy, value) in [Alphabetic, Ideographic].into_iter().zip(metrics) {
                let expected = if exposes_baseline { value } else { None };
                assert_eq!(
                    tree.dry_baseline(render, bounds, policy),
                    expected,
                    "{width} dry {policy:?}"
                );
                assert_eq!(
                    tree.baseline_for(render, policy),
                    expected,
                    "{width} live {policy:?}"
                );
            }
        }
    }
}

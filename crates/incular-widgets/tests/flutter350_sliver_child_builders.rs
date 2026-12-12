//! Mounted sliver constructors and the default builder failure boundary.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{FlutterError, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::{ScrollController, ScrollPhysics};
use incular_widgets::{
    CustomScrollView, Directionality, ErrorWidget, GestureDetector, HitTestBehavior, SizedBox,
    Sliver, SliverChildBuilderDelegate, SliverChildDelegate, SliverList, Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const LABEL_KEY: u64 = 565_000;

fn scene(sliver: impl Sliver + 'static) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]),
    )
    .into()
}

fn event(tree: &mut WidgetTree, point: Offset, pointer: u64, phase: PointerPhase, at: Instant) {
    tree.dispatch_pointer_gesture_in_window(
        0,
        1,
        PointerDeviceKind::Touch,
        PointerEvent {
            pointer,
            phase,
            position: point,
            time: at,
        },
    );
}

fn frame(tree: &mut WidgetTree, at: Instant) -> bool {
    let active = tree.pump_scroll_flings(at, false);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(at).unwrap();
    active
}

#[test]
fn a_sliver_child_builder_reports_the_error_and_uses_the_scoped_fallback() {
    let fallback: Widget = Text::new("error").into();
    let delegate = SliverChildBuilderDelegate::new(|_| panic!("builder"))
        .child_count(1)
        .add_automatic_keep_alives(false)
        .add_repaint_boundaries(false)
        .add_semantic_indexes(false);
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |detail| {
                reports
                    .borrow_mut()
                    .push(detail.summary().as_str().to_owned())
            }
        },
        || {
            let actual = ErrorWidget::with_builder(
                {
                    let fallback = fallback.clone();
                    move |_| fallback.clone()
                },
                || delegate.build(0).unwrap(),
            );
            // The delegate's semantic-index opt-out marks the child, so
            // compare what Flutter compares: the built widget's key and kind.
            assert_eq!(format!("{actual:?}"), format!("{fallback:?}"));
            assert_eq!(reports.borrow().as_slice(), &["builder"]);
            // Restoring the scoped factory reinstates the framework fallback.
            assert_ne!(
                format!("{:?}", delegate.build(0).unwrap()),
                format!("{fallback:?}")
            );
            assert_eq!(reports.borrow().as_slice(), &["builder", "builder"]);
            assert!(delegate.build(1).is_none());
        },
    );
}

#[test]
fn a_zero_extent_leading_row_can_be_rebounded_without_a_zero_correction_loop() {
    let list = SliverList::list([
        Widget::from(SizedBox::shrink()),
        Widget::from(Text::new("index 1")).with_key(Key::Value(LABEL_KEY)),
        Widget::from(Text::new("index 2")).with_key(Key::Value(LABEL_KEY + 1)),
    ]);
    let controller = ScrollController::new();
    let view = Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(list) as Box<dyn Sliver>])
            .physics(ScrollPhysics::BOUNCING.always_scrollable())
            .controller(controller.clone()),
    );
    let mut tree = WidgetTree::new();
    tree.set_environment(RuntimeEnvironment {
        viewport: VIEW,
        scale_factor: 3.,
        ..Default::default()
    });
    tree.mount(view.into()).unwrap();
    let start = Instant::now();
    frame(&mut tree, start);
    let point = Offset::new(400., 300.);
    event(&mut tree, point, 1, PointerPhase::Down, start);
    for index in 0..=50 {
        let time = start + Duration::from_millis(index);
        event(
            &mut tree,
            point + Offset::new(0., -10. * index as f32),
            1,
            PointerPhase::Move,
            time,
        );
        if index % 17 == 16 {
            frame(&mut tree, time);
        }
    }
    event(
        &mut tree,
        point + Offset::new(0., -500.),
        1,
        PointerPhase::Up,
        start + Duration::from_millis(51),
    );
    assert!(controller.offset() > 0.);
    for ms in (51..=4051).step_by(16) {
        if !frame(&mut tree, start + Duration::from_millis(ms)) {
            break;
        }
    }
    assert_eq!(controller.offset(), 0.);
    assert_eq!(controller.max_offset(), 0.);
    assert!(tree.element_with_key(&Key::Value(LABEL_KEY)).is_some());
    assert!(tree.element_with_key(&Key::Value(LABEL_KEY + 1)).is_some());
}

#[test]
fn plain_and_separated_builders_route_each_label_to_its_own_tap_handler() {
    for separated in [false, true] {
        let trace = Rc::new(RefCell::new(Vec::new()));
        let item = {
            let trace = trace.clone();
            move |index| {
                let trace = trace.clone();
                Widget::from(
                    GestureDetector::new(Text::new(format!("Index {index}")))
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || trace.borrow_mut().push(index)),
                )
                .with_key(Key::Value(LABEL_KEY + index as u64))
            }
        };
        let list = if separated {
            SliverList::separated(2, item, |index| Text::new(format!("Separator {index}")))
        } else {
            SliverList::builder(2, item)
        };
        let at = Instant::now();
        let mut tree = WidgetTree::new();
        tree.mount(scene(list)).unwrap();
        frame(&mut tree, at);
        for index in 0..2 {
            let node = tree
                .element_with_key(&Key::Value(LABEL_KEY + index))
                .unwrap();
            let rect = tree.element_bounds(node).unwrap();
            let middle = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
            let now = at + Duration::from_millis(10 * index);
            event(&mut tree, middle, index + 1, PointerPhase::Down, now);
            event(
                &mut tree,
                middle,
                index + 1,
                PointerPhase::Up,
                now + Duration::from_millis(5),
            );
            assert_eq!(trace.borrow().last(), Some(&(index as usize)));
        }
        assert_eq!(trace.borrow().as_slice(), &[0, 1]);
    }
}

#[test]
fn a_two_item_separated_sliver_has_exactly_one_non_indexed_separator() {
    let children = SliverList::separated(2, |_| Text::new("item"), |_| Text::new("separator"));
    let mut tree = WidgetTree::new();
    tree.mount(scene(children)).unwrap();
    frame(&mut tree, Instant::now());
    tree.update_semantics();
    let mut items = tree
        .semantics()
        .iter()
        .filter_map(|(_, node)| {
            if node.label.as_deref() == Some("item") {
                Some(node.state.item_index.unwrap())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    items.sort_unstable();
    assert_eq!(items, [0, 1]);
    let separators = tree
        .semantics()
        .iter()
        .filter_map(|(_, node)| {
            (node.label.as_deref() == Some("separator")).then_some(node.state.item_index)
        })
        .collect::<Vec<_>>();
    assert_eq!(separators, [None]);
}

#[test]
fn fixed_and_variable_static_slivers_and_the_fixed_builder_keep_their_individual_taps() {
    use incular_widgets::SliverFixedExtentList;

    for kind in 0..3 {
        let trace = Rc::new(RefCell::new(Vec::new()));
        let item = {
            let trace = trace.clone();
            move |index| {
                let trace = trace.clone();
                Widget::from(
                    GestureDetector::new(Text::new(format!("Index {index}")))
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || trace.borrow_mut().push(index)),
                )
                .with_key(Key::Value(LABEL_KEY + index as u64))
            }
        };
        let sliver: Box<dyn Sliver> = match kind {
            0 => Box::new(SliverList::list((0..2).map(item))),
            1 => Box::new(SliverFixedExtentList::list(100., (0..2).map(item))),
            _ => Box::new(SliverFixedExtentList::builder(100., Some(2), item)),
        };
        let scene = Directionality::new(TextDirection::Ltr, CustomScrollView::new([sliver]));
        let mut tree = WidgetTree::new();
        tree.mount(scene.into()).unwrap();
        let at = Instant::now();
        frame(&mut tree, at);
        for index in 0..2 {
            let node = tree
                .element_with_key(&Key::Value(LABEL_KEY + index))
                .unwrap();
            let rect = tree.element_bounds(node).unwrap();
            if kind != 0 {
                assert_eq!(rect.origin.y, 100. * index as f32);
                assert_eq!(rect.size.height, 100.);
            }
            let point = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
            let now = at + Duration::from_millis(index * 10);
            event(&mut tree, point, index + 1, PointerPhase::Down, now);
            event(
                &mut tree,
                point,
                index + 1,
                PointerPhase::Up,
                now + Duration::from_millis(5),
            );
        }
        assert_eq!(trace.borrow().as_slice(), &[0, 1]);
    }
}

#[test]
fn newly_nonzero_rows_do_not_corrupt_the_sliver_scroll_range() {
    let controller = ScrollController::new();
    let scene = |skip_odd| {
        let list = SliverList::builder(30, move |index| {
            if skip_odd && index % 2 == 1 {
                Widget::from(SizedBox::shrink())
            } else {
                Widget::from(
                    SizedBox::new().height(96.).child(
                        Widget::from(Text::new(format!("item{index}")))
                            .with_key(Key::Value(LABEL_KEY + index as u64)),
                    ),
                )
            }
        });
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new([Box::new(list) as Box<dyn Sliver>])
                .controller(controller.clone()),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let drag = |tree: &mut WidgetTree, start: Instant, dy: f32| {
        for (phase, delta, ms) in [
            (PointerPhase::Down, 0., 0),
            (PointerPhase::Move, dy.signum() * 20., 0),
            (PointerPhase::Move, dy, 0),
            (PointerPhase::Up, dy, 400),
        ] {
            event(
                tree,
                Offset::new(400., 300. + delta),
                1,
                phase,
                start + Duration::from_millis(ms),
            );
        }
        frame(tree, start + Duration::from_millis(416));
    };
    let sample = |tree: &WidgetTree| {
        let labels = (0..30)
            .filter(|&index| {
                tree.element_with_key(&Key::Value(LABEL_KEY + index))
                    .and_then(|node| tree.element_bounds(node))
                    .is_some_and(|rect| {
                        rect.origin.y < 600. && rect.origin.y + rect.size.height > 0.
                    })
            })
            .collect::<Vec<_>>();
        (controller.offset(), controller.max_offset(), labels)
    };
    let mut trace = vec![sample(&tree)];
    drag(&mut tree, at + Duration::from_millis(16), -750.);
    trace.push(sample(&tree));
    tree.update(root, scene(false)).unwrap();
    frame(&mut tree, at + Duration::from_millis(450));
    trace.push(sample(&tree));
    for step in 1..=5 {
        drag(&mut tree, at + Duration::from_millis(500 * step), 250.);
        trace.push(sample(&tree));
    }
    let expected: &[(f32, f32, &[u64])] = &[
        (0., 924.7059, &[0, 2, 4, 6, 8, 10, 12]),
        (750., 840., &[14, 16, 18, 20, 22, 24, 26, 28]),
        (750., 1800., &[12, 13, 14, 15, 16, 17, 18, 19]),
        (500., 1800., &[10, 11, 12, 13, 14, 15, 16]),
        (346., 1896., &[7, 8, 9, 10, 11, 12, 13]),
        (288., 2088., &[5, 6, 7, 8, 9, 10, 11]),
        (230., 2280., &[2, 3, 4, 5, 6, 7, 8]),
        (0., 2280., &[0, 1, 2, 3, 4, 5, 6]),
    ];
    for (step, ((pixels, max, rows), (want_pixels, want_max, want_rows))) in
        trace.iter().zip(expected).enumerate()
    {
        assert_eq!(pixels, want_pixels, "pixels at step {step}: {trace:?}");
        assert!(
            (max - want_max).abs() < 0.001,
            "max extent at step {step}: {trace:?}"
        );
        assert_eq!(rows, want_rows, "visible rows at step {step}: {trace:?}");
    }
}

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
            assert_eq!(actual, fallback);
            assert_eq!(reports.borrow().as_slice(), &["builder"]);
            // Restoring the scoped factory reinstates the framework fallback.
            assert_ne!(delegate.build(0).unwrap(), fallback);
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

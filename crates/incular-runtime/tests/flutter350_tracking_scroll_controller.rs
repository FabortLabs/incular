//! Mounted viewport coverage for the pinned Flutter tracking controller.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_animation::Curve;
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, ListView, NestedScrollView, PageController, PageView, SizedBox, Sliver,
    SliverResizingHeader, TrackingScrollController, Widget, internal::Key,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

struct Harness {
    runtime: Runtime,
    start: Instant,
}

impl Harness {
    fn scene(child: impl Into<Widget>) -> Widget {
        Directionality::new(TextDirection::Ltr, SizedBox::from_size(SIZE).child(child)).into()
    }

    fn new(root: impl Into<Widget>) -> Self {
        let widget = Self::scene(root);
        let mut harness = Self {
            runtime: Runtime::new(widget).unwrap(),
            start: Instant::now(),
        };
        harness.frame(0);
        harness
    }

    fn frame(&mut self, ms: u64) {
        self.runtime
            .run_frame_at(
                Constraints::tight(SIZE),
                self.start + Duration::from_millis(ms),
            )
            .unwrap();
    }

    fn page(&mut self, controller: &PageController, page: usize, start: u64) {
        assert!(controller.animate_to_page(page, Duration::from_millis(200), Curve::Linear));
        for tick in 0..=20 {
            self.frame(start + tick * 16);
        }
        assert_eq!(controller.page(), Some(page as f32));
    }

    fn bounds(&self, key: u64) -> Option<Rect> {
        let tree = self.runtime.tree();
        tree.element_with_key(&Key::Value(key))
            .and_then(|element| tree.element_bounds(element))
    }

    fn visible(&self, key: u64) -> bool {
        self.bounds(key)
            .is_some_and(|bounds| bounds.intersects(Rect::from_origin_size(Offset::ZERO, SIZE)))
    }

    fn remove_all(&mut self, ms: u64) {
        let root = self.runtime.tree().root().unwrap();
        self.runtime
            .schedule_update(root, Self::scene(Widget::box_(SIZE, Color::WHITE)))
            .unwrap();
        self.frame(ms);
    }
}

#[test]
fn attaching_page_bodies_carry_the_most_recent_offset_until_all_detach() {
    let tracker = TrackingScrollController::new();
    let pager = PageController::new();
    let view = PageView::builder(3, {
        let tracker = tracker.clone();
        move |page| {
            ListView::builder(10, move |i| {
                Widget::box_(Size::new(800., 100.), Color::WHITE)
                    .with_key(Key::Value((page * 100 + i) as u64))
            })
            .item_extent(100.)
            .controller(tracker.create_position())
        }
    })
    .controller(pager.clone());
    let mut harness = Harness::new(view);
    assert!(tracker.most_recently_updated_position().is_none());
    assert_eq!(tracker.initial_scroll_offset(), 0.);
    assert!(harness.visible(1));
    assert!(!harness.visible(101) && !harness.visible(200) && !harness.visible(201));

    assert!(tracker.jump_to(110.));
    harness.frame(16);
    assert_eq!(tracker.initial_scroll_offset(), 110.);
    assert_eq!(
        tracker.most_recently_updated_position().unwrap().offset(),
        110.
    );
    harness.page(&pager, 1, 32);
    assert!(!harness.visible(1));
    assert!(!harness.visible(100));
    assert!(harness.visible(101));
    assert_eq!(harness.bounds(101).unwrap().origin.y, -10.);

    harness.page(&pager, 2, 400);
    assert!(!harness.visible(1) && !harness.visible(101) && !harness.visible(200));
    assert!(harness.visible(201));
    assert_eq!(harness.bounds(201).unwrap().origin.y, -10.);

    harness.remove_all(800);
    assert!(!tracker.has_clients());
    assert_eq!(tracker.initial_scroll_offset(), 0.);
    assert!(tracker.most_recently_updated_position().is_none());
}

#[test]
fn tracking_viewport_attach_and_detach_callbacks_fire_once_each() {
    let attached = Rc::new(Cell::new(0));
    let detached = Rc::new(Cell::new(0));
    let tracker = TrackingScrollController::new()
        .with_on_attach({
            let attached = attached.clone();
            move |_| attached.set(attached.get() + 1)
        })
        .with_on_detach({
            let detached = detached.clone();
            move |_| detached.set(detached.get() + 1)
        });
    let view = PageView::builder(3, move |_| {
        ListView::builder(10, |_| Widget::box_(Size::new(800., 100.), Color::WHITE))
            .controller(tracker.create_position())
    });
    let mut harness = Harness::new(view);
    assert_eq!((attached.get(), detached.get()), (1, 0));
    harness.remove_all(16);
    assert_eq!((attached.get(), detached.get()), (1, 1));
}

#[test]
fn three_nested_views_share_commands_without_sharing_a_metric_owner() {
    let tracker = TrackingScrollController::new();
    assert!(tracker.most_recently_updated_position().is_none());
    assert_eq!(tracker.initial_scroll_offset(), 0.);
    let pager = PageController::new();
    let view = PageView::new((0..3).map(|page| {
        let header: Box<dyn Sliver> = Box::new(SliverResizingHeader::new(
            104.,
            200.,
            Widget::box_(Size::new(800., 200.), Color::BLACK).with_key(Key::Value(300 + page)),
        ));
        let body = ListView::new([Widget::box_(Size::new(800., 1000.), Color::WHITE)]);
        NestedScrollView::new([header], body).controller(tracker.create_position())
    }))
    .controller(pager.clone());

    let mut harness = Harness::new(view);
    assert!(harness.visible(300) && !harness.visible(301) && !harness.visible(302));
    assert_eq!(harness.bounds(300).unwrap().size.height, 200.);
    assert!(tracker.jump_to(50.));
    harness.frame(16);
    assert_eq!(harness.bounds(300).unwrap().size.height, 150.);
    harness.page(&pager, 1, 32);
    assert!(!harness.visible(300) && harness.visible(301) && !harness.visible(302));
    assert_eq!(harness.bounds(301).unwrap().size.height, 150.);

    assert!(tracker.jump_to(0.));
    harness.frame(360);
    assert_eq!(harness.bounds(301).unwrap().size.height, 200.);
    harness.page(&pager, 2, 400);
    assert!(!harness.visible(300) && !harness.visible(301) && harness.visible(302));
    assert_eq!(harness.bounds(302).unwrap().size.height, 200.);
}

#[test]
fn group_completion_waits_for_each_distinct_attached_position() {
    use incular_widgets::{Expanded, Row};

    let tracker = TrackingScrollController::new();
    let left = tracker.create_position();
    let right = tracker.create_position();
    let list = |position| {
        Widget::from(Expanded::new(
            ListView::new([Widget::box_(Size::new(400., 1000.), Color::WHITE)])
                .controller(position),
        ))
    };
    let mut harness = Harness::new(Row::new([list(left.clone()), list(right.clone())]));
    assert_eq!(tracker.positions().len(), 2);
    assert_ne!(left.attachment_id(), right.attachment_id());
    assert!(left.jump_to(100.));
    assert_eq!(right.offset(), 0.);
    let completion = tracker.animate_to_completion(100., Duration::from_millis(100), Curve::Linear);
    harness.frame(16);
    harness.frame(66);
    assert_eq!((left.offset(), right.offset()), (100., 50.));
    assert!(!completion.is_complete());
    harness.frame(116);
    assert_eq!((left.offset(), right.offset()), (100., 100.));
    assert!(completion.is_complete());
}

#[test]
fn a_view_attached_in_the_first_start_joins_drives_but_not_jumps() {
    use incular_widgets::{NotificationListener, ScrollNotificationType};
    use std::cell::RefCell;

    #[derive(Clone, Copy, Debug)]
    enum Command {
        Jump,
        ZeroDuration,
        Animate,
        AnimateWithCompletion,
    }

    fn entries() -> ListView {
        ListView::builder(40, |_| Widget::box_(Size::new(800., 50.), Color::WHITE)).item_extent(50.)
    }

    for command in [
        Command::Jump,
        Command::ZeroDuration,
        Command::Animate,
        Command::AnimateWithCompletion,
    ] {
        let tracker = TrackingScrollController::new();
        let first = tracker.create_position();
        let second = tracker.create_position();
        let second_starts = Rc::new(Cell::new(0));
        let second_view = NotificationListener::new(entries().controller(second.clone()))
            .on_notification({
                let second_starts = second_starts.clone();
                move |notice| {
                    if notice.kind == ScrollNotificationType::Start {
                        second_starts.set(second_starts.get() + 1);
                    }
                    false
                }
            });
        let mounted_second = Rc::new(RefCell::new(None::<Harness>));
        let view =
            NotificationListener::new(entries().controller(first.clone())).on_notification({
                let mounted_second = mounted_second.clone();
                move |notice| {
                    if notice.kind == ScrollNotificationType::Start
                        && mounted_second.borrow().is_none()
                    {
                        let next = Harness::new(second_view.clone());
                        *mounted_second.borrow_mut() = Some(next);
                    }
                    false
                }
            });
        let mut first_view = Harness::new(view);
        assert_eq!(tracker.positions().len(), 1);

        let duration = Duration::from_millis(100);
        let completion = match command {
            Command::Jump => {
                assert_eq!(tracker.try_jump_to(150.), Ok(true));
                None
            }
            Command::ZeroDuration => {
                assert_eq!(
                    tracker.try_animate_to(150., Duration::ZERO, Curve::Linear),
                    Ok(true)
                );
                None
            }
            Command::Animate => {
                assert_eq!(
                    tracker.try_animate_to(150., duration, Curve::Linear),
                    Ok(true)
                );
                None
            }
            Command::AnimateWithCompletion => {
                Some(tracker.animate_to_completion(150., duration, Curve::Linear))
            }
        };
        assert_eq!(tracker.positions().len(), 2, "{command:?}");
        let mut second_view = mounted_second.borrow_mut().take().unwrap();
        if matches!(command, Command::Jump | Command::ZeroDuration) {
            assert_eq!(first.offset(), 150.);
            // A newly mounted tracking view can inherit the most recent
            // offset, but the immediate command must not dispatch a Start
            // or drive to it.
            let inherited = second.offset();
            first_view.frame(100);
            second_view.frame(100);
            assert_eq!(second.offset(), inherited);
            assert_eq!(second_starts.get(), 0, "{command:?}");
            continue;
        }

        assert_eq!(second_starts.get(), 1, "{command:?}");
        first_view.frame(0);
        second_view.frame(0);
        first_view.frame(50);
        second_view.frame(50);
        assert_eq!(first.offset(), 75.);
        assert_eq!(second.offset(), 75.);
        first_view.frame(101);
        if let Some(completion) = &completion {
            assert!(!completion.is_complete());
        }
        second_view.frame(101);
        assert_eq!(first.offset(), 150.);
        assert_eq!(second.offset(), 150.);
        if let Some(completion) = completion {
            assert!(completion.is_complete());
        }
    }
}

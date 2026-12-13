//! The post-frame page anchor from Flutter 3.50.0 scroll_activity_test.dart:128.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_animation::scheduler::add_post_frame_callback;
use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::{Runtime, Signal};
use incular_scroll::ScrollNotificationType;
use incular_widgets::{
    Builder, Center, Column, Directionality, Expanded, GestureDetector, HitTestBehavior,
    NotificationListener, PageController, PageView, RawPointerEvent, Widget,
};

struct Carousel {
    controller: PageController,
    requested: RefCell<Vec<u8>>,
    applied: Signal<Vec<u8>>,
    current: Cell<usize>,
    next: Cell<u8>,
    jumping: Cell<bool>,
}

impl Carousel {
    fn new() -> Rc<Self> {
        let first = vec![1, 2, 3, 4, 5, 100];
        Rc::new(Self {
            controller: PageController::new(),
            requested: RefCell::new(first.clone()),
            applied: Signal::new(first),
            current: Cell::new(0),
            next: Cell::new(6),
            jumping: Cell::new(false),
        })
    }

    fn insert(self: &Rc<Self>) {
        let inserted = self.next.get();
        self.next.set(inserted + 1);
        self.requested.borrow_mut().insert(1, inserted);
        if self.jumping.get() {
            return;
        }
        let index = self.current.get();
        let anchor = self.applied.get()[index];
        let next = self
            .requested
            .borrow()
            .iter()
            .position(|&item| item == anchor)
            .unwrap();
        if next == index {
            self.applied.set(self.requested.borrow().clone());
            return;
        }
        self.jumping.set(true);
        let s = self.clone();
        add_post_frame_callback(move |_| {
            s.applied.set(s.requested.borrow().clone());
            s.current.set(next);
            assert!(s.controller.jump_to_page(next));
            add_post_frame_callback(move |_| s.jumping.set(false));
        });
    }

    fn contents(self: &Rc<Self>) -> Widget {
        let current = self.clone();
        let viewport = Builder::new(move |_| {
            let children = current.applied.get();
            let view = PageView::builder(children.len(), move |index| {
                let id = children[index];
                let marker: Widget =
                    Center::new(Widget::box_(Size::new(200., 60.), color(id))).into();
                if id == 100 {
                    marker
                } else {
                    marker.with_key(u64::from(id))
                }
            })
            .controller(current.controller.clone());
            let current = current.clone();
            Widget::from(
                NotificationListener::new(view).on_notification(move |event| {
                    if event.kind == ScrollNotificationType::Update && !current.jumping.get() {
                        current
                            .current
                            .set(current.controller.page().unwrap().round() as usize);
                    }
                    true
                }),
            )
        });
        let insert = self.clone();
        let button = GestureDetector::new(Widget::box_(Size::new(800., 48.), Color::WHITE))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || insert.insert());
        Directionality::new(
            TextDirection::Ltr,
            Column::new([Widget::from(Expanded::new(viewport)), button.into()]),
        )
        .into()
    }
}

fn color(id: u8) -> Color {
    Color::rgba(id, 121, 83, 255)
}

fn show(runtime: &mut Runtime, now: Instant, expected: u8) {
    let (paint, _) = runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
    let visible: Vec<_> = paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color: shade, .. } => (1..=100).find(|&id| color(id) == *shade),
            _ => None,
        })
        .collect();
    assert_eq!(visible, [expected]);
}

fn touch(runtime: &mut Runtime, id: u64, phase: PointerPhase, point: Offset, now: Instant) {
    let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
        id,
        0,
        PointerDeviceKind::Touch,
        if phase == PointerPhase::Up {
            0
        } else {
            PRIMARY_POINTER_BUTTON
        },
        point,
        phase,
        now,
    ));
}

#[test]
fn inserting_pages_can_keep_the_current_end_page_through_a_post_frame_jump() {
    enum Action {
        Forward,
        Back,
        Insert,
    }
    use Action::{Back, Forward, Insert};
    use PointerPhase::{Down, Move, Up};
    let carousel = Carousel::new();
    let mut runtime = Runtime::new(carousel.contents()).unwrap();
    let mut now = Instant::now();
    show(&mut runtime, now, 1);
    for (step, (action, expected)) in [
        (Forward, 2),
        (Forward, 3),
        (Forward, 4),
        (Forward, 5),
        (Forward, 100),
        (Insert, 100),
        (Insert, 100),
        (Back, 5),
        (Back, 4),
        (Insert, 4),
        (Back, 3),
        (Back, 2),
        (Back, 6),
        (Back, 7),
        (Back, 8),
        (Back, 1),
        (Insert, 1),
        (Forward, 9),
    ]
    .into_iter()
    .enumerate()
    {
        let pointer = step as u64 + 1;
        match action {
            Forward | Back => {
                let origin = Offset::new(400., 276.);
                let end = origin
                    + Offset::new(
                        if matches!(action, Forward) {
                            -800.
                        } else {
                            800.
                        },
                        0.,
                    );
                touch(&mut runtime, pointer, Down, origin, now);
                touch(
                    &mut runtime,
                    pointer,
                    Move,
                    end,
                    now + Duration::from_secs(1),
                );
                touch(&mut runtime, pointer, Up, end, now + Duration::from_secs(2));
                now += Duration::from_secs(2);
            }
            Insert => {
                let at = Offset::new(400., 576.);
                touch(&mut runtime, pointer, Down, at, now);
                touch(
                    &mut runtime,
                    pointer,
                    Up,
                    at,
                    now + Duration::from_millis(1),
                );
            }
        }
        now += Duration::from_millis(16);
        show(&mut runtime, now, expected);
    }
}

//! Mounted two-position custom drive fixture for Flutter 3.50.0 linked_scroll_view_test.dart.
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{
    ActivityId, ActivityOrigin, OwnedActivity, ScrollController, ScrollDelta, ScrollDriveDelegate,
    ScrollPhysics,
};
use incular_widgets::{
    Center, Column, Directionality, Expanded, ListView, Padding, RawPointerEvent, SizedBox, Text,
    Widget,
};

struct Links {
    positions: [ScrollController; 2],
    borrowed: RefCell<[Option<(ActivityId, OwnedActivity)>; 2]>,
}

impl Links {
    fn new() -> Rc<Self> {
        let links = Rc::new(Self {
            positions: [ScrollController::new(), ScrollController::new()],
            borrowed: RefCell::new([None, None]),
        });
        for side in 0..2 {
            links.positions[side].set_drive_delegate(Some(Rc::new(Position {
                links: Rc::downgrade(&links),
                side,
            })));
        }
        links
    }

    fn sweep(&self) {
        for target in 0..2 {
            let retired = {
                let mut borrowed = self.borrowed.borrow_mut();
                if borrowed[target].as_ref().is_some_and(|(driver, activity)| {
                    !activity.is_current()
                        || self.positions[1 - target].current_activity_id() != Some(*driver)
                }) {
                    borrowed[target].take()
                } else {
                    None
                }
            };
            drop(retired);
        }
    }

    fn use_peer(&self, driver: usize, generation: ActivityId) {
        let target = 1 - driver;
        if self.borrowed.borrow()[target]
            .as_ref()
            .is_some_and(|(current, activity)| *current == generation && activity.is_current())
        {
            return;
        }
        let activity = self.positions[target].start_owned_activity(ActivityOrigin::External);
        self.borrowed.borrow_mut()[target] = Some((generation, activity));
    }
}

struct Position {
    links: Weak<Links>,
    side: usize,
}

impl ScrollDriveDelegate for Position {
    fn apply_user_drag(
        &self,
        controller: &ScrollController,
        physics: ScrollPhysics,
        delta: f32,
    ) -> ScrollDelta {
        let Some(links) = self.links.upgrade() else {
            return controller.apply_physics(physics, delta);
        };
        let peer = &links.positions[1 - self.side];
        let goes_to_peer = if self.side == 0 {
            delta > 0.
        } else {
            delta < 0.
        };
        if !goes_to_peer || !peer.has_clients() {
            return controller.apply_physics(physics, delta);
        }
        let offset = controller.offset();
        let local_delta =
            (offset + delta).clamp(controller.min_offset(), controller.max_offset()) - offset;
        let local = controller.apply_physics(physics, local_delta);
        let remainder = delta - local.consumed;
        if remainder == 0. {
            return local;
        }
        if let Some(generation) = controller.current_activity_id() {
            links.use_peer(self.side, generation);
        }
        let relayed = peer.apply_physics(physics, remainder);
        ScrollDelta {
            position: local.position,
            consumed: local.consumed + relayed.consumed,
            unconsumed: relayed.unconsumed,
            overscroll: relayed.overscroll,
            accepted: local.accepted || relayed.accepted,
        }
    }
}

const TITLES: [[&str; 4]; 2] = [["A", "B", "C", "D"], ["1", "2", "3", "4"]];

struct Scene {
    runtime: Runtime,
    links: Rc<Links>,
    start: Instant,
    micros: u64,
    touches: [Offset; 2],
}

impl Scene {
    fn new() -> Self {
        let links = Links::new();
        let children = (0..2).map(|side| {
            let rows = TITLES[side].iter().map(|title| {
                Widget::from(Padding::all(
                    8.,
                    SizedBox::new()
                        .height(250.)
                        .child(Center::new(Text::new(format!("Hello {title}")))),
                ))
                .with_key(*title)
            });
            Expanded::new(
                ListView::new(rows)
                    .controller(links.positions[side].clone())
                    .physics(ScrollPhysics::clamping()),
            )
        });
        let runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, Column::new(children)).into())
                .unwrap();
        let mut scene = Self {
            runtime,
            links,
            start: Instant::now(),
            micros: 0,
            touches: [Offset::ZERO; 2],
        };
        scene.frame(0);
        for position in &scene.links.positions {
            assert!(position.has_clients());
            assert_eq!(position.max_offset(), 764.);
        }
        scene
    }

    fn frame(&mut self, millis: u64) {
        self.micros += millis * 1_000;
        self.links.sweep();
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                self.start + Duration::from_micros(self.micros),
            )
            .unwrap();
        self.links.sweep();
    }

    fn input(&mut self, side: usize, phase: PointerPhase, advance_micros: u64) {
        self.micros += advance_micros;
        let id = side as u64 + 1;
        self.runtime.handle_raw_pointer_event(RawPointerEvent::new(
            id,
            id,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            self.touches[side],
            phase,
            self.start + Duration::from_micros(self.micros),
        ));
    }

    fn down(&mut self, side: usize, y: f32) {
        self.touches[side] = Offset::new(if side == 0 { 200. } else { 600. }, y);
        self.input(side, PointerPhase::Down, 100);
    }

    fn move_by(&mut self, side: usize, dy: f32, advance_micros: u64) {
        self.touches[side].y += dy;
        self.input(side, PointerPhase::Move, advance_micros);
    }

    fn drag(&mut self, side: usize, dy: f32) {
        self.down(side, side as f32 * 300. + 150.);
        self.move_by(side, dy, 100_000);
        self.input(side, PointerPhase::Up, 100_000);
        self.frame(2_000);
    }

    fn visible(&self, side: usize) -> String {
        let top = side as f32 * 300.;
        TITLES[side]
            .into_iter()
            .filter(|&label| {
                self.runtime
                    .tree()
                    .element_with_key(&label.into())
                    .and_then(|id| self.runtime.tree().element_bounds(id))
                    .is_some_and(|bounds| {
                        bounds.origin.y < top + 300. && bounds.origin.y + bounds.size.height > top
                    })
            })
            .collect::<String>()
    }

    fn check(&self, offsets: [f32; 2], visible: [&str; 2]) {
        let actual = self
            .links
            .positions
            .each_ref()
            .map(ScrollController::offset);
        assert_eq!(
            actual,
            offsets,
            "visible rows: {:?}",
            [self.visible(0), self.visible(1)]
        );
        assert_eq!([self.visible(0), self.visible(1)], visible);
    }
}

#[test]
fn chained_drag_overflows_only_in_the_linked_direction_and_ballistic_stays_local() {
    let mut scene = Scene::new();
    scene.check([0., 0.], ["AB", "12"]);
    scene.down(0, 133.);
    for _ in 0..10 {
        scene.move_by(0, -5., 500);
    }
    scene.input(0, PointerPhase::Up, 500);
    for _ in 0..70 {
        scene.frame(16);
        if !scene.runtime.frame_requested() {
            break;
        }
    }
    scene.frame(2_000);
    scene.check([764., 0.], ["CD", "12"]);
    for (side, delta, offsets, labels) in [
        (0, -10_000., [764., 764.], ["CD", "34"]),
        (0, -10_000., [764., 764.], ["CD", "34"]),
        (1, -10_000., [764., 764.], ["CD", "34"]),
        (0, 10_000., [0., 764.], ["AB", "34"]),
        (0, 10_000., [0., 764.], ["AB", "34"]),
        (0, -10_000., [764., 764.], ["CD", "34"]),
        (1, 10_000., [0., 0.], ["AB", "12"]),
        (1, 10_000., [0., 0.], ["AB", "12"]),
        (1, -10_000., [0., 764.], ["AB", "34"]),
    ] {
        scene.drag(side, delta);
        scene.check(offsets, labels);
    }
}

#[test]
fn simultaneous_contacts_scroll_independently_until_one_links_to_the_other() {
    let mut scene = Scene::new();
    scene.check([0., 0.], ["AB", "12"]);
    scene.down(0, 150.);
    scene.down(1, 450.);
    scene.frame(1_000);
    for (moves, offsets, visible) in [
        ([(0, -270.), (0, 0.)], [270., 0.], ["BC", "12"]),
        ([(1, -270.), (0, 0.)], [270., 270.], ["BC", "23"]),
        ([(0, -270.), (1, -270.)], [540., 540.], ["CD", "34"]),
        ([(0, 270.), (1, 270.)], [270., 270.], ["BC", "23"]),
        ([(1, 270.), (0, 0.)], [270., 0.], ["BC", "12"]),
        ([(1, 50.), (0, 0.)], [220., 0.], ["AB", "12"]),
        ([(1, 50.), (0, 0.)], [170., 0.], ["AB", "12"]),
        ([(1, 50.), (0, 0.)], [120., 0.], ["AB", "12"]),
        ([(0, -270.), (0, 0.)], [120., 0.], ["AB", "12"]),
    ] {
        for (side, delta) in moves {
            if delta != 0. {
                scene.move_by(side, delta, 100);
            }
        }
        scene.frame(1_000);
        scene.check(offsets, visible);
    }
    scene.input(0, PointerPhase::Up, 100);
    scene.input(1, PointerPhase::Up, 100);
    scene.frame(1_000);
    assert!(scene.links.borrowed.borrow().iter().all(Option::is_none));
}

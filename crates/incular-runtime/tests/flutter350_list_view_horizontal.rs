//! Pinned horizontal ListView direction, cross-axis rejection and edge bounce.
#[path = "../../incular-widgets/tests/common/visible.rs"]
mod visible;

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_scroll::ScrollPhysics;
use incular_widgets::{Center, Directionality, ListView, ScrollController, SizedBox, Widget};
use std::time::Duration;

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const SECOND: Duration = Duration::from_secs(1);
const ITEM: f32 = 290.;

fn tile(index: u64) -> Color {
    Color::rgba(index as u8, 119, 211, 255)
}

struct Fixture {
    runtime: Runtime,
    scroll: ScrollController,
    mirrored: bool,
    time: Instant,
    next_pointer: u64,
}

impl Fixture {
    fn scene(direction: TextDirection, reverse: bool, scroll: &ScrollController) -> Widget {
        let rows = (0..6).map(|i| Widget::box_(Size::new(ITEM, 50.), tile(i)).with_key(i));
        let list = ListView::new(rows)
            .item_extent(ITEM)
            .scroll_direction(Axis::Horizontal)
            .reverse(reverse)
            .physics(ScrollPhysics::BOUNCING)
            .controller(scroll.clone());
        Directionality::new(
            direction,
            Center::new(SizedBox::new().height(50.).child(list)),
        )
        .into()
    }

    fn new(direction: TextDirection, reverse: bool) -> Self {
        let scroll = ScrollController::new();
        Self {
            runtime: Runtime::new(Self::scene(direction, reverse, &scroll)).unwrap(),
            scroll,
            mirrored: reverse ^ (direction == TextDirection::Rtl),
            time: Instant::now(),
            next_pointer: 1,
        }
    }

    fn bounds(&self, row: u64) -> Rect {
        let tree = self.runtime.tree();
        tree.element_bounds(tree.element_with_key(&row.into()).unwrap())
            .unwrap()
    }

    fn check(&mut self, elapsed: Duration, rows: &[u64]) {
        self.time += elapsed;
        let (paint, _) = self
            .runtime
            .run_frame_at(Constraints::tight(VIEW), self.time)
            .unwrap();
        let mut painted: Vec<_> = visible::visible(&paint)
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } => (0..6).find(|&row| tile(row) == *color),
                _ => None,
            })
            .collect();
        painted.sort_unstable();
        assert_eq!(painted, rows, "at offset {}", self.scroll.offset());
        for &row in rows {
            let offset = self.scroll.offset();
            let left = if self.mirrored {
                800. - (row + 1) as f32 * ITEM + offset
            } else {
                row as f32 * ITEM - offset
            };
            let actual = self.bounds(row);
            assert!(
                (actual.origin.x - left).abs() < 0.001,
                "row {row}: {actual:?}"
            );
            assert_eq!(actual.origin.y, 275.);
            assert_eq!(actual.size, Size::new(ITEM, 50.));
        }
    }

    fn expect_offset(&self, expected: f32) {
        let actual = self.scroll.offset();
        assert!(
            (actual - expected).abs() < 0.001,
            "expected offset {expected}, got {actual}"
        );
    }

    fn drag(&mut self, row: u64, dx: f32, dy: f32) {
        let pointer = self.next_pointer;
        self.next_pointer += 1;
        let rect = self.bounds(row);
        let from = Offset::new(rect.origin.x + ITEM / 2., rect.origin.y + 25.);
        assert!(from.x > 0. && from.x < 800., "row {row} center is {from:?}");
        let sign = if self.mirrored { 1. } else { -1. };
        let to = Offset::new(from.x + dx * sign, from.y + dy * sign);
        for (phase, point) in [
            (PointerPhase::Down, from),
            (PointerPhase::Move, to),
            (PointerPhase::Up, to),
        ] {
            let _ = self.runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer,
                    device: 0,
                    kind: PointerDeviceKind::Touch,
                    buttons: if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                    sample: PointerSampleMetadata::default(),
                    phase,
                    position: point,
                },
                self.time,
            );
        }
    }
}

fn verify(direction: TextDirection, reverse: bool) {
    let mut f = Fixture::new(direction, reverse);
    f.check(SECOND, &[0, 1, 2]);
    f.expect_offset(0.);
    f.drag(if f.mirrored { 0 } else { 1 }, 300., 0.);
    f.check(SECOND, &[1, 2, 3]);
    f.expect_offset(300.);
    f.check(SECOND, &[1, 2, 3]);
    f.drag(if f.mirrored { 2 } else { 3 }, 290., 0.);
    f.check(SECOND, &[2, 3, 4]);
    f.expect_offset(590.);
    f.check(SECOND, &[2, 3, 4]);
    f.drag(if f.mirrored { 2 } else { 3 }, 0., 290.);
    f.check(SECOND, &[2, 3, 4]);
    f.expect_offset(590.);
    f.check(SECOND, &[2, 3, 4]);
    f.drag(3, 290., 0.);
    f.check(SECOND, &[3, 4, 5]);
    f.expect_offset(880.);
    f.check(SECOND, &[3, 4, 5]);
    f.drag(if f.mirrored { 4 } else { 3 }, 522., 0.);
    f.check(Duration::ZERO, &[4, 5]);
    assert!(f.scroll.offset() > 1160.);
    f.check(SECOND, &[3, 4, 5]);
    f.expect_offset(940.);

    if !f.mirrored {
        let root = f.runtime.tree().root().unwrap();
        f.runtime
            .schedule_update(root, Directionality::new(direction, SizedBox::new()).into())
            .unwrap();
        f.runtime
            .run_frame_at(Constraints::tight(VIEW), f.time)
            .unwrap();
        assert!(!f.scroll.has_clients());
        f.scroll = ScrollController::new();
        f.runtime
            .schedule_update(root, Fixture::scene(direction, reverse, &f.scroll))
            .unwrap();
        f.check(SECOND, &[0, 1, 2]);
        f.drag(2, 280., 0.);
        f.check(SECOND, &[0, 1, 2, 3]);
        f.expect_offset(280.);
        f.check(SECOND, &[0, 1, 2, 3]);
        f.drag(2, 290., 0.);
        f.check(SECOND, &[1, 2, 3, 4]);
        f.expect_offset(570.);
    }
}

#[test]
fn horizontal_ltr_normal_bounces_at_the_trailing_edge() {
    verify(TextDirection::Ltr, false);
}

#[test]
fn horizontal_ltr_reversed_bounces_at_the_trailing_edge() {
    verify(TextDirection::Ltr, true);
}

#[test]
fn horizontal_rtl_normal_bounces_at_the_trailing_edge() {
    verify(TextDirection::Rtl, false);
}

#[test]
fn horizontal_rtl_reversed_bounces_at_the_trailing_edge() {
    verify(TextDirection::Rtl, true);
}

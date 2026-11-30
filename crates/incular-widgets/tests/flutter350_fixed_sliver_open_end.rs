//! An unknown-length fixed sliver learns its bound only as layout reaches it.
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::ScrollController;
use incular_widgets::{
    Center, CustomScrollView, Directionality, Sliver, SliverFixedExtentList, Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn row(index: usize) -> Key {
    Key::Value(333_000 + index as u64)
}

struct Trial {
    tree: WidgetTree,
    controller: ScrollController,
    calls: Rc<RefCell<Vec<usize>>>,
    start: Instant,
}

impl Trial {
    fn new() -> Self {
        let controller = ScrollController::new().with_initial_scroll_offset(600.);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let sliver = SliverFixedExtentList::builder(200., None, {
            let calls = calls.clone();
            move |index| {
                calls.borrow_mut().push(index);
                (index <= 6).then(|| {
                    Widget::from(Center::new(Text::new(format!("Page {index}"))))
                        .with_key(row(index))
                })
            }
        });
        let view = CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>])
            .controller(controller.clone())
            .cache_extent(0.);
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, view).into())
            .unwrap();
        let mut trial = Self {
            tree,
            controller,
            calls,
            start: Instant::now(),
        };
        assert!(!trial.frame(0));
        assert_eq!(trial.controller.offset(), 600.);
        // The first provisional pass samples the initial unbound viewport
        // and the next pass materializes the requested 600 px window.
        assert_eq!(trial.calls.borrow().as_slice(), &[0, 1, 2, 3, 4, 5]);
        assert!(trial.controller.max_offset() > 1600.);
        assert!(trial.tree.element_with_key(&row(0)).is_none());
        assert!(trial.tree.element_with_key(&row(6)).is_none());
        trial
    }

    fn frame(&mut self, ms: u64) -> bool {
        let now = self.start + Duration::from_millis(ms);
        let active = self.tree.pump_scroll_flings(now, false);
        self.tree.layout(Constraints::tight(VIEW)).unwrap();
        self.tree.update_compositor(now).unwrap();
        active
    }

    fn drag(&mut self, pixels: f32) {
        let element = self.tree.element_with_key(&row(5)).unwrap();
        let bounds = self.tree.element_bounds(element).unwrap();
        let y = bounds.origin.y + bounds.size.height / 2.;
        for (phase, point, ms) in [
            (PointerPhase::Down, y, 0),
            (PointerPhase::Move, y - 20., 0),
            (PointerPhase::Move, y - pixels, 0),
            (PointerPhase::Up, y - pixels, 400),
        ] {
            self.tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: 1,
                    phase,
                    position: Offset::new(400., point),
                    time: self.start + Duration::from_millis(ms),
                },
            );
        }
    }

    fn check_final_layout(&self) {
        assert_eq!(self.controller.offset(), 800.);
        assert_eq!(self.controller.max_offset(), 800.);
        assert!(self.tree.element_with_key(&row(0)).is_none());
        let final_row = self.tree.element_with_key(&row(6)).unwrap();
        let bounds = self.tree.element_bounds(final_row).unwrap();
        assert_eq!(bounds.origin.y, 400.);
    }
}

#[test]
fn unknown_fixed_list_corrects_a_fast_far_drag_before_it_paints() {
    let mut trial = Trial::new();
    trial.drag(1000.);
    assert_eq!(trial.controller.offset(), 1600.);
    trial.frame(416);
    trial.check_final_layout();
    assert!(!trial.frame(516));
    trial.check_final_layout();
}

#[test]
fn a_small_open_end_overshoot_settles_at_the_discovered_bound() {
    let mut trial = Trial::new();
    trial.drag(210.);
    assert_eq!(trial.controller.offset(), 810.);
    for ms in (416..=1416).step_by(16) {
        if !trial.frame(ms) {
            break;
        }
    }
    trial.check_final_layout();
}

#[test]
fn finding_the_end_after_a_large_jump_does_not_build_the_skipped_prefix() {
    let mut trial = Trial::new();
    trial.calls.borrow_mut().clear();
    assert!(trial.controller.jump_to(100_000_000.));
    trial.frame(16);
    trial.check_final_layout();
    let calls = trial.calls.borrow();
    assert!(calls.len() <= 36, "too many index probes: {calls:?}");
    assert!(calls.iter().any(|&index| index > 1000));
    assert_eq!(calls.iter().filter(|&&index| index < 3).count(), 0);
}

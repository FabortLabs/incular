//! Supported delegate invalidation at Flutter's four layout mutation boundaries.
use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomSingleChildLayout, LayoutRelayout, Row, SingleChildLayoutDelegate, SizedBox, Widget,
};

struct Probe {
    relayout: LayoutRelayout,
    x: Rc<Cell<f32>>,
    layouts: Rc<Cell<usize>>,
    after: Option<Rc<dyn Fn()>>,
    child_side: f32,
}

impl SingleChildLayoutDelegate for Probe {
    fn relayout(&self) -> Option<LayoutRelayout> {
        Some(self.relayout.clone())
    }

    fn get_constraints_for_child(&self, _: Constraints) -> Constraints {
        Constraints::tight(Size::new(self.child_side, self.child_side))
    }

    fn get_position_for_child(&self, _: Size, _: Size) -> Offset {
        self.layouts.set(self.layouts.get() + 1);
        let offset = Offset::new(self.x.get(), 0.);
        if let Some(after) = &self.after {
            after();
        }
        offset
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug)]
enum Mutation {
    SelfDirty,
    Sibling,
    Descendant,
    OutOfBand,
}

fn layout_mutation(mutation: Mutation) {
    let x = Rc::new(Cell::new(0.));
    let target_calls = Rc::new(Cell::new(0));
    let mutator_calls = Rc::new(Cell::new(0));
    let armed = Rc::new(Cell::new(false));
    let target_signal = LayoutRelayout::default();
    let mutator_signal = LayoutRelayout::default();
    let notify: Rc<dyn Fn()> = {
        let target_signal = target_signal.clone();
        let x = x.clone();
        let armed = armed.clone();
        Rc::new(move || {
            if armed.replace(false) {
                x.set(12.);
                target_signal.notify();
            }
        })
    };

    let target_now = matches!(mutation, Mutation::SelfDirty);
    let target = Widget::from(CustomSingleChildLayout::new(
        Probe {
            relayout: target_signal.clone(),
            x,
            layouts: target_calls.clone(),
            after: target_now.then(|| notify.clone()),
            child_side: 10.,
        },
        Widget::box_(Size::new(10., 10.), Color::WHITE).with_key("moving leaf"),
    ));
    let mutator = |child, child_side| {
        Widget::from(CustomSingleChildLayout::new(
            Probe {
                relayout: mutator_signal.clone(),
                x: Rc::default(),
                layouts: mutator_calls.clone(),
                after: Some(notify.clone()),
                child_side,
            },
            child,
        ))
    };
    let row = |target, mutator| {
        Row::new([
            Widget::from(SizedBox::square(40.).child(target)),
            Widget::from(SizedBox::square(40.).child(mutator)),
        ])
        .text_direction(TextDirection::Ltr)
        .into()
    };
    let neighbor = || Widget::box_(Size::new(10., 10.), Color::BLACK);
    let scene = match mutation {
        Mutation::SelfDirty => Widget::from(SizedBox::square(40.).child(target)),
        Mutation::Sibling => row(target, mutator(neighbor(), 10.)),
        Mutation::Descendant => Widget::from(SizedBox::square(40.).child(mutator(target, 30.))),
        Mutation::OutOfBand => row(
            Widget::from(SizedBox::square(30.).child(target)),
            mutator(neighbor(), 10.),
        ),
    };
    let mut runtime = Runtime::new(scene).unwrap();
    let view = Constraints::tight(Size::new(140., 60.));
    let start = Instant::now();
    let frame = |runtime: &mut Runtime, n: u64| {
        runtime
            .run_frame_at(view, start + Duration::from_millis(n * 16))
            .unwrap()
            .1
    };
    let leaf = |runtime: &Runtime| {
        runtime
            .tree()
            .element_with_key(&"moving leaf".into())
            .unwrap()
    };
    frame(&mut runtime, 0);
    let id = leaf(&runtime);
    let initial = runtime.tree().element_bounds(id).unwrap();
    assert_eq!(target_calls.get(), 1, "{mutation:?}");
    armed.set(true);
    if target_now {
        target_signal.notify();
    } else {
        mutator_signal.notify();
    }

    let changed = frame(&mut runtime, 1);
    assert!(!armed.get(), "the callback did not run: {mutation:?}");
    assert_eq!(
        runtime.tree().element_bounds(id),
        Some(initial),
        "{mutation:?}"
    );
    assert_eq!(
        target_calls.get(),
        1 + usize::from(target_now),
        "{mutation:?}"
    );
    assert!(
        changed.requested_another_frame,
        "the notification must schedule a fresh frame: {mutation:?}"
    );

    let settled = frame(&mut runtime, 2);
    assert_eq!(leaf(&runtime), id, "{mutation:?}");
    let moved = runtime.tree().element_bounds(id).unwrap();
    assert_eq!(
        moved.origin - initial.origin,
        Offset::new(12., 0.),
        "{mutation:?}"
    );
    assert_eq!(moved.size, initial.size, "{mutation:?}");
    let settled_calls = 2 + usize::from(target_now);
    assert_eq!(target_calls.get(), settled_calls, "{mutation:?}");
    let settled_mutator_calls = match mutation {
        Mutation::SelfDirty => 0,
        // The parent reads the child's size in its layout, so the
        // descendant case legitimately reruns the parent once.
        Mutation::Descendant => 3,
        Mutation::Sibling | Mutation::OutOfBand => 2,
    };
    assert_eq!(mutator_calls.get(), settled_mutator_calls, "{mutation:?}");
    assert!(
        !settled.requested_another_frame,
        "{mutation:?} went on requesting layout"
    );
    let idle = frame(&mut runtime, 3);
    assert_eq!(target_calls.get(), settled_calls, "{mutation:?}");
    assert_eq!(mutator_calls.get(), settled_mutator_calls, "{mutation:?}");
    assert!(
        !idle.requested_another_frame,
        "{mutation:?} did work on an idle frame"
    );
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn a_delegate_requesting_its_own_relayout_during_layout_waits_for_the_next_frame() {
    layout_mutation(Mutation::SelfDirty);
}

#[test]
fn a_sibling_relayout_request_during_layout_waits_for_the_next_frame() {
    layout_mutation(Mutation::Sibling);
}

#[test]
fn a_parent_requesting_descendant_relayout_during_layout_waits_for_the_next_frame() {
    layout_mutation(Mutation::Descendant);
}

#[test]
fn an_independent_layout_boundary_receives_a_request_on_the_next_frame() {
    layout_mutation(Mutation::OutOfBand);
}

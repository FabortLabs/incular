//! Retained Stack child order after direct, stateless and stateful updates.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, ValueNotifier};
use incular_rendering::{Brush, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    BoxDecoration, Builder, DecoratedBox, Directionality, SizedBox, Stack, Widget,
};

const A: Color = Color::rgba(255, 0, 0, 255);
const B: Color = Color::rgba(0, 255, 0, 255);
const C: Color = Color::rgba(0, 0, 255, 255);

fn box_(color: Color) -> Widget {
    DecoratedBox::empty()
        .decoration(BoxDecoration::new().color(color))
        .child(SizedBox::square(20.))
        .into()
}

fn stack(children: impl IntoIterator<Item = Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Stack::new(children)).into()
}

fn ordered_paint(runtime: &mut Runtime, expected: &[Color]) {
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let colors = paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. }
            | PaintCommand::HardEdgeRect { color, .. }
            | PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } if [A, B, C].contains(color) => Some(*color),
            PaintCommand::Border { .. } => panic!("a solid fill cannot draw a border"),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(colors, expected);
    runtime.tree().verify_invariants().unwrap();
}

fn update(runtime: &mut Runtime, children: impl IntoIterator<Item = Widget>, expected: &[Color]) {
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, stack(children)).unwrap();
    ordered_paint(runtime, expected);
}

#[test]
fn direct_children_insert_remove_and_reorder_by_their_current_slots() {
    let mut runtime = Runtime::new(stack([box_(A), box_(B), box_(C)])).unwrap();
    let a = || box_(A).with_key("a");
    let b = || box_(B).with_key("b");
    ordered_paint(&mut runtime, &[A, B, C]);
    update(&mut runtime, [box_(A), box_(C)], &[A, C]);
    update(&mut runtime, [box_(A), b(), box_(C)], &[A, B, C]);
    update(&mut runtime, [b(), box_(C), a()], &[B, C, A]);
    let a_element = runtime.tree().element_with_key(&"a".into()).unwrap();
    let b_element = runtime.tree().element_with_key(&"b".into()).unwrap();
    update(&mut runtime, [a(), box_(C), b()], &[A, C, B]);
    assert_eq!(
        runtime.tree().element_with_key(&"a".into()),
        Some(a_element)
    );
    assert_eq!(
        runtime.tree().element_with_key(&"b".into()),
        Some(b_element)
    );
    update(&mut runtime, [box_(C)], &[C]);
    update(&mut runtime, [], &[]);
}

fn wrap(color: Color, depth: usize) -> Widget {
    (0..depth).fold(box_(color), |child, _| {
        Builder::new(move |_| child.clone()).into()
    })
}

#[test]
fn stateless_wrapper_depth_and_keyed_swaps_do_not_change_the_stack_paint_order() {
    let mut runtime = Runtime::new(stack([box_(A), box_(B), box_(C)])).unwrap();
    ordered_paint(&mut runtime, &[A, B, C]);
    update(&mut runtime, [box_(A), wrap(B, 1), box_(C)], &[A, B, C]);
    update(&mut runtime, [box_(A), wrap(B, 2), box_(C)], &[A, B, C]);
    update(&mut runtime, [wrap(B, 2), wrap(A, 1), box_(C)], &[B, A, C]);
    update(&mut runtime, [wrap(B, 1), wrap(A, 1), box_(C)], &[B, A, C]);
    let a = || wrap(A, 1).with_key("a");
    let b = || wrap(B, 1).with_key("b");
    update(&mut runtime, [b(), a()], &[B, A]);
    let a_element = runtime.tree().element_with_key(&"a".into()).unwrap();
    let b_element = runtime.tree().element_with_key(&"b".into()).unwrap();
    update(&mut runtime, [a(), b()], &[A, B]);
    assert_eq!(
        runtime.tree().element_with_key(&"a".into()),
        Some(a_element)
    );
    assert_eq!(
        runtime.tree().element_with_key(&"b".into()),
        Some(b_element)
    );
    update(&mut runtime, [], &[]);
}

#[test]
fn flipping_a_stateful_child_updates_paint_and_the_keyed_move_keeps_its_state() {
    let states = Rc::new(RefCell::new(Vec::new()));
    let flip = Widget::with_mounted_value(
        {
            let states = states.clone();
            move || {
                let show_left = ValueNotifier::new(true);
                states.borrow_mut().push(show_left.clone());
                show_left
            }
        },
        |show_left, _| box_(if show_left.value() { A } else { B }),
    );
    let mut runtime = Runtime::new(stack([box_(A), box_(B)])).unwrap();
    ordered_paint(&mut runtime, &[A, B]);
    update(&mut runtime, [flip.clone(), box_(C)], &[A, C]);
    let original = states.borrow()[0].clone();
    original.set_value(false);
    ordered_paint(&mut runtime, &[B, C]);
    update(&mut runtime, [flip.clone()], &[B]);
    original.set_value(true);
    ordered_paint(&mut runtime, &[A]);

    let flip = flip.with_key("flip");
    let c = box_(C).with_key("c");
    update(&mut runtime, [flip.clone()], &[A]);
    update(&mut runtime, [c.clone(), flip.clone()], &[C, A]);
    let element = runtime.tree().element_with_key(&"flip".into()).unwrap();
    let retained = states.borrow()[1].clone();
    retained.set_value(false);
    ordered_paint(&mut runtime, &[C, B]);
    update(&mut runtime, [flip, c], &[B, C]);
    assert_eq!(states.borrow().len(), 2);
    assert_eq!(
        runtime.tree().element_with_key(&"flip".into()),
        Some(element)
    );
}

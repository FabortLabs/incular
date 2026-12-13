//! Exercise both public hit walks, including raw hover dispatch and captures.
use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_gestures::{PointerDeviceKind, RawPointerEvent};
use incular_widgets::{
    Directionality, GestureDetector, ListBody, MouseRegion, Positioned, Stack, Widget, Wrap,
    internal::{ElementId, PointerEvent, TranslationController, WidgetTree},
};
use std::{cell::Cell, rc::Rc, time::Instant};

fn tile() -> Widget {
    Widget::box_(Size::new(10., 10.), Color::WHITE)
}

fn mount(widget: impl Into<Widget>, constraints: Constraints) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).unwrap();
    tree.layout(constraints).unwrap();
    tree
}

fn hit(tree: &WidgetTree, point: Offset) -> Option<ElementId> {
    let target = tree.hit_test(point);
    assert_eq!(tree.pointer_hit_test(point).target(), target, "{point:?}");
    let root = tree.root().unwrap();
    let mut element = tree.element_for_render(target?)?;
    while let Some(parent) = tree.parent(element).filter(|&p| p != root) {
        element = parent;
    }
    Some(element)
}

#[test]
fn list_body_indexes_both_directions_and_axes() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let constraints = if axis.is_horizontal() {
            Constraints::new(0., f32::INFINITY, 10., 10.)
        } else {
            Constraints::new(10., 10., 0., f32::INFINITY)
        };
        for reverse in [false, true] {
            let list = ListBody::new((0..100).map(|_| tile()))
                .main_axis(axis)
                .reverse(reverse);
            let tree = mount(Directionality::new(TextDirection::Ltr, list), constraints);
            let list = tree.children(tree.root().unwrap()).unwrap()[0];
            let children = tree.children(list).unwrap();
            for &child in children {
                let rect = tree.element_bounds(child).unwrap();
                let point = rect.origin + Offset::new(3., 4.);
                assert_eq!(tree.hit_test(point), tree.render_id(child));
                assert_eq!(tree.pointer_hit_test(point).target(), tree.render_id(child));
            }
        }
    }
}

#[test]
fn wraps_match_reverse_walk_after_reflow_and_resize() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let wrap = Wrap::new((0..93).map(|i| {
            Widget::box_(
                Size::new(8. + (i % 7) as f32, 9. + (i % 4) as f32),
                Color::WHITE,
            )
        }))
        .direction(axis)
        .spacing(2.)
        .run_spacing(3.)
        .text_direction(TextDirection::Rtl);
        let mut tree = mount(wrap, Constraints::tight(Size::new(210., 200.)));
        for size in [Size::new(210., 200.), Size::new(175., 170.)] {
            tree.layout(Constraints::tight(size)).unwrap();
            let children = tree.children(tree.root().unwrap()).unwrap();
            let bounds: Vec<_> = children
                .iter()
                .map(|&child| (child, tree.element_bounds(child).unwrap()))
                .collect();
            for (_, rect) in &bounds {
                for dx in [-0.01, 0., 0.01, rect.size.width, rect.size.width - 0.01] {
                    let point = rect.origin + Offset::new(dx, 4.);
                    let expected = bounds
                        .iter()
                        .rev()
                        .find(|(_, r)| {
                            point.x >= r.origin.x
                                && point.x < r.origin.x + r.size.width
                                && point.y >= r.origin.y
                                && point.y < r.origin.y + r.size.height
                        })
                        .map(|&(element, _)| element);
                    assert_eq!(hit(&tree, point), expected, "{point:?}");
                }
            }
        }
    }
}

fn stack(children: impl IntoIterator<Item = Widget>) -> Widget {
    Stack::new(children)
        .text_direction(TextDirection::Ltr)
        .into()
}

fn at(index: usize, child: Widget) -> Widget {
    Positioned::new(child)
        .left((index % 10) as f32 * 10.)
        .top((index / 10) as f32 * 10.)
        .into()
}

fn square() -> Constraints {
    Constraints::tight(Size::new(100., 100.))
}

#[test]
fn shuffled_stack_tracks_reorders_moves_insertions_and_overflow() {
    let translation = TranslationController::new();
    let scene = |count: usize, stride: usize, shift: usize, translated: bool| {
        stack((0..count).map(|i| {
            let slot = (i * stride + shift) % 100;
            let content = if translated && i == count - 1 {
                Widget::translate(translation.clone(), tile())
            } else {
                tile()
            };
            at(slot, content).with_key(((i * stride) % 100) as u64)
        }))
    };
    let mut tree = mount(scene(100, 37, 0, false), square());
    let root = tree.root().unwrap();
    for (count, stride, shift, translated) in [
        (100, 37, 0, false),
        (100, 37, 32, false),
        (65, 13, 2, false),
        (100, 1, 0, true),
    ] {
        tree.update(root, scene(count, stride, shift, translated))
            .unwrap();
        tree.layout(square()).unwrap();
        let children = tree.children(root).unwrap();
        for slot in 0..100 {
            let point = Offset::new(5. + 10. * (slot % 10) as f32, 5. + 10. * (slot / 10) as f32);
            let expected = (0..count)
                .find(|&i| (i * stride + shift) % 100 == slot)
                .map(|i| children[i]);
            assert_eq!(hit(&tree, point), expected);
        }
    }
    // The last positioned child's translated content is now above the
    // first, without a new layout or rebuilding the index.
    translation.set_offset(Offset::new(-90., -90.));
    assert_eq!(
        hit(&tree, Offset::new(5., 5.)),
        Some(tree.children(root).unwrap()[99])
    );
}

#[test]
fn overlapping_regions_keep_front_to_back_hover_and_dense_fallback() {
    for overlap in [2, 20] {
        let entered = Rc::new(Cell::new(0_u32));
        let regions = (0..overlap).map(|i| {
            let entered = entered.clone();
            at(
                0,
                MouseRegion::new(tile())
                    .opaque(i == 0)
                    .on_enter(move |_| entered.set(entered.get() | (1 << i)))
                    .into(),
            )
        });
        let mut tree = mount(
            stack((1..90).map(|i| at(i, tile())).chain(regions)),
            square(),
        );
        let point = Offset::new(5., 5.);
        let _ = tree.dispatch_raw_pointer_in_window(
            7,
            RawPointerEvent::new(
                0,
                1,
                PointerDeviceKind::Mouse,
                0,
                point,
                PointerPhase::Move,
                Instant::now(),
            ),
        );
        assert_eq!(entered.get(), (1 << overlap) - 1);
    }
}

#[test]
fn moving_to_another_indexed_cell_preserves_capture() {
    let wrap = Wrap::new((0..100).map(|_| GestureDetector::new(tile()).on_tap(|| {})))
        .text_direction(TextDirection::Ltr);
    let mut tree = mount(wrap, square());
    let first = tree.children(tree.root().unwrap()).unwrap()[0];
    for (phase, position) in [
        (PointerPhase::Down, Offset::new(5., 5.)),
        (PointerPhase::Move, Offset::new(15., 5.)),
        (PointerPhase::Up, Offset::new(15., 5.)),
    ] {
        let _ = tree.dispatch_gesture_in_window(
            9,
            PointerEvent {
                pointer: 5,
                position,
                phase,
                time: Instant::now(),
            },
        );
        assert_eq!(
            tree.pointer_capture_target(9, 5),
            (phase != PointerPhase::Up).then_some(first)
        );
    }
}

#[test]
fn large_world_origin_does_not_round_a_hit_out_of_the_index() {
    // At 1e8 a float steps by eight. The actual child origin rounds to
    // 1e8 + 8, while subtracting the parent origin first gives local x=8,
    // outside the nominal [5,6) rectangle, even with a one-pixel margin.
    let origin = 100_000_000.;
    let inner = stack(
        (10..90)
            .map(|i| at(i, tile()))
            .chain([
                Positioned::new(Widget::box_(Size::new(1., 10.), Color::BLACK))
                    .left(5.)
                    .top(0.)
                    .into(),
            ]),
    );
    let scene = stack([Positioned::new(inner)
        .left(origin)
        .top(0.)
        .width(100.)
        .height(100.)
        .into()]);
    let tree = mount(scene, Constraints::tight(Size::new(origin + 256., 100.)));
    assert!(hit(&tree, Offset::new(origin + 8., 5.)).is_some());
}

#[test]
fn table_and_overflow_bar_use_physical_cell_positions() {
    use incular_widgets::{OverflowBar, Table};
    let cells = || (0..100).map(|_| tile());
    for (widget, size) in [
        (
            Widget::from(Table::new(10, cells()).text_direction(TextDirection::Rtl)),
            Size::new(100., 100.),
        ),
        (
            Widget::from(OverflowBar::new(cells()).text_direction(TextDirection::Ltr)),
            Size::new(20., 1000.),
        ),
    ] {
        let tree = mount(widget, Constraints::tight(size));
        for &child in tree.children(tree.root().unwrap()).unwrap() {
            let point = tree.element_bounds(child).unwrap().origin + Offset::new(3., 4.);
            assert_eq!(hit(&tree, point), Some(child));
        }
    }
}

#[test]
fn a_full_permutation_of_flow_children_uses_paint_order() {
    use incular_widgets::{Flow, FlowDelegate, FlowPaintingContext};
    struct Reverse;
    impl FlowDelegate for Reverse {
        fn paint_children(&self, ctx: &mut FlowPaintingContext<'_>) {
            for i in (0..ctx.child_count()).rev() {
                ctx.paint_child(i, incular_core::Transform::IDENTITY, 1.);
            }
        }
        fn should_repaint(&self, _: &Self) -> bool {
            false
        }
    }
    let mut tree = mount(
        Flow::new(Reverse, (0..64).map(|_| tile())),
        Constraints::loose(Size::new(100., 100.)),
    );
    let _ = tree.paint();
    let first = tree.children(tree.root().unwrap()).unwrap()[0];
    assert_eq!(hit(&tree, Offset::new(5., 5.)), Some(first));
}

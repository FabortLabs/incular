//! Independent paint, hit-test and semantics assertions for sliver wrappers.
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_rendering::PaintCommand;
use incular_semantics::SemanticActionKind;
use incular_widgets::{
    CustomScrollView, Directionality, GestureDetector, HitTestBehavior, Padding, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverEnsureSemantics, SliverIgnorePointer, SliverList,
    SliverOffstage, SliverOpacity, SliverToBoxAdapter, Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(slivers: impl IntoIterator<Item = Box<dyn Sliver>>) -> Widget {
    Directionality::new(TextDirection::Ltr, CustomScrollView::new(slivers)).into()
}

fn box_sliver(sliver: impl Sliver + 'static) -> Box<dyn Sliver> {
    Box::new(sliver)
}

fn frame(tree: &mut WidgetTree, at: Instant) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(at).unwrap();
    tree.update_semantics();
}

fn labels(tree: &WidgetTree, label: &str) -> usize {
    tree.semantics()
        .iter()
        .filter(|(_, node)| node.label.as_deref() == Some(label))
        .count()
}

fn text_is_painted(tree: &mut WidgetTree) -> bool {
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .any(|op| matches!(op, PaintCommand::GlyphRun { .. }))
}

#[test]
fn an_offstage_sliver_consumes_no_extent_paint_or_semantics_until_reenabled() {
    let row =
        Widget::from(SizedBox::new().height(14.).child(Text::new("a"))).with_key(Key::Value(111));
    let bottom = Widget::from(SizedBox::new().height(4.)).with_key(Key::Value(222));
    let view = |offstage| {
        scene([
            box_sliver(SliverOffstage::new(
                offstage,
                SliverToBoxAdapter::new(row.clone()),
            )),
            box_sliver(SliverToBoxAdapter::new(bottom.clone())),
        ])
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(true)).unwrap();
    let at = Instant::now();
    for (step, (offstage, leading)) in [(true, 0.), (false, 14.), (true, 0.)]
        .into_iter()
        .enumerate()
    {
        if step > 0 {
            tree.update(root, view(offstage)).unwrap();
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        let following = tree.element_with_key(&Key::Value(222)).unwrap();
        assert_eq!(tree.element_bounds(following).unwrap().origin.y, leading);
        assert_eq!(labels(&tree, "a"), usize::from(!offstage));
        assert_eq!(text_is_painted(&mut tree), !offstage);
    }
}

#[test]
fn opacity_controls_paint_independently_of_the_always_include_semantics_flag() {
    let row = Directionality::new(TextDirection::Rtl, Text::new("a"));
    let row: Widget = row.into();
    let view = |opacity, semantics| {
        scene([box_sliver(
            SliverOpacity::new(opacity, SliverToBoxAdapter::new(row.clone()))
                .always_include_semantics(semantics),
        )])
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(1., false)).unwrap();
    let at = Instant::now();
    for (step, (opacity, include)) in [
        (1., false),
        (0., false),
        (0., true),
        (0., false),
        (0.1, false),
        (0.1, false),
        (0.1, true),
    ]
    .into_iter()
    .enumerate()
    {
        if step > 0 {
            tree.update(root, view(opacity, include)).unwrap();
        }
        frame(&mut tree, at + Duration::from_millis(step as u64 * 16));
        assert_eq!(labels(&tree, "a"), usize::from(opacity > 0. || include));
        assert_eq!(text_is_painted(&mut tree), opacity > 0.);
    }
}

#[test]
fn ignoring_blocks_actual_taps_and_semantic_tap_without_removing_the_label() {
    let count = Rc::new(Cell::new(0));
    let view = |ignoring| {
        let count = count.clone();
        let child = GestureDetector::new(Text::new("a"))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || count.set(count.get() + 1));
        let child = Widget::from(child).with_key(Key::Value(113));
        scene([box_sliver(SliverIgnorePointer::new(
            ignoring,
            SliverToBoxAdapter::new(child),
        ))])
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(true)).unwrap();
    let at = Instant::now();
    for (step, ignoring) in [true, false].into_iter().enumerate() {
        let now = at + Duration::from_millis(step as u64 * 30);
        if step > 0 {
            tree.update(root, view(ignoring)).unwrap();
        }
        frame(&mut tree, now);
        assert_eq!(labels(&tree, "a"), 1);
        let actions = &tree
            .semantics()
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("a"))
            .unwrap()
            .1
            .actions;
        assert_eq!(actions.contains(&SemanticActionKind::Activate), !ignoring);
        if ignoring {
            assert!(actions.is_empty(), "{actions:?}");
        }
        let element = tree.element_with_key(&Key::Value(113)).unwrap();
        let rect = tree.element_bounds(element).unwrap();
        for (phase, offset) in [(PointerPhase::Down, 0), (PointerPhase::Up, 5)] {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: step as u64 + 1,
                    phase,
                    position: rect.origin
                        + Offset::new(rect.size.width / 2., rect.size.height / 2.),
                    time: now + Duration::from_millis(offset),
                },
            );
        }
        assert_eq!(count.get(), usize::from(!ignoring));
    }
}

#[test]
fn ensure_semantics_keeps_a_label_outside_the_visible_viewport_and_sliver_cache() {
    let rows = SliverList::delegate(
        SliverChildBuilderDelegate::new(|index| {
            Some(
                Padding::new(
                    EdgeInsets::all(8.),
                    Text::new(format!("Lorem Ipsum {index}")),
                )
                .into(),
            )
        })
        .child_count(50)
        .semantic_index_offset(1),
    );
    let last = Widget::from(Text::new("b")).with_key(Key::Value(116));
    let view = scene([
        box_sliver(SliverEnsureSemantics::new(SliverToBoxAdapter::new(
            Text::new("a"),
        ))),
        box_sliver(rows),
        box_sliver(SliverEnsureSemantics::new(SliverToBoxAdapter::new(last))),
    ]);
    let mut tree = WidgetTree::new();
    tree.mount(view).unwrap();
    frame(&mut tree, Instant::now());
    assert_eq!(labels(&tree, "a"), 1);
    assert_eq!(labels(&tree, "b"), 1);
    let node = tree.element_with_key(&Key::Value(116)).unwrap();
    let bounds = tree.element_bounds(node).unwrap();
    assert!(bounds.origin.y > VIEW.height + 250.);
    assert!(
        tree.hit_test(Offset::new(400., bounds.origin.y + 5.))
            .is_none()
    );
}

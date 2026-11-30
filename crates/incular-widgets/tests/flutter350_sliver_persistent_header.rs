//! Mounted scrolling persistent-header comparisons against Flutter 3.50.
use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_scroll::{ScrollController, ScrollPhysics};
use incular_widgets::{
    CustomScrollView, Directionality, SizedBox, Sliver, SliverChildListDelegate,
    SliverHeaderScrollBehavior, SliverList, SliverPersistentHeader, SliverToBoxAdapter, Text,
    Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const HEADER_KEY: Key = Key::Value(383_100);
const BODY_KEY: Key = Key::Value(383_101);
const HEADER_LABEL: &str = "Sliver Persistent Header";

fn header() -> Box<dyn Sliver> {
    Box::new(SliverPersistentHeader::with_delegate(200., 200., |_, _| {
        Widget::from(Text::new(HEADER_LABEL)).with_key(HEADER_KEY)
    }))
}

fn block(height: f32) -> Box<dyn Sliver> {
    Box::new(SliverToBoxAdapter::new(Widget::box_(
        Size::new(800., height),
        Color::WHITE,
    )))
}

fn mount(
    slivers: Vec<Box<dyn Sliver>>,
    position: &ScrollController,
    physics: ScrollPhysics,
) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers)
                .cache_extent(250.)
                .physics(physics)
                .controller(position.clone()),
        )
        .into(),
    )
    .unwrap();
    tree
}

fn frame(tree: &mut WidgetTree, at: Instant) {
    tree.pump_scroll_flings(at, false);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(at).unwrap();
    tree.update_semantics();
}

fn drive(tree: &mut WidgetTree, position: &ScrollController, at: Instant, target: f32) {
    assert!(position.animate_to(
        target,
        Duration::from_secs(60),
        incular_animation::Curve::Linear
    ));
    frame(tree, at);
    for elapsed in 1..=60 {
        frame(tree, at + Duration::from_secs(elapsed));
    }
    assert_eq!(position.offset(), target);
}

fn bounds(tree: &WidgetTree, key: &Key) -> Rect {
    tree.element_bounds(tree.element_with_key(key).unwrap())
        .unwrap()
}

fn header_hidden(tree: &WidgetTree) -> Option<bool> {
    tree.semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some(HEADER_LABEL))
        .map(|(_, node)| node.state.hidden)
}

fn short_list() -> Box<dyn Sliver> {
    Box::new(SliverList::list([SizedBox::new()
        .height(300.)
        .child(Widget::from(Text::new("X")).with_key(BODY_KEY))]))
}

#[test]
fn delegate_box_keeps_200_pixels_while_last_five_paint() {
    let position = ScrollController::new();
    let mut tree = mount(
        vec![block(550.), header(), block(550.), block(550.)],
        &position,
        ScrollPhysics::CLAMPING,
    );
    let at = Instant::now();
    frame(&mut tree, at);
    drive(&mut tree, &position, at + Duration::from_millis(16), 745.);
    assert_eq!(
        bounds(&tree, &HEADER_KEY),
        Rect::from_origin_size(Offset::new(0., -195.), Size::new(800., 200.))
    );
}

#[test]
fn leading_overscroll_places_the_gap_after_the_header() {
    use SliverHeaderScrollBehavior::{Floating, Pinned, Scroll};
    for (behavior, direct_delegate) in [
        (Scroll, false),
        (Scroll, true),
        (Pinned, false),
        (Floating, false),
    ] {
        let position = ScrollController::new();
        let min = if behavior == Pinned { 100. } else { 200. };
        let header = SliverPersistentHeader::with_delegate(min, 200., |_, _| {
            Widget::from(Text::new(HEADER_LABEL)).with_key(HEADER_KEY)
        })
        .scroll_behavior(behavior);
        let list = if direct_delegate {
            SliverList::delegate(SliverChildListDelegate::new([SizedBox::new()
                .height(300.)
                .child(Widget::from(Text::new("X")).with_key(BODY_KEY))
                .into()]))
        } else {
            SliverList::list([SizedBox::new()
                .height(300.)
                .child(Widget::from(Text::new("X")).with_key(BODY_KEY))])
        };
        let mut tree = mount(
            vec![Box::new(header), Box::new(list)],
            &position,
            ScrollPhysics::BOUNCING,
        );
        let at = Instant::now();
        frame(&mut tree, at);
        assert_eq!(bounds(&tree, &HEADER_KEY).origin, Offset::ZERO);
        assert_eq!(bounds(&tree, &BODY_KEY).origin, Offset::new(0., 200.));
        assert!(position.jump_to(-50.));
        frame(&mut tree, at + Duration::from_millis(16));
        assert_eq!(
            bounds(&tree, &HEADER_KEY).origin,
            Offset::ZERO,
            "{behavior:?}"
        );
        assert_eq!(
            bounds(&tree, &BODY_KEY).origin,
            Offset::new(0., 250.),
            "{behavior:?}"
        );
        if behavior == Pinned {
            for (offset, top, elapsed) in [(50., 150., 32), (150., 50., 48)] {
                assert!(position.jump_to(offset));
                frame(&mut tree, at + Duration::from_millis(elapsed));
                assert_eq!(bounds(&tree, &HEADER_KEY).origin, Offset::ZERO);
                assert_eq!(bounds(&tree, &BODY_KEY).origin, Offset::new(0., top));
            }
        }
    }
}

#[test]
fn accessibility_keeps_cached_header_but_marks_it_hidden() {
    let at = Instant::now();
    let position = ScrollController::new();
    let mut tree = mount(
        vec![header(), short_list()],
        &position,
        ScrollPhysics::BOUNCING,
    );
    frame(&mut tree, at);
    assert_eq!(header_hidden(&tree), Some(false));

    // Run each original geometry from zero, not via a previous scenario.
    for (target, expected) in [(180., Some(false)), (220., Some(true)), (500., None)] {
        let position = ScrollController::new();
        let mut tree = mount(
            vec![header(), block(550.), block(550.)],
            &position,
            ScrollPhysics::CLAMPING,
        );
        frame(&mut tree, at);
        drive(&mut tree, &position, at + Duration::from_millis(16), target);
        if target == 180. {
            assert_eq!(
                bounds(&tree, &HEADER_KEY),
                Rect::from_origin_size(Offset::new(0., -180.), Size::new(800., 200.))
            );
        }
        assert_eq!(header_hidden(&tree), expected, "pixels={target}");
    }
}

#[test]
fn an_overlong_drive_does_not_extend_the_floating_header_scroll_range() {
    let position = ScrollController::new();
    let floating =
        SliverPersistentHeader::with_delegate(200., 200., |_, _| Text::new(HEADER_LABEL))
            .scroll_behavior(SliverHeaderScrollBehavior::Floating);
    let mut tree = mount(
        vec![block(1000.), Box::new(floating), block(1000.)],
        &position,
        ScrollPhysics::CLAMPING,
    );
    let at = Instant::now();
    frame(&mut tree, at);
    assert_eq!(
        (
            position.offset(),
            position.min_offset(),
            position.max_offset()
        ),
        (0., 0., 1600.)
    );
    assert!(position.animate_to(
        10_000.,
        Duration::from_secs(60),
        incular_animation::Curve::Linear
    ));
    for step in 1..=1100 {
        frame(&mut tree, at + Duration::from_millis(step * 10));
    }
    assert_eq!(
        (
            position.offset(),
            position.min_offset(),
            position.max_offset()
        ),
        (1600., 0., 1600.)
    );
}

#[test]
fn real_wheel_signal_reveals_exactly_fifty_pixels_of_the_floating_header() {
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_widgets::{RawPointerEvent, SliverFixedExtentList};

    const ITEM_KEY: u64 = 384_000;
    let position = ScrollController::new();
    let floating = SliverPersistentHeader::with_delegate(56., 56., |_, _| {
        Widget::from(Text::new("Test Title")).with_key(HEADER_KEY)
    })
    .scroll_behavior(SliverHeaderScrollBehavior::Floating);
    let rows = SliverFixedExtentList::builder(50., Some(30), |index| {
        Some(
            Widget::from(Text::new(format!("Item {index}")))
                .with_key(Key::Value(ITEM_KEY + index as u64)),
        )
    });
    let mut tree = mount(
        vec![Box::new(floating), Box::new(rows)],
        &position,
        ScrollPhysics::CLAMPING,
    );
    let at = Instant::now();
    frame(&mut tree, at);

    let viewport = Rect::from_origin_size(Offset::ZERO, VIEW);
    let visible_height = |tree: &WidgetTree, key: Key| {
        tree.element_with_key(&key)
            .and_then(|element| tree.element_bounds(element))
            .and_then(|bounds| viewport.intersection(bounds))
            .map_or(0., |clip| clip.size.height)
    };
    let route = bounds(&tree, &Key::Value(ITEM_KEY + 5));
    let point = route.origin + Offset::new(route.size.width / 2., route.size.height / 2.);
    assert_eq!(visible_height(&tree, HEADER_KEY), 56.);
    assert!(visible_height(&tree, Key::Value(ITEM_KEY + 1)) > 0.);
    assert!(visible_height(&tree, Key::Value(ITEM_KEY + 5)) > 0.);

    for (step, (delta, pixels, expected)) in [(300., 300., 0.), (-50., 250., 50.), (-250., 0., 56.)]
        .into_iter()
        .enumerate()
    {
        let now = at + Duration::from_millis(16 * (step as u64 + 1));
        let mut event = RawPointerEvent::new(
            1,
            1,
            PointerDeviceKind::Mouse,
            0,
            point,
            PointerPhase::Move,
            now,
        );
        event.scroll_delta = Offset::new(0., delta);
        assert!(tree.scroll_signal_at(event, false));
        frame(&mut tree, now);
        assert_eq!(position.offset(), pixels);
        assert_eq!(position.user_scroll_direction_sign(), 0);
        assert_eq!(visible_height(&tree, HEADER_KEY), expected);
        assert_eq!(
            visible_height(&tree, Key::Value(ITEM_KEY + 1)) > 0.,
            step == 2
        );
        assert!(visible_height(&tree, Key::Value(ITEM_KEY + 5)) > 0.);
    }
}

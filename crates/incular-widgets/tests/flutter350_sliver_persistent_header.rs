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

#[path = "common/sliver_observation.rs"]
mod sliver_observation;
use sliver_observation::{SliverObservation, observed};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const HEADER_KEY: Key = Key::Value(383_100);
const BODY_KEY: Key = Key::Value(383_101);
const HEADER_LABEL: &str = "Sliver Persistent Header";

fn fixed_header_content() -> Widget {
    // Flutter's TestDelegate explicitly requests maxExtent, even though
    // the scrolling render sliver gives the child only a maximum.
    Widget::from(SizedBox::new().height(200.).child(Text::new(HEADER_LABEL))).with_key(HEADER_KEY)
}

fn header() -> Box<dyn Sliver> {
    Box::new(SliverPersistentHeader::with_delegate(200., 200., |_, _| {
        fixed_header_content()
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
        let header =
            SliverPersistentHeader::with_delegate(min, 200., |_, _| fixed_header_content())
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
    let floating = SliverPersistentHeader::with_delegate(200., 200., |_, _| fixed_header_content())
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
        Widget::from(SizedBox::new().height(56.).child(Text::new("Test Title")))
            .with_key(HEADER_KEY)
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

fn observed_paint_origin(
    tree: &WidgetTree,
    key: &Key,
    observation: &SliverObservation,
) -> (f32, bool) {
    let sample = observation.get().unwrap();
    let local_scroll =
        if sample.placement == incular_widgets::internal::SliverChildPlacement::Pinned {
            0.
        } else {
            sample.constraints.scroll_offset
        };
    (
        bounds(tree, key).origin.y - sample.local_child + local_scroll,
        sample.geometry.visible,
    )
}

const LEADING: Key = Key::Value(383_102);
const TRAILING: Key = Key::Value(383_103);

struct FloatingFixture {
    position: ScrollController,
    tree: WidgetTree,
    at: Instant,
    slivers: [SliverObservation; 3],
}

impl FloatingFixture {
    fn new(min: f32) -> Self {
        let keyed_block = |key| {
            SliverToBoxAdapter::new(
                Widget::box_(Size::new(800., 1000.), Color::WHITE).with_key(key),
            )
        };
        let (leading, first) = observed(keyed_block(LEADING));
        let header =
            SliverPersistentHeader::with_delegate(min, 200., |_, _| fixed_header_content())
                .scroll_behavior(SliverHeaderScrollBehavior::Floating);
        let (header, middle) = observed(header);
        let (body, last) = observed(keyed_block(TRAILING));
        let position = ScrollController::new();
        let mut tree = mount(
            vec![leading, header, body],
            &position,
            ScrollPhysics::CLAMPING,
        );
        let at = Instant::now();
        frame(&mut tree, at);
        Self {
            position,
            tree,
            at,
            slivers: [first, middle, last],
        }
    }

    fn paint_origins(&self) -> [(f32, bool); 3] {
        std::array::from_fn(|i| {
            observed_paint_origin(
                &self.tree,
                &[LEADING, HEADER_KEY, TRAILING][i],
                &self.slivers[i],
            )
        })
    }

    fn drive(&mut self, start: u64, target: f32) {
        drive(
            &mut self.tree,
            &self.position,
            self.at + Duration::from_secs(start),
            target,
        );
    }
}

#[test]
fn reversing_a_driven_animation_does_not_reveal_a_floating_header() {
    let mut fixture = FloatingFixture::new(200.);
    assert_eq!(
        fixture.paint_origins(),
        [(0., true), (1000., false), (1200., false)]
    );
    for (start, target) in [(1, 1400.), (62, 1380.)] {
        fixture.drive(start, target);
        assert_eq!(
            fixture.paint_origins(),
            [(0., false), (0., false), (0., true)]
        );
    }
}

#[test]
fn floating_header_contracts_and_scrolls_away_through_all_reference_offsets() {
    let mut fixture = FloatingFixture::new(100.);
    assert_eq!(
        fixture.paint_origins(),
        [(0., true), (1000., false), (1200., false)]
    );
    for (step, (pixels, paints, header)) in [
        (
            600.,
            [(0., true), (400., true), (600., false)],
            Some((400., 200.)),
        ),
        (
            800.,
            [(0., true), (200., true), (400., true)],
            Some((200., 200.)),
        ),
        (
            1000.,
            [(0., false), (0., true), (200., true)],
            Some((0., 200.)),
        ),
        (
            1020.,
            [(0., false), (0., true), (180., true)],
            Some((0., 180.)),
        ),
        (
            1100.,
            [(0., false), (0., true), (100., true)],
            Some((0., 100.)),
        ),
        (
            1180.,
            [(0., false), (0., true), (20., true)],
            Some((-80., 100.)),
        ),
        (1400., [(0., false), (0., false), (0., true)], None),
    ]
    .into_iter()
    .enumerate()
    {
        fixture.drive(1 + 61 * step as u64, pixels);
        assert_eq!(fixture.paint_origins(), paints, "pixels={pixels}");
        if let Some((top, height)) = header {
            assert_eq!(
                bounds(&fixture.tree, &HEADER_KEY),
                Rect::from_origin_size(Offset::new(0., top), Size::new(800., height))
            );
        }
    }
}

#[test]
fn a_backwards_touch_drag_reveals_twenty_pixels_from_the_same_hidden_header() {
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    let mut fixture = FloatingFixture::new(100.);
    fixture.drive(1, 1400.);
    assert_eq!(
        fixture.paint_origins(),
        [(0., false), (0., false), (0., true)]
    );
    let now = fixture.at + Duration::from_secs(62);
    for (phase, dy) in [
        (PointerPhase::Down, 0.),
        (PointerPhase::Move, 19.),
        (PointerPhase::Move, 20.),
    ] {
        fixture.tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                phase,
                position: Offset::new(400., 300. + dy),
                time: now,
            },
        );
    }
    frame(&mut fixture.tree, now + Duration::from_millis(16));
    assert_eq!(fixture.position.offset(), 1380.);
    assert_eq!(
        fixture.paint_origins(),
        [(0., false), (0., true), (0., true)]
    );
    assert_eq!(fixture.slivers[1].get().unwrap().geometry.paint_extent, 20.);
    assert_eq!(
        bounds(&fixture.tree, &HEADER_KEY),
        Rect::from_origin_size(Offset::new(0., -80.), Size::new(800., 100.))
    );
}

struct HeaderPair {
    position: ScrollController,
    tree: WidgetTree,
    at: Instant,
    slivers: [SliverObservation; 5],
}

impl HeaderPair {
    const KEYS: [Key; 5] = [
        Key::Value(384_100),
        Key::Value(384_101),
        Key::Value(384_102),
        Key::Value(384_103),
        Key::Value(384_104),
    ];

    fn new(block_height: f32, pinned: bool) -> Self {
        let behavior = if pinned {
            SliverHeaderScrollBehavior::Pinned
        } else {
            SliverHeaderScrollBehavior::Scroll
        };
        let min = if pinned { 100. } else { 200. };
        let mut slivers = Vec::new();
        let observations = Self::KEYS.map(|key| {
            let index = slivers.len();
            let (sliver, observation) = if matches!(index, 1 | 2) {
                observed(
                    SliverPersistentHeader::with_delegate(min, 200., move |_, _| {
                        fixed_header_content().with_key(key.clone())
                    })
                    .scroll_behavior(behavior),
                )
            } else {
                observed(SliverToBoxAdapter::new(
                    Widget::box_(Size::new(800., block_height), Color::WHITE).with_key(key),
                ))
            };
            slivers.push(sliver);
            observation
        });
        let position = ScrollController::new();
        let mut tree = mount(slivers, &position, ScrollPhysics::CLAMPING);
        let at = Instant::now();
        frame(&mut tree, at);
        Self {
            position,
            tree,
            at,
            slivers: observations,
        }
    }

    fn paint_origins(&self) -> [(f32, bool); 5] {
        std::array::from_fn(|index| {
            observed_paint_origin(&self.tree, &Self::KEYS[index], &self.slivers[index])
        })
    }
}

#[test]
fn pinned_headers_stack_at_clamped_end_without_extending_the_range() {
    for (height, max, expected) in [
        (
            550.,
            1450.,
            [
                (0., false),
                (0., true),
                (100., true),
                (0., true),
                (50., true),
            ],
        ),
        (
            650.,
            1750.,
            [
                (0., false),
                (0., true),
                (100., true),
                (0., false),
                (0., true),
            ],
        ),
    ] {
        let mut pair = HeaderPair::new(height, true);
        assert_eq!(
            (
                pair.position.offset(),
                pair.position.min_offset(),
                pair.position.max_offset()
            ),
            (0., 0., max)
        );
        assert!(pair.position.animate_to(
            10_000.,
            Duration::from_secs(60),
            incular_animation::Curve::Linear
        ));
        for step in 1..=1100 {
            frame(&mut pair.tree, pair.at + Duration::from_millis(step * 10));
        }
        assert_eq!(
            (
                pair.position.offset(),
                pair.position.min_offset(),
                pair.position.max_offset()
            ),
            (max, 0., max)
        );
        assert_eq!(pair.paint_origins(), expected);
    }
}

#[test]
fn pinned_headers_stack_at_each_slow_scroll_offset() {
    let mut pair = HeaderPair::new(550., true);
    assert_eq!(
        pair.paint_origins(),
        [
            (0., true),
            (550., true),
            (750., false),
            (950., false),
            (1500., false)
        ]
    );
    for (step, (offset, second, third, tail, tail_visible)) in [
        (550., 200., 400., 950., false),
        (600., 150., 350., 900., false),
        (650., 100., 300., 850., false),
        (700., 100., 250., 800., false),
        (750., 100., 200., 750., false),
        (800., 100., 150., 700., false),
        (850., 100., 100., 650., false),
        (900., 100., 50., 600., false),
        (950., 100., 0., 550., true),
    ]
    .into_iter()
    .enumerate()
    {
        drive(
            &mut pair.tree,
            &pair.position,
            pair.at + Duration::from_secs(1 + 61 * step as u64),
            offset,
        );
        assert_eq!(
            pair.paint_origins(),
            [
                (0., false),
                (0., true),
                (second, true),
                (third, true),
                (tail, tail_visible)
            ],
            "pixels={offset}"
        );
        if matches!(offset as u32, 650 | 700 | 750 | 950) {
            assert_eq!(
                bounds(&pair.tree, &HeaderPair::KEYS[2]),
                Rect::from_origin_size(
                    Offset::new(0., 100.),
                    Size::new(800., if offset == 950. { 100. } else { 200. }),
                )
            );
        }
    }
}

#[test]
fn nonpinned_headers_do_not_obstruct_the_following_slivers_at_the_end() {
    let mut pair = HeaderPair::new(550., false);
    assert_eq!(
        (
            pair.position.offset(),
            pair.position.min_offset(),
            pair.position.max_offset()
        ),
        (0., 0., 1450.)
    );
    assert!(pair.position.animate_to(
        10_000.,
        Duration::from_secs(60),
        incular_animation::Curve::Linear
    ));
    for step in 1..=1100 {
        frame(&mut pair.tree, pair.at + Duration::from_millis(step * 10));
    }
    assert_eq!(
        (
            pair.position.offset(),
            pair.position.min_offset(),
            pair.position.max_offset()
        ),
        (1450., 0., 1450.)
    );
    assert_eq!(
        pair.paint_origins().map(|(origin, _)| origin),
        [0., 0., 0., 0., 50.]
    );
}

#[test]
fn mounted_stretch_threshold_changes_both_layout_and_the_active_callback() {
    use incular_widgets::OverScrollHeaderStretchConfiguration;
    use std::{cell::Cell, rc::Rc};

    const VIEWPORT: Key = Key::Value(383_110);
    for behavior in [
        SliverHeaderScrollBehavior::Scroll,
        SliverHeaderScrollBehavior::Pinned,
    ] {
        let position = ScrollController::new();
        let scene = |threshold, calls: &Rc<Cell<usize>>| {
            let calls = calls.clone();
            let settings = OverScrollHeaderStretchConfiguration::new(threshold)
                .on_stretch_trigger(move || calls.set(calls.get() + 1));
            let header = SliverPersistentHeader::with_delegate(100., 200., |_, _| {
                Widget::from(SizedBox::expand().child(Text::new(HEADER_LABEL))).with_key(HEADER_KEY)
            })
            .scroll_behavior(behavior)
            .stretch_configuration(settings);
            Directionality::new(
                TextDirection::Ltr,
                Widget::from(
                    CustomScrollView::new([Box::new(header) as Box<dyn Sliver>, block(900.)])
                        .controller(position.clone())
                        .physics(ScrollPhysics::BOUNCING),
                )
                .with_key(VIEWPORT),
            )
            .into()
        };
        let count_low = Rc::new(Cell::new(0));
        let count_high = Rc::new(Cell::new(0));
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(10., &count_low)).unwrap();
        let at = Instant::now();
        frame(&mut tree, at);
        let viewport = tree.element_with_key(&VIEWPORT).unwrap();
        let child = tree.element_with_key(&HEADER_KEY).unwrap();
        let setting = |tree: &WidgetTree| {
            tree.viewport_persistent_header_settings(viewport, 0)
                .unwrap()
                .stretch_trigger_offset
        };
        assert_eq!(setting(&tree), Some(10.));
        for (ms, offset, height) in [(16, -15., 215.), (32, 0., 200.)] {
            assert!(position.jump_to(offset));
            frame(&mut tree, at + Duration::from_millis(ms));
            assert_eq!(bounds(&tree, &HEADER_KEY).size.height, height);
        }
        assert_eq!(count_low.get(), 1);
        tree.update(root, scene(20., &count_high)).unwrap();
        frame(&mut tree, at + Duration::from_millis(48));
        assert_eq!(setting(&tree), Some(20.));
        assert_eq!(tree.element_with_key(&HEADER_KEY), Some(child));
        for (ms, offset, height, calls) in [(64, -15., 215., 0), (80, -25., 225., 1)] {
            assert!(position.jump_to(offset));
            frame(&mut tree, at + Duration::from_millis(ms));
            assert_eq!(bounds(&tree, &HEADER_KEY).size.height, height);
            assert_eq!((count_low.get(), count_high.get()), (1, calls));
        }
    }
}

#[test]
fn mounted_pinned_header_replaces_the_show_on_screen_configuration() {
    use incular_widgets::PersistentHeaderShowOnScreenConfiguration;

    const VIEWPORT: Key = Key::Value(383_110);
    let position = ScrollController::new();
    let scene = |max| {
        let header =
            SliverPersistentHeader::with_delegate(200., 200., |_, _| fixed_header_content())
                .scroll_behavior(SliverHeaderScrollBehavior::Pinned)
                .show_on_screen_configuration(PersistentHeaderShowOnScreenConfiguration::new(
                    f32::NEG_INFINITY,
                    max,
                ));
        Directionality::new(
            TextDirection::Ltr,
            Widget::from(
                CustomScrollView::new([Box::new(header) as Box<dyn Sliver>])
                    .controller(position.clone()),
            )
            .with_key(VIEWPORT),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1000.)).unwrap();
    let at = Instant::now();
    frame(&mut tree, at);
    let viewport = tree.element_with_key(&VIEWPORT).unwrap();
    let child = tree.element_with_key(&HEADER_KEY).unwrap();
    for (step, maximum) in [1000., 2000.].into_iter().enumerate() {
        if step > 0 {
            tree.update(root, scene(maximum)).unwrap();
            frame(&mut tree, at + Duration::from_millis(16));
        }
        let setting = tree
            .viewport_persistent_header_settings(viewport, 0)
            .unwrap()
            .show_on_screen
            .unwrap();
        assert_eq!(setting.min_show_on_screen_extent(), f32::NEG_INFINITY);
        assert_eq!(setting.max_show_on_screen_extent(), maximum);
        assert_eq!(tree.element_with_key(&HEADER_KEY), Some(child));
        assert_eq!(
            bounds(&tree, &HEADER_KEY),
            Rect::from_origin_size(Offset::ZERO, Size::new(800., 200.))
        );
    }
}

/// The source protocol uses custom RenderSlivers, not persistent headers.
#[test]
fn custom_overlapping_slivers_report_paint_positions_at_the_clamped_end() {
    use incular_config::Axis;
    use incular_scroll::{SliverConstraints, SliverGeometry};
    use incular_widgets::internal::{
        RenderSliver, SliverChildId, SliverChildLayout, SliverChildPlacement, SliverLayout,
    };

    #[derive(Clone)]
    struct ProtocolSliver {
        key: Key,
        extent: f32,
        minimum_paint_extent: f32,
    }

    impl Sliver for ProtocolSliver {
        fn build(&self, _: &ScrollController) -> Widget {
            SizedBox::shrink().into()
        }

        fn create_render_sliver(
            &self,
            _: &ScrollController,
            _: Axis,
            _: bool,
        ) -> Box<dyn RenderSliver> {
            Box::new(self.clone())
        }
    }

    impl RenderSliver for ProtocolSliver {
        fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
            let remaining = self.extent - constraints.scroll_offset;
            let paint_extent = remaining
                .max(self.minimum_paint_extent)
                .min(constraints.remaining_paint_extent);
            let layout_extent = remaining.clamp(0., constraints.remaining_paint_extent);
            let marker = Widget::from(SizedBox::shrink()).with_key(self.key.clone());
            let size = Size::new(constraints.cross_axis_extent, self.extent);
            SliverLayout {
                geometry: SliverGeometry {
                    scroll_extent: self.extent,
                    paint_extent,
                    layout_extent,
                    max_paint_extent: self.extent,
                    hit_test_extent: paint_extent,
                    cache_extent: layout_extent,
                    visible: paint_extent > 0.,
                    ..SliverGeometry::ZERO
                },
                // A nonpainting box makes the mounting paint offset
                // observable without changing the custom sliver's geometry.
                children: vec![SliverChildLayout {
                    id: SliverChildId(0),
                    widget: marker,
                    semantic_index: None,
                    offset: 0.,
                    cross_offset: 0.,
                    constraints: Constraints::tight(size),
                    extent: self.extent,
                    placement: SliverChildPlacement::Flow,
                }],
                absorbed_overlap: 0.,
            }
        }
    }

    let mut slivers = Vec::new();
    let observations = [
        (550., 0.),
        (200., 100.),
        (200., 100.),
        (550., 0.),
        (550., 0.),
    ]
    .map(|(extent, minimum_paint_extent)| {
        let key = Key::from(384_150 + slivers.len() as u64);
        let (sliver, observation) = observed(ProtocolSliver {
            key: key.clone(),
            extent,
            minimum_paint_extent,
        });
        slivers.push(sliver);
        (key, observation)
    });
    let position = ScrollController::new();
    let mut tree = mount(slivers, &position, ScrollPhysics::CLAMPING);
    let now = Instant::now();
    frame(&mut tree, now);
    assert_eq!(
        (
            position.offset(),
            position.min_offset(),
            position.max_offset()
        ),
        (0., 0., 1450.)
    );
    assert!(position.animate_to(
        10_000.,
        Duration::from_secs(60),
        incular_animation::Curve::Linear
    ));
    for tick in 0..=1100 {
        frame(&mut tree, now + Duration::from_millis(10 * tick));
        if !position.is_scrolling() {
            break;
        }
    }
    assert!(!position.is_scrolling());
    assert_eq!(
        (
            position.offset(),
            position.min_offset(),
            position.max_offset()
        ),
        (1450., 0., 1450.)
    );
    assert_eq!(
        observations.map(|(key, observation)| observed_paint_origin(&tree, &key, &observation).0),
        [0., 0., 0., 0., 50.]
    );
    tree.verify_invariants().unwrap();
}

fn check_delegate_layout_timing(direct: bool) {
    use std::{cell::RefCell, rc::Rc};

    let trace = Rc::new(RefCell::new(Vec::new()));
    let header = SliverPersistentHeader::with_delegate(80., 200., {
        let trace = trace.clone();
        move |shrink, overlaps| {
            trace.borrow_mut().push((shrink, overlaps));
            Widget::from(SizedBox::expand()).with_key(HEADER_KEY)
        }
    })
    .scroll_behavior(SliverHeaderScrollBehavior::Pinned);
    if direct {
        // Isolate the direct viewport path from constructor timing, which
        // is covered independently in the other case.
        trace.borrow_mut().clear();
    } else {
        assert!(
            trace.borrow().is_empty(),
            "descriptor construction has no child build"
        );
    }
    let position = ScrollController::new();
    let viewport = if direct {
        header.build(&position)
    } else {
        CustomScrollView::new([Box::new(header) as Box<dyn Sliver>])
            .controller(position.clone())
            .into()
    };
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, viewport).into())
        .unwrap();
    assert!(
        trace.borrow().is_empty(),
        "the delegate first builds during layout"
    );

    let constraints = Constraints::tight(Size::new(400., 100.));
    tree.layout(constraints).unwrap();
    assert_eq!(*trace.borrow(), [(0., false)]);
    assert_eq!(bounds(&tree, &HEADER_KEY).size.height, 200.);
    let child = tree.element_with_key(&HEADER_KEY).unwrap();

    assert!(position.jump_to(37.));
    tree.layout(constraints).unwrap();
    assert_eq!(*trace.borrow(), [(0., false), (37., false)]);
    assert_eq!(tree.element_with_key(&HEADER_KEY), Some(child));
    assert_eq!(bounds(&tree, &HEADER_KEY).size.height, 163.);
    tree.layout(Constraints::tight(Size::new(500., 100.)))
        .unwrap();
    assert_eq!(bounds(&tree, &HEADER_KEY).size, Size::new(500., 163.));
    assert_eq!(*trace.borrow(), [(0., false), (37., false)]);
}

#[test]
fn persistent_delegate_builds_only_at_layout_and_on_changed_shrink() {
    check_delegate_layout_timing(false);
}

#[test]
fn persistent_delegate_stays_live_in_its_own_viewport() {
    check_delegate_layout_timing(true);
}

#[test]
fn a_scrolling_persistent_delegate_does_not_stretch_its_short_child() {
    let position = ScrollController::new();
    let header = SliverPersistentHeader::with_delegate(80., 200., |_, _| {
        Widget::box_(Size::new(800., 30.), Color::BLACK).with_key(HEADER_KEY)
    });
    let body = SliverToBoxAdapter::new(
        Widget::box_(Size::new(800., 800.), Color::WHITE).with_key(BODY_KEY),
    );
    let mut tree = mount(
        vec![Box::new(header), Box::new(body)],
        &position,
        ScrollPhysics::CLAMPING,
    );
    let now = Instant::now();
    frame(&mut tree, now);
    assert_eq!(
        bounds(&tree, &HEADER_KEY),
        Rect::from_origin_size(Offset::ZERO, Size::new(800., 30.))
    );
    assert_eq!(bounds(&tree, &BODY_KEY).origin.y, 200.);
    assert_eq!(position.max_offset(), 400.);
    let child = tree.element_with_key(&HEADER_KEY).unwrap();
    let render = tree.render_id(child).unwrap();
    assert_eq!(tree.hit_test(Offset::new(10., 10.)), Some(render));
    assert_ne!(tree.hit_test(Offset::new(10., 40.)), Some(render));

    assert!(position.jump_to(190.));
    frame(&mut tree, now + Duration::from_millis(16));
    assert_eq!(tree.element_with_key(&HEADER_KEY), Some(child));
    assert_eq!(
        bounds(&tree, &HEADER_KEY),
        Rect::from_origin_size(Offset::new(0., -20.), Size::new(800., 30.))
    );
    assert_eq!(bounds(&tree, &BODY_KEY).origin.y, 10.);
    assert_eq!(position.max_offset(), 400.);
    assert_eq!(tree.hit_test(Offset::new(10., 5.)), Some(render));
    assert_ne!(tree.hit_test(Offset::new(10., 15.)), Some(render));
}

fn check_other_persistent_delegate_short_child(
    behavior: SliverHeaderScrollBehavior,
    expected_y: f32,
    overlaps_body: bool,
) {
    let position = ScrollController::new().with_initial_scroll_offset(190.);
    let header = SliverPersistentHeader::with_delegate(80., 200., |_, _| {
        Widget::box_(Size::new(800., 30.), Color::BLACK).with_key(HEADER_KEY)
    })
    .scroll_behavior(behavior);
    let body = SliverToBoxAdapter::new(
        Widget::box_(Size::new(800., 800.), Color::WHITE).with_key(BODY_KEY),
    );
    let mut tree = mount(
        vec![Box::new(header), Box::new(body)],
        &position,
        ScrollPhysics::CLAMPING,
    );
    frame(&mut tree, Instant::now());
    assert_eq!(position.offset(), 190.);
    assert_eq!(position.max_offset(), 400.);
    assert_eq!(bounds(&tree, &BODY_KEY).origin.y, 10.);
    assert_eq!(
        bounds(&tree, &HEADER_KEY),
        Rect::from_origin_size(Offset::new(0., expected_y), Size::new(800., 30.)),
    );
    let render = tree
        .render_id(tree.element_with_key(&HEADER_KEY).unwrap())
        .unwrap();
    assert_eq!(tree.hit_test(Offset::new(10., 5.)), Some(render));
    assert_eq!(
        tree.hit_test(Offset::new(10., 20.)) == Some(render),
        overlaps_body
    );
    assert_ne!(tree.hit_test(Offset::new(10., 35.)), Some(render));
}

#[test]
fn short_persistent_delegate_pinned_near_the_end() {
    check_other_persistent_delegate_short_child(SliverHeaderScrollBehavior::Pinned, 0., true);
}

#[test]
fn short_persistent_delegate_floating_near_the_end() {
    check_other_persistent_delegate_short_child(SliverHeaderScrollBehavior::Floating, -20., false);
}

#[test]
fn short_persistent_delegate_floating_pinned_near_the_end() {
    check_other_persistent_delegate_short_child(
        SliverHeaderScrollBehavior::FloatingPinned,
        0.,
        true,
    );
}

#[test]
fn persistent_header_diagnostics_keep_the_committed_geometry_without_running_the_delegate() {
    use incular_core::DiagnosticLevel;
    use std::{cell::Cell, rc::Rc};

    let deny_calls = Rc::new(Cell::new(false));
    let visits = Rc::new(Cell::new(0));
    let header = SliverPersistentHeader::with_delegate(100., 200., {
        let deny_calls = deny_calls.clone();
        let visits = visits.clone();
        move |_, _| {
            assert!(
                !deny_calls.get(),
                "inspection reentered the live header builder"
            );
            visits.set(visits.get() + 1);
            fixed_header_content()
        }
    })
    .scroll_behavior(SliverHeaderScrollBehavior::Pinned);
    let (header, measured) = observed(header);
    let position = ScrollController::new();
    let mut tree = mount(vec![header], &position, ScrollPhysics::CLAMPING);
    let at = Instant::now();
    frame(&mut tree, at);
    let child = tree.element_with_key(&HEADER_KEY).unwrap();
    let render = tree.render_id(child).unwrap();
    let viewport = tree.root().unwrap();
    let measured = measured.get().unwrap();
    assert_eq!(measured.constraints.scroll_offset, 0.);
    assert_eq!(measured.constraints.preceding_scroll_extent, 0.);
    assert_eq!(measured.constraints.remaining_paint_extent, 600.);
    assert_eq!(measured.constraints.viewport_main_axis_extent, 600.);
    assert_eq!(measured.constraints.cross_axis_extent, 800.);
    assert_eq!(measured.geometry.scroll_extent, 200.);
    assert_eq!(measured.geometry.paint_extent, 200.);
    assert_eq!(measured.geometry.max_paint_extent, 200.);
    assert_eq!(measured.geometry.cache_extent, 200.);
    assert_eq!(measured.geometry.max_scroll_obstruction_extent, 100.);
    assert_eq!(measured.local_child, 0.);
    let initial = tree.element_bounds(child).unwrap();
    assert_eq!(
        initial,
        Rect::from_origin_size(Offset::ZERO, Size::new(800., 200.))
    );
    let rendered = tree.paint();
    assert!(
        rendered
            .expanded()
            .commands()
            .iter()
            .any(|command| { matches!(command, incular_rendering::PaintCommand::GlyphRun { .. }) })
    );
    let retained_viewport = tree.sliver_viewport_diagnostics().unwrap();
    assert_eq!(retained_viewport.viewport_extent, 600.);
    assert_eq!(retained_viewport.materialized_item_count, 1);
    let previous_calls = visits.get();
    assert!(previous_calls > 0);
    deny_calls.set(true);
    let before = tree.diagnostics();
    let inspect = |tree: &WidgetTree| {
        tree.element_diagnostics(viewport)
            .unwrap()
            .to_string_deep(DiagnosticLevel::Info)
    };
    let first = inspect(&tree);
    assert!(first.contains("Text"), "{first}");
    assert!(
        first.contains("800.0") && first.contains("200.0"),
        "{first}"
    );
    assert_eq!(first, inspect(&tree));
    assert_eq!(visits.get(), previous_calls);
    assert_eq!(tree.diagnostics().layouts, before.layouts);
    assert_eq!(tree.diagnostics().rebuilds, before.rebuilds);
    assert_eq!(tree.render_id(child), Some(render));
    assert_eq!(tree.element_bounds(child), Some(initial));
    assert_eq!(tree.sliver_viewport_diagnostics(), Some(retained_viewport));
    assert!(tree.paint().shares_buffer(&rendered));
    tree.verify_invariants().unwrap();
}

//! `ItemScrollController`: jumping, animating and starting at an item whose
//! height nobody knows in advance, and reporting the items on screen.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use incular_animation::Curve;
use incular_config::{Axis, Constraints, EdgeInsets};
use incular_core::{
    Color, Offset, PointerDeviceKind, PointerPhase, RestorationBackend, RestorationKey,
    RestorationScope, Size,
};
use incular_gestures::PointerEvent;
use incular_scroll::{ItemScrollController, ItemTarget, ScrollController};
use incular_widgets::internal::{ElementId, WidgetTree};
use incular_widgets::{
    CustomScrollView, GridView, IndexedSliver, ListView, PinnedHeaderSliver, SizedBox, Sliver,
    SliverGrid, SliverGridDelegate, SliverList, SliverPadding, SliverToBoxAdapter, Widget,
};

const VIEWPORT: f32 = 400.;

/// Heights from 30 to 129 in no order an average could hide.
fn height(index: usize) -> f32 {
    30. + (index * 37 % 100) as f32
}

/// Where row `index` really starts.
fn start(index: usize) -> f32 {
    (0..index).map(height).sum()
}

fn row(index: usize) -> Widget {
    SizedBox::new()
        .height(height(index))
        .child(Widget::box_(Size::new(200., 10.), Color::WHITE))
        .into()
}

struct Mounted {
    tree: WidgetTree,
    root: ElementId,
    scroll: ScrollController,
    items: ItemScrollController,
    clock: Instant,
}

impl Mounted {
    fn new(
        items: &ItemScrollController,
        view: impl FnOnce(&ScrollController, &ItemScrollController) -> Widget,
    ) -> Self {
        let scroll = ScrollController::new();
        let mut tree = WidgetTree::new();
        let root = tree.mount(framed(view(&scroll, items))).expect("mount");
        let mut mounted = Self {
            tree,
            root,
            scroll,
            items: items.clone(),
            clock: Instant::now(),
        };
        mounted.layout();
        mounted
    }

    fn list(items: &ItemScrollController, count: usize) -> Self {
        Self::new(items, |scroll, items| list(scroll, items, count))
    }

    fn layout(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(200., VIEWPORT)))
            .expect("layout");
        self.tree
            .update_compositor(self.clock)
            .expect("compositor frame");
    }

    fn rebuild(&mut self, view: Widget) {
        self.tree.update(self.root, framed(view)).expect("update");
        self.layout();
    }

    /// One 16 ms frame: scroll drives, then layout. Returns whether a drive
    /// still runs.
    fn frame(&mut self) -> bool {
        self.clock += Duration::from_millis(16);
        let running = self.tree.pump_scroll_flings(self.clock, false);
        self.layout();
        running
    }

    fn leading(&self, index: usize) -> f32 {
        self.items.item_position(index).expect("item").leading
    }

    #[track_caller]
    fn assert_leading(&self, index: usize, expected: f32) {
        let leading = self.leading(index);
        assert!(
            (leading - expected).abs() < 0.1,
            "item {index} starts at {leading}, not at {expected}; {:?}",
            self.items.visible_items(),
        );
    }

    /// The rows follow each other at their real heights from `first` down.
    #[track_caller]
    fn assert_rows_fill_from(&self, first: usize, expected: f32) {
        let mut edge = expected;
        for index in first..self.items.visible_items().end {
            self.assert_leading(index, edge);
            edge += height(index);
        }
        assert!(edge >= VIEWPORT - 0.1, "the rows end at {edge}");
    }
}

fn framed(view: Widget) -> Widget {
    SizedBox::from_dimensions(Some(200.), Some(VIEWPORT), Some(view)).into()
}

fn list(scroll: &ScrollController, items: &ItemScrollController, count: usize) -> Widget {
    ListView::builder(count, row)
        .controller(scroll.clone())
        .item_controller(items)
        .into()
}

#[test]
fn a_jump_lands_exactly_on_a_row_nobody_measured() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 10_000);
    for target in [5_000, 20, 9_000, 7, 4_999] {
        items.jump_to(target);
        view.layout();
        view.assert_rows_fill_from(target, 0.);
        assert_eq!(items.visible_items().start, target);
    }
}

#[test]
fn alignment_places_the_row_in_the_middle_or_at_the_end() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 1_000);
    items.jump_to(ItemTarget::centered(500));
    view.layout();
    view.assert_leading(500, (VIEWPORT - height(500)) / 2.);
    items.jump_to(ItemTarget::trailing(700));
    view.layout();
    view.assert_leading(700, VIEWPORT - height(700));
    assert_eq!(items.visible_items().end, 701);
}

#[test]
fn a_target_near_an_end_stays_inside_the_content() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 1_000);
    for target in [998, 5_000] {
        items.jump_to(target);
        view.layout();
        view.assert_leading(999, VIEWPORT - height(999));
        assert_eq!(items.visible_items().end, 1_000);
        assert!((view.scroll.offset() - view.scroll.max_offset()).abs() < 0.1);
        items.jump_to(0);
        view.layout();
    }
    items.jump_to(ItemTarget::trailing(1));
    view.layout();
    assert_eq!(view.scroll.offset(), 0.);
}

#[test]
fn a_list_starts_at_an_item_without_building_the_ones_before_it() {
    let built = Rc::new(RefCell::new(BTreeSet::new()));
    let items = ItemScrollController::starting_at(5_000);
    let view = Mounted::new(&items, |scroll, items| {
        let built = built.clone();
        ListView::builder(10_000, move |index| {
            built.borrow_mut().insert(index);
            row(index)
        })
        .controller(scroll.clone())
        .item_controller(items)
        .into()
    });
    view.assert_rows_fill_from(5_000, 0.);
    let built = built.borrow();
    assert!(
        *built.first().unwrap() > 4_900 && built.len() < 60,
        "{built:?}"
    );
    // The thumb of a scrollbar sits about where the item is in the list.
    let part = view.scroll.offset() / view.scroll.max_offset();
    assert!((part - 0.5).abs() < 0.05, "{part}");
}

#[test]
fn an_empty_list_keeps_the_start_until_its_items_arrive() {
    let items = ItemScrollController::starting_at(300);
    let mut view = Mounted::list(&items, 0);
    assert_eq!(items.visible_items(), 0..0);
    let loaded = list(&view.scroll, &items, 1_000);
    view.rebuild(loaded);
    view.assert_rows_fill_from(300, 0.);
}

/// Rows before the target turn out taller and shorter than estimated while
/// the user scrolls back. None of that may move the rows on screen.
#[test]
fn scrolling_back_from_an_unmeasured_start_never_jerks() {
    for target in [12, 60, 400] {
        let items = ItemScrollController::starting_at(target);
        let mut view = Mounted::list(&items, 1_000);
        let mut steps = 0;
        while items.visible_items().start > 0 || view.leading(0) < -0.1 {
            let watched = items.visible_items().start;
            let before = view.leading(watched);
            view.scroll.scroll_by(-25.);
            view.layout();
            let moved = view.leading(watched) - before;
            let reached_top = items.visible_items().start == 0;
            assert!(
                (moved - 25.).abs() < 0.1 || (reached_top && moved <= 25.1),
                "row {watched} moved {moved} from {target} after {steps} steps"
            );
            steps += 1;
            assert!(steps < 4_000, "the list has a start");
        }
        view.scroll.jump_to(0.);
        view.layout();
        view.assert_rows_fill_from(0, 0.);
    }
}

/// Drags down and flings, and returns how far each frame moved the row that
/// was on top.
fn fling_back(view: &mut Mounted) -> Vec<f32> {
    let started = view.clock;
    let touch = |view: &mut Mounted, phase, y, ms| {
        view.tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                phase,
                position: Offset::new(100., y),
                time: started + Duration::from_millis(ms),
            },
        );
    };
    let frame = |view: &mut Mounted, moves: &mut Vec<f32>| {
        let watched = view.items.visible_items().start;
        let before = view.leading(watched);
        let running = view.frame();
        moves.push(view.leading(watched) - before);
        running
    };
    let mut moves = Vec::new();
    touch(view, PointerPhase::Down, 20., 0);
    for step in 1..=17 {
        touch(view, PointerPhase::Move, 20. + step as f32 * 21., step * 16);
        frame(view, &mut moves);
    }
    touch(view, PointerPhase::Up, 377., 18 * 16);
    while frame(view, &mut moves) {
        assert!(moves.len() < 1_000, "the fling ends");
    }
    moves
}

/// Rows get their real place while a finger or its momentum moves them.
/// Neither may stop or jump for it: the list moves as one that knew all its
/// extents.
#[test]
fn a_drag_and_its_fling_do_not_notice_unmeasured_rows() {
    for target in [8, 14, 25] {
        let moves = [false, true].map(|known| {
            let items = ItemScrollController::starting_at(target);
            let mut view = Mounted::new(&items, |scroll, items| {
                let list = ListView::builder(1_000, row)
                    .controller(scroll.clone())
                    .item_controller(items);
                if known {
                    list.item_extent_builder(height).into()
                } else {
                    list.into()
                }
            });
            fling_back(&mut view)
        });
        let [measured, known] = &moves;
        assert!(known.len() > 30);
        assert_eq!(measured.len(), known.len(), "from {target}");
        for (frame, (measured, known)) in measured.iter().zip(known).enumerate() {
            assert!(
                (measured - known).abs() < 0.2,
                "from {target}, frame {frame} moved {measured} instead of {known}"
            );
        }
    }
}

#[derive(Default)]
struct Saved(RefCell<HashMap<Vec<RestorationKey>, serde_json::Value>>);

impl RestorationBackend for Saved {
    fn read_value(&self, path: &[RestorationKey]) -> Option<serde_json::Value> {
        self.0.borrow().get(path).cloned()
    }
    fn write_value(&self, path: &[RestorationKey], value: serde_json::Value) {
        self.0.borrow_mut().insert(path.to_vec(), value);
    }
    fn remove_value(&self, path: &[RestorationKey]) {
        self.0.borrow_mut().remove(path);
    }
}

#[test]
fn a_restored_position_wins_over_the_start_and_keeps_a_jump() {
    let scope = RestorationScope::root(Rc::new(Saved::default()));
    let key = RestorationKey::new("list").expect("valid key");
    let show = |start: usize| {
        let items = ItemScrollController::starting_at(start);
        let view = Mounted::new(&items, |scroll, items| {
            scroll.bind_restoration(scope.clone(), key.clone());
            ListView::builder(1_000, |_| SizedBox::new().height(50.))
                .item_extent(50.)
                .controller(scroll.clone())
                .item_controller(items)
                .into()
        });
        (items, view)
    };
    let (items, mut view) = show(100);
    view.assert_leading(100, 0.);
    items.jump_to(300);
    view.layout();
    drop(view);
    let (_, view) = show(100);
    view.assert_leading(300, 0.);
}

#[test]
fn scrolling_on_from_an_unmeasured_start_reaches_the_real_end() {
    let items = ItemScrollController::starting_at(900);
    let mut view = Mounted::list(&items, 1_000);
    for _ in 0..1_000 {
        view.scroll.scroll_by(40.);
        view.layout();
    }
    view.frame();
    while view.frame() {}
    view.assert_leading(999, VIEWPORT - height(999));
}

#[test]
fn a_rebuild_keeps_the_rows_where_a_jump_put_them() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 10_000);
    items.jump_to(6_000);
    view.layout();
    for _ in 0..3 {
        let same = list(&view.scroll, &items, 10_000);
        view.rebuild(same);
        view.assert_rows_fill_from(6_000, 0.);
    }
    view.scroll.scroll_by(-10.);
    view.layout();
    view.assert_leading(6_000, 10.);
}

#[test]
fn an_animation_moves_steadily_and_ends_on_the_item() {
    for (from, to) in [(0, 40), (0, 3_000), (3_000, 2_970), (4_000, 2)] {
        for curve in [Curve::Linear, Curve::EaseInOut, Curve::EaseOutBack] {
            let items = ItemScrollController::new();
            let mut view = Mounted::list(&items, 10_000);
            items.jump_to(from);
            view.layout();
            let done = items.animate_to_completion(
                ItemTarget::centered(to),
                Duration::from_millis(300),
                curve.clone(),
            );
            let mut frames = 0;
            while view.frame() {
                frames += 1;
                assert!(frames < 40, "{from} to {to} never ends");
            }
            assert!(done.is_complete());
            assert!(frames > 15, "{from} to {to} ended after {frames} frames");
            let centered = (VIEWPORT - height(to)) / 2.;
            // Item 2 cannot reach the middle: the list starts too close.
            view.assert_leading(to, centered.min(start(to)));
        }
    }
}

#[test]
fn a_linear_animation_over_known_rows_is_linear() {
    let items = ItemScrollController::new();
    let mut view = Mounted::new(&items, |scroll, items| {
        ListView::builder(1_000, |_| row(0))
            .item_extent(50.)
            .controller(scroll.clone())
            .item_controller(items)
            .into()
    });
    items.animate_to(100, Duration::from_millis(160), Curve::Linear);
    view.frame();
    for step in 1..=9 {
        view.frame();
        let expected = 500. * step as f32;
        assert!(
            (view.scroll.offset() - expected).abs() < 1.,
            "{} instead of {expected}",
            view.scroll.offset()
        );
    }
}

#[test]
fn a_jump_replaces_an_animation() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 1_000);
    let done = items.animate_to_completion(800, Duration::from_millis(300), Curve::Linear);
    for _ in 0..6 {
        view.frame();
    }
    items.jump_to(10);
    while view.frame() {}
    view.frame();
    assert!(done.is_complete());
    view.assert_rows_fill_from(10, 0.);
}

#[test]
fn reduced_motion_lands_at_once() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 1_000);
    let done = items.animate_to_completion(500, Duration::from_millis(300), Curve::Linear);
    assert!(!view.tree.pump_scroll_flings(view.clock, true));
    view.layout();
    assert!(done.is_complete());
    view.assert_rows_fill_from(500, 0.);
}

#[test]
fn listeners_hear_of_each_new_range_once() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 1_000);
    let ranges = Rc::new(RefCell::new(Vec::new()));
    let subscription = items.on_visible_items_changed({
        let ranges = ranges.clone();
        move |range| ranges.borrow_mut().push(range)
    });
    view.layout();
    assert!(ranges.borrow().is_empty());
    items.jump_to(50);
    view.layout();
    view.layout();
    assert_eq!(*ranges.borrow(), [items.visible_items()]);
    // Inside the cache no layout runs; the compositor pass reports instead.
    view.scroll.scroll_by(height(50) + 1.);
    view.tree
        .update_compositor(view.clock)
        .expect("compositor frame");
    assert_eq!(items.visible_items().start, 51);
    assert_eq!(ranges.borrow().len(), 2);
    drop(subscription);
    items.jump_to(0);
    view.layout();
    assert_eq!(ranges.borrow().len(), 2);
}

#[test]
fn a_listener_may_jump_again() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 1_000);
    let again = Rc::new(Cell::new(true));
    let _subscription = items.on_visible_items_changed({
        let (items, again) = (items.clone(), again.clone());
        move |_| {
            if again.replace(false) {
                items.jump_to(900);
            }
        }
    });
    items.jump_to(50);
    view.layout();
    view.layout();
    view.assert_rows_fill_from(900, 0.);
}

#[test]
fn separators_do_not_count_as_items() {
    let items = ItemScrollController::new();
    let separator = |_| SizedBox::new().height(7.);
    let views: [Widget; 2] = [
        ListView::separated(1_000, row, separator)
            .item_controller(&items)
            .into(),
        CustomScrollView::new([Box::new(
            SliverList::separated(1_000, row, separator).item_controller(&items),
        ) as Box<dyn Sliver>])
        .into(),
    ];
    for list in views {
        let mut view = Mounted::new(&items, |_, _| list);
        items.jump_to(400);
        view.layout();
        view.assert_leading(400, 0.);
        view.assert_leading(401, height(400) + 7.);
        assert_eq!(items.visible_items().start, 400);
        items.jump_to(ItemTarget::trailing(999));
        view.layout();
        assert_eq!(items.visible_items().end, 1_000);
    }
}

#[test]
fn a_reversed_list_counts_from_its_bottom() {
    let items = ItemScrollController::starting_at(200);
    let mut view = Mounted::new(&items, |scroll, items| {
        ListView::builder(1_000, row)
            .reverse(true)
            .controller(scroll.clone())
            .item_controller(items)
            .into()
    });
    view.assert_rows_fill_from(200, 0.);
    items.jump_to(3);
    view.layout();
    view.assert_rows_fill_from(3, 0.);
}

#[test]
fn a_list_without_a_count_finds_its_last_item() {
    let items = ItemScrollController::new();
    let mut view = Mounted::new(&items, |scroll, items| {
        ListView::builder_unbounded(|index| (index < 300).then(|| row(index)))
            .controller(scroll.clone())
            .item_controller(items)
            .into()
    });
    items.jump_to(150);
    view.layout();
    view.assert_rows_fill_from(150, 0.);
    items.jump_to(100_000);
    view.layout();
    view.layout();
    assert_eq!(items.visible_items().end, 300);
}

#[test]
fn lists_with_known_extents_need_no_measuring() {
    let build = |kind: usize, items: &ItemScrollController| -> Widget {
        let list = ListView::builder(1_000, row).item_controller(items);
        match kind {
            0 => list.item_extent(50.),
            1 => list.item_extent_builder(height),
            2 => list.item_extent_builder_with_dimensions(|index, _| Some(height(index))),
            _ => list.prototype_item(SizedBox::new().height(50.)),
        }
        .into()
    };
    for kind in 0..4 {
        let items = ItemScrollController::starting_at(640);
        let mut view = Mounted::new(&items, |_, items| build(kind, items));
        view.assert_leading(640, 0.);
        items.jump_to(ItemTarget::centered(12));
        view.layout();
        let extent = if matches!(kind, 1 | 2) {
            height(12)
        } else {
            50.
        };
        view.assert_leading(12, (VIEWPORT - extent) / 2.);
    }
}

#[test]
fn a_grid_jumps_to_the_row_of_a_tile() {
    let tiles = |_: usize| Widget::box_(Size::new(10., 10.), Color::WHITE);
    let delegate = || SliverGridDelegate::fixed_cross_axis_count(4).main_axis_spacing(10.);
    let items = ItemScrollController::starting_at(402);
    let views: [Widget; 2] = [
        GridView::builder(1_000, delegate(), tiles)
            .item_controller(&items)
            .into(),
        CustomScrollView::new([Box::new(
            SliverGrid::builder(1_000, delegate(), tiles).item_controller(&items),
        ) as Box<dyn Sliver>])
        .into(),
    ];
    for grid in views {
        let mut view = Mounted::new(&items, |_, _| grid);
        view.assert_leading(400, 0.);
        view.assert_leading(402, 0.);
        assert_eq!(items.visible_items().start, 400);
        items.jump_to(ItemTarget::trailing(803));
        view.layout();
        assert_eq!(items.visible_items().end, 804);
        items.jump_to(402);
        view.layout();
    }
}

#[test]
fn slivers_count_their_own_items_and_land_below_pinned_headers() {
    let first = ItemScrollController::new();
    let second = ItemScrollController::new();
    let mut view = Mounted::new(&second, |scroll, _| {
        let slivers: [Box<dyn Sliver>; 4] = [
            Box::new(PinnedHeaderSliver::new(Widget::from(
                SizedBox::new().height(60.),
            ))),
            Box::new(SliverList::builder(200, row).item_controller(&first)),
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(33.))),
            Box::new(SliverPadding::new(
                EdgeInsets::all(20.),
                SliverList::builder(200, row).item_controller(&second),
            )),
        ];
        CustomScrollView::new(slivers)
            .controller(scroll.clone())
            .into()
    });
    first.jump_to(150);
    view.layout();
    assert!((first.item_position(150).unwrap().leading).abs() < 0.1);
    assert_eq!(first.visible_items().start, 150);
    assert_eq!(second.visible_items(), 0..0);
    second.jump_to(100);
    view.layout();
    view.assert_leading(100, 0.);
    assert_eq!(second.visible_items().start, 100);
    assert_eq!(first.visible_items(), 0..0);
    // The controller's zero is the edge of the header, not of the viewport.
    second.jump_to(ItemTarget::trailing(110));
    view.layout();
    view.assert_leading(110, VIEWPORT - 60. - height(110));
}

#[test]
fn a_horizontal_list_works_the_same() {
    let items = ItemScrollController::new();
    let mut view = Mounted::new(&items, |_, items| {
        ListView::builder(500, |index| SizedBox::new().width(height(index)))
            .scroll_direction(Axis::Horizontal)
            .item_controller(items)
            .into()
    });
    items.jump_to(321);
    view.layout();
    view.assert_leading(321, 0.);
    view.assert_leading(322, height(321));
}

#[test]
fn a_dropped_list_releases_its_scroll_controller() {
    let items = ItemScrollController::new();
    let mut view = Mounted::list(&items, 100);
    assert!(items.is_attached());
    view.rebuild(SizedBox::new().into());
    assert!(!items.is_attached());
    assert_eq!(items.item_position(0), None);
    // The request waits for the next list.
    items.jump_to(40);
    let again = list(&ScrollController::new(), &items, 100);
    view.rebuild(again);
    view.assert_rows_fill_from(40, 0.);
}

#[test]
fn a_separator_only_viewport_reports_no_items_and_keeps_its_animation_anchor() {
    let items = ItemScrollController::new();
    let mut view = Mounted::new(&items, |scroll, items| {
        ListView::separated(100, row, |_| SizedBox::new().height(600.))
            .controller(scroll.clone())
            .item_controller(items)
            .into()
    });
    view.scroll.jump_to(80.);
    view.layout();
    assert!(items.visible_items().is_empty());
    assert!(items.visible_indices().is_empty());
    let before = view.scroll.offset();
    let done = items.animate_to_completion(2, Duration::from_millis(300), Curve::Linear);
    assert!(view.frame());
    assert!((view.scroll.offset() - before).abs() < 0.1);
    for _ in 0..30 {
        if !view.frame() {
            break;
        }
    }
    assert!(done.is_complete());
    view.assert_leading(2, 0.);
}

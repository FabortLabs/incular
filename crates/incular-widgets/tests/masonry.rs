//! Masonry grids: tiles of unknown height in the column that ends first.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use incular_animation::Curve;
use incular_config::{Axis, Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Rect, Size};
use incular_scroll::{ItemScrollController, ItemTarget, ScrollController};
use incular_widgets::internal::{ElementId, Key, WidgetTree};
use incular_widgets::{
    CustomScrollView, Directionality, GridView, IndexedSliver, SizedBox, Sliver, SliverGrid,
    SliverGridDelegate, SliverPadding, SliverToBoxAdapter, Widget,
};

const WIDTH: f32 = 300.;
const VIEWPORT: f32 = 400.;
const GAP: f32 = 10.;
/// Three columns in `WIDTH` with two gaps.
const TILE: f32 = (WIDTH - 2. * GAP) / 3.;

fn height(index: usize) -> f32 {
    40. + (index * 53 % 120) as f32
}

fn tile_of(index: usize, height: f32) -> Widget {
    Widget::from(
        SizedBox::new()
            .height(height)
            .child(Widget::box_(Size::new(20., 10.), Color::WHITE)),
    )
    .with_key(Key::from(index as u64))
}

fn tile(index: usize) -> Widget {
    tile_of(index, height(index))
}

fn columns(count: usize) -> SliverGridDelegate {
    SliverGridDelegate::fixed_cross_axis_count(count)
        .main_axis_spacing(GAP)
        .cross_axis_spacing(GAP)
}

/// The places of the first `count` tiles by the definition of the layout.
fn expected(count: usize) -> Vec<(f32, f32)> {
    let mut ends = [0.; 3];
    (0..count)
        .map(|index| {
            let column = (0..3).fold(0, |best, column| {
                if ends[column] < ends[best] {
                    column
                } else {
                    best
                }
            });
            let place = (column as f32 * (TILE + GAP), ends[column]);
            ends[column] += height(index) + GAP;
            place
        })
        .collect()
}

struct Mounted {
    tree: WidgetTree,
    root: ElementId,
    scroll: ScrollController,
    size: Size,
    clock: Instant,
}

impl Mounted {
    fn new(view: impl FnOnce(&ScrollController) -> Widget) -> Self {
        let scroll = ScrollController::new();
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(SizedBox::new().child(view(&scroll)).into())
            .expect("mount");
        let mut mounted = Self {
            tree,
            root,
            scroll,
            size: Size::new(WIDTH, VIEWPORT),
            clock: Instant::now(),
        };
        mounted.layout();
        mounted
    }

    fn layout(&mut self) {
        self.tree
            .layout(Constraints::tight(self.size))
            .expect("layout");
        self.tree
            .update_compositor(self.clock)
            .expect("compositor frame");
    }

    fn frame(&mut self) -> bool {
        self.clock += Duration::from_millis(16);
        let running = self.tree.pump_scroll_flings(self.clock, false);
        self.layout();
        running
    }

    fn scroll_to(&mut self, offset: f32) {
        self.scroll.jump_to(offset);
        self.layout();
    }

    fn rebuild(&mut self, view: Widget) {
        self.tree
            .update(self.root, SizedBox::new().child(view).into())
            .expect("update");
        self.layout();
    }

    /// The bounds of a mounted tile on screen.
    fn bounds(&self, index: usize) -> Option<Rect> {
        let element = self.tree.element_with_key(&Key::from(index as u64))?;
        self.tree.element_bounds(element)
    }

    /// Tiles on screen, with their bounds.
    fn visible(&self, count: usize) -> BTreeMap<usize, Rect> {
        (0..count)
            .filter_map(|index| Some((index, self.bounds(index)?)))
            .filter(|(_, bounds)| {
                bounds.origin.y < VIEWPORT && bounds.origin.y + bounds.size.height > 0.
            })
            .collect()
    }

    /// Each tile on screen has its real height, and the tiles of a column
    /// follow each other at one gap from the top of the screen to its end.
    #[track_caller]
    fn assert_columns_are_full(&self, count: usize) -> BTreeMap<usize, Rect> {
        let visible = self.visible(count);
        let mut by_column: BTreeMap<i32, Vec<Rect>> = BTreeMap::new();
        for (index, bounds) in &visible {
            assert!(
                (bounds.size.height - height(*index)).abs() < 0.1,
                "tile {index} has height {}",
                bounds.size.height
            );
            by_column
                .entry(bounds.origin.x.round() as i32)
                .or_default()
                .push(*bounds);
        }
        assert_eq!(by_column.len(), 3, "columns on screen");
        for (column, mut tiles) in by_column {
            tiles.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
            assert!(
                tiles[0].origin.y <= GAP + 0.1,
                "column {column} starts late"
            );
            for pair in tiles.windows(2) {
                let gap = pair[1].origin.y - pair[0].origin.y - pair[0].size.height;
                assert!((gap - GAP).abs() < 0.1, "a gap of {gap} in column {column}");
            }
            let last = tiles[tiles.len() - 1];
            assert!(
                last.origin.y + last.size.height >= VIEWPORT - GAP - 0.1,
                "column {column} ends early"
            );
        }
        visible
    }

    #[track_caller]
    fn assert_at_end(&self, count: usize) {
        let bottom = self
            .visible(count)
            .values()
            .map(|bounds| bounds.origin.y + bounds.size.height)
            .fold(0., f32::max);
        assert!((bottom - VIEWPORT).abs() < 0.1, "the grid ends at {bottom}");
        assert!(self.bounds(count - 1).is_some(), "the last tile is there");
    }

    #[track_caller]
    fn assert_exact(&self, count: usize) {
        let places = expected(count);
        let visible = self.visible(count);
        assert!(!visible.is_empty());
        for (index, bounds) in visible {
            let (x, y) = places[index];
            let y = y - self.scroll.offset();
            assert!(
                (bounds.origin.x - x).abs() < 0.1 && (bounds.origin.y - y).abs() < 0.1,
                "tile {index} is at {:?}, not at ({x}, {y})",
                bounds.origin
            );
        }
    }
}

fn grid(scroll: &ScrollController, count: usize) -> Widget {
    GridView::builder(count, columns(3), tile)
        .controller(scroll.clone())
        .masonry()
        .into()
}

#[test]
fn tiles_go_to_the_column_that_ends_first() {
    let view = Mounted::new(|scroll| grid(scroll, 200));
    view.assert_exact(200);
    view.assert_columns_are_full(200);
}

#[test]
fn scrolling_down_and_back_keeps_every_tile_in_its_place() {
    let mut view = Mounted::new(|scroll| grid(scroll, 300));
    let down = (0..60).map(|step| step as f32 * 97.);
    let up = (0..60).rev().map(|step| step as f32 * 97.);
    for offset in down.chain(up) {
        view.scroll_to(offset);
        view.assert_exact(300);
    }
}

#[test]
fn the_end_is_the_end_of_the_longest_column() {
    let mut view = Mounted::new(|scroll| grid(scroll, 100));
    for _ in 0..100 {
        let end = view.scroll.max_offset();
        view.scroll_to(end);
        if view.scroll.max_offset() == end {
            break;
        }
    }
    view.assert_at_end(100);
}

#[test]
fn only_tiles_near_the_viewport_are_built() {
    let built = Rc::new(RefCell::new(BTreeSet::new()));
    let mut view = Mounted::new(|scroll| {
        let built = built.clone();
        GridView::builder(100_000, columns(3), move |index| {
            built.borrow_mut().insert(index);
            tile(index)
        })
        .controller(scroll.clone())
        .masonry()
        .into()
    });
    assert!(built.borrow().len() < 60, "{}", built.borrow().len());
    built.borrow_mut().clear();
    let middle = view.scroll.max_offset() / 2.;
    view.scroll_to(middle);
    assert!(built.borrow().len() < 90, "{}", built.borrow().len());
    let first = *built.borrow().first().expect("tiles");
    assert!((40_000..60_000).contains(&first), "jumped to {first}");
    view.assert_columns_are_full(100_000);
}

#[test]
fn scrolling_up_from_a_jump_moves_nothing_on_screen() {
    let count = 2_000;
    let mut view = Mounted::new(|scroll| grid(scroll, count));
    view.scroll_to(20_000.);
    for _ in 0..60 {
        let before = view.assert_columns_are_full(count);
        view.scroll_to(view.scroll.offset() - 35.);
        let after = view.assert_columns_are_full(count);
        for (index, was) in before {
            if let Some(now) = after.get(&index) {
                assert!((now.origin.x - was.origin.x).abs() < 0.1, "tile {index}");
                assert!(
                    (now.origin.y - was.origin.y - 35.).abs() < 0.1,
                    "tile {index} moved {}",
                    now.origin.y - was.origin.y
                );
            }
        }
    }
}

#[test]
fn the_start_is_exact_again_after_a_jump() {
    let count = 400;
    let mut view = Mounted::new(|scroll| grid(scroll, count));
    view.scroll_to(3_000.);
    for _ in 0..400 {
        if view.scroll.offset() <= 0. {
            break;
        }
        view.assert_columns_are_full(count);
        view.scroll_to((view.scroll.offset() - 60.).max(0.));
    }
    assert_eq!(view.scroll.offset(), 0.);
    view.assert_exact(count);
}

#[test]
fn jumping_back_to_the_start_shows_the_first_tiles() {
    let mut view = Mounted::new(|scroll| grid(scroll, 5_000));
    view.scroll_to(40_000.);
    view.scroll_to(0.);
    view.assert_exact(5_000);
}

#[test]
fn a_tile_that_grows_pushes_only_its_own_column() {
    let extra = Rc::new(Cell::new(0.));
    let build = |scroll: &ScrollController| -> Widget {
        let extra = extra.clone();
        GridView::builder(200, columns(3), move |index| {
            tile_of(
                index,
                height(index) + if index == 1 { extra.get() } else { 0. },
            )
        })
        .controller(scroll.clone())
        .masonry()
        .into()
    };
    let mut view = Mounted::new(build);
    let before = view.visible(200);
    extra.set(75.);
    let again = build(&view.scroll);
    view.rebuild(again);
    let column = before[&1].origin.x;
    for (index, was) in before {
        let Some(now) = view.bounds(index) else {
            continue;
        };
        assert_eq!(now.origin.x, was.origin.x, "tile {index} keeps its column");
        let moved = if was.origin.x == column && index > 1 {
            75.
        } else {
            0.
        };
        assert!(
            (now.origin.y - was.origin.y - moved).abs() < 0.1,
            "tile {index}"
        );
    }
}

#[test]
fn a_rebuild_keeps_the_tiles_on_screen() {
    let mut view = Mounted::new(|scroll| grid(scroll, 1_000));
    for offset in [700., 9_000.] {
        view.scroll_to(offset);
        let (before, at) = (view.visible(1_000), view.scroll.offset());
        let more = grid(&view.scroll, 1_200);
        view.rebuild(more);
        assert_eq!(view.visible(1_000), before);
        assert_eq!(view.scroll.offset(), at);
        let fewer = grid(&view.scroll, 1_000);
        view.rebuild(fewer);
        assert_eq!(view.visible(1_000), before);
    }
}

#[test]
fn other_tiles_at_the_start_are_arranged_afresh() {
    let build = |scroll: &ScrollController, from: usize| -> Widget {
        GridView::builder(100, columns(3), move |index| tile(index + from))
            .controller(scroll.clone())
            .masonry()
            .into()
    };
    let mut view = Mounted::new(|scroll| build(scroll, 7));
    let back = build(&view.scroll, 0);
    view.rebuild(back);
    view.assert_exact(100);
}

#[test]
fn a_new_width_keeps_the_first_tile_on_screen() {
    for known in [false, true] {
        let mut view = Mounted::new(|scroll| {
            let grid = GridView::builder(2_000, columns(3), tile).controller(scroll.clone());
            if known {
                grid.masonry_extents(|index, _| height(index)).into()
            } else {
                grid.masonry().into()
            }
        });
        for offset in (0..40).map(|step| step as f32 * 200.) {
            view.scroll_to(offset);
        }
        let (first, was) = view.visible(2_000).into_iter().next().expect("tile");
        view.size = Size::new(450., VIEWPORT);
        view.layout();
        let now = view.bounds(first).expect("the tile stays");
        assert!((now.origin.y - was.origin.y).abs() < 0.1, "{was:?} {now:?}");
        assert!((now.size.width - (450. - 2. * GAP) / 3.).abs() < 0.1);
        view.assert_columns_are_full(2_000);
    }
}

#[test]
fn known_extents_place_every_tile_exactly_without_building_it() {
    let built = Rc::new(RefCell::new(BTreeSet::new()));
    let widths = Rc::new(Cell::new(0.));
    let mut view = Mounted::new(|scroll| {
        let (built, widths) = (built.clone(), widths.clone());
        GridView::builder(3_000, columns(3), move |index| {
            built.borrow_mut().insert(index);
            tile(index)
        })
        .controller(scroll.clone())
        .masonry_extents(move |index, width| {
            widths.set(width);
            height(index)
        })
        .into()
    });
    assert!((widths.get() - TILE).abs() < 0.01);
    view.scroll_to(50_000.);
    view.assert_exact(3_000);
    view.assert_columns_are_full(3_000);
    assert!(built.borrow().len() < 120, "{}", built.borrow().len());
}

#[test]
fn a_sliver_masonry_grid_scrolls_with_its_neighbours() {
    let mut view = Mounted::new(|scroll| {
        let slivers: Vec<Box<dyn Sliver>> = vec![
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(150.))),
            Box::new(SliverPadding::new(
                EdgeInsets::symmetric(0., 20.),
                SliverGrid::builder(40, columns(3), tile).masonry(),
            )),
            Box::new(SliverToBoxAdapter::new(tile_of(999, 80.))),
        ];
        CustomScrollView::new(slivers)
            .controller(scroll.clone())
            .into()
    });
    assert!((view.bounds(0).expect("first").origin.y - 170.).abs() < 0.1);
    for _ in 0..40 {
        view.scroll_to(view.scroll.offset() + 150.);
    }
    let places = expected(40);
    let end = (0..40).fold(0., |end: f32, index| {
        end.max(places[index].1 + height(index))
    });
    let after = view.bounds(999).expect("the next sliver");
    assert!((after.origin.y + view.scroll.offset() - (170. + end + 20.)).abs() < 0.1);
}

#[test]
fn a_builder_without_a_count_ends_the_grid() {
    let mut view = Mounted::new(|scroll| {
        GridView::builder_unbounded(columns(3), |index| (index < 57).then(|| tile(index)))
            .controller(scroll.clone())
            .masonry()
            .into()
    });
    view.assert_exact(57);
    for _ in 0..40 {
        view.scroll_to((view.scroll.offset() + 200.).min(view.scroll.max_offset()));
    }
    view.assert_at_end(57);
    view.assert_exact(57);
}

#[test]
fn a_few_tiles_or_none_leave_columns_empty() {
    for count in [0, 1, 2] {
        let view = Mounted::new(|scroll| grid(scroll, count));
        assert_eq!(view.visible(count).len(), count);
        assert_eq!(view.scroll.max_offset(), 0.);
    }
}

#[test]
fn shrink_wrap_takes_the_height_of_the_longest_column() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            GridView::builder(7, columns(3), tile)
                .shrink_wrap(true)
                .masonry()
                .into(),
        )
        .expect("mount");
    tree.layout(Constraints::new(WIDTH, WIDTH, 0., 5_000.))
        .expect("layout");
    let places = expected(7);
    let end = (0..7).fold(0., |end: f32, index| {
        end.max(places[index].1 + height(index))
    });
    let size = tree.element_bounds(root).expect("bounds").size;
    assert!(
        (size.height - end).abs() < 0.1,
        "{} is not {end}",
        size.height
    );
}

#[test]
fn a_horizontal_grid_fills_rows_and_rtl_starts_at_the_right() {
    let wide = |index: usize| -> Widget {
        Widget::from(
            SizedBox::new()
                .width(height(index))
                .child(Widget::box_(Size::new(10., 10.), Color::WHITE)),
        )
        .with_key(Key::from(index as u64))
    };
    let view = Mounted::new(|scroll| {
        GridView::builder(60, columns(2), wide)
            .controller(scroll.clone())
            .scroll_direction(Axis::Horizontal)
            .masonry()
            .into()
    });
    let lane = (VIEWPORT - GAP) / 2.;
    let second = view.bounds(1).expect("second").origin;
    assert!((second.x, second.y - lane - GAP) == (0., 0.), "{second:?}");
    assert!((view.bounds(0).expect("first").size.width - height(0)).abs() < 0.1);

    let view =
        Mounted::new(|scroll| Directionality::new(TextDirection::Rtl, grid(scroll, 60)).into());
    let first = view.bounds(0).expect("first").origin;
    assert!((first.x - (WIDTH - TILE)).abs() < 0.1, "{first:?}");
}

/// Tiles may have no extent while their content loads, and a window takes any
/// number of those.
#[test]
fn empty_tiles_do_not_build_the_whole_grid() {
    let (loaded, built) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
    let bare = || SliverGridDelegate::fixed_cross_axis_count(3);
    let tiles = || {
        let (loaded, built) = (loaded.clone(), built.clone());
        move |index| {
            built.set(built.get() + 1);
            tile_of(index, if loaded.get() { 50. } else { 0. })
        }
    };
    let counted = |scroll: &ScrollController| -> Widget {
        GridView::builder(1_000_000, bare(), tiles())
            .controller(scroll.clone())
            .masonry()
            .into()
    };
    let mut view = Mounted::new(counted);
    assert!(built.get() < 1_000, "built {}", built.get());

    built.set(0);
    Mounted::new(|scroll| {
        let tile = tiles();
        GridView::builder_unbounded(bare(), move |index| Some(tile(index)))
            .controller(scroll.clone())
            .masonry()
            .into()
    });
    assert!(built.get() < 1_000, "built {} without a count", built.get());

    loaded.set(true);
    let scroll = view.scroll.clone();
    view.rebuild(counted(&scroll));
    assert_eq!(view.visible(100).len(), 3 * VIEWPORT as usize / 50);
}

#[test]
fn known_extents_of_zero_have_an_end() {
    let built = Rc::new(Cell::new(0));
    let count = built.clone();
    Mounted::new(|scroll| {
        GridView::builder_unbounded(
            SliverGridDelegate::fixed_cross_axis_count(3),
            move |index| {
                count.set(count.get() + 1);
                Some(tile(index))
            },
        )
        .controller(scroll.clone())
        .masonry_extents(|_, _| 0.)
        .into()
    });
    assert!(built.get() < 1_000, "built {}", built.get());
}

fn addressed(scroll: &ScrollController, items: &ItemScrollController, count: usize) -> Widget {
    GridView::builder(count, columns(3), tile)
        .controller(scroll.clone())
        .item_controller(items)
        .masonry()
        .into()
}

#[track_caller]
fn assert_target(view: &Mounted, items: &ItemScrollController, index: usize, leading: f32) {
    let position = items.item_position(index).expect("item position");
    let bounds = view.bounds(index).expect("mounted target");
    assert!(
        (position.leading - leading).abs() < (view.scroll.offset().abs() * f32::EPSILON).max(0.15),
        "target {index} at {}, wanted {leading}",
        position.leading
    );
    assert!(
        (bounds.origin.y - position.leading).abs() < 0.15,
        "target bounds {bounds:?}, position {position:?}"
    );
    assert!((position.trailing - position.leading - bounds.size.height).abs() < 0.15);
}

#[test]
fn addressed_masonry_starts_deep_without_building_prefix() {
    let items = ItemScrollController::starting_at(ItemTarget::centered(500_000));
    let built = Rc::new(RefCell::new(BTreeSet::new()));
    let view = Mounted::new(|scroll| {
        let built = built.clone();
        GridView::builder(1_000_000, columns(3), move |index| {
            built.borrow_mut().insert(index);
            tile(index)
        })
        .controller(scroll.clone())
        .item_controller(&items)
        .masonry()
        .into()
    });
    assert_target(&view, &items, 500_000, (VIEWPORT - height(500_000)) / 2.);
    assert!(built.borrow().len() < 150, "built {}", built.borrow().len());
    assert!(*built.borrow().first().unwrap() > 499_900);
    eprintln!(
        "deep 1M tile grid: {} distinct builders, first {}, last {}",
        built.borrow().len(),
        built.borrow().first().unwrap(),
        built.borrow().last().unwrap()
    );
    assert_eq!(
        items.visible_indices(),
        items
            .visible_items()
            .filter(|&i| view
                .bounds(i)
                .is_some_and(|b| b.origin.y < VIEWPORT - 0.01 && b.origin.y + b.size.height > 0.01))
            .collect::<Vec<_>>()
    );
}

#[test]
fn addressed_masonry_jumps_align_and_clamp() {
    let items = ItemScrollController::new();
    let mut view = Mounted::new(|scroll| addressed(scroll, &items, 2_000));
    for (index, alignment) in [(900, 0.), (1200, 0.5), (99, 1.), (0, 0.)] {
        items.jump_to(ItemTarget { index, alignment });
        view.layout();
        assert_target(&view, &items, index, alignment * (VIEWPORT - height(index)));
        view.assert_columns_are_full(2_000);
    }
    items.jump_to(usize::MAX);
    view.layout();
    assert!(items.visible_indices().contains(&1999));
    assert!(items.item_position(2000).is_none());
    view.assert_at_end(2000);
}

#[test]
fn addressed_known_masonry_keeps_exact_prefix_geometry() {
    let items = ItemScrollController::starting_at(ItemTarget::trailing(4_000));
    let built = Rc::new(Cell::new(0));
    let mut view = Mounted::new(|scroll| {
        let built = built.clone();
        GridView::builder(10_000, columns(3), move |index| {
            built.set(built.get() + 1);
            tile(index)
        })
        .masonry_extents(|index, _| height(index))
        .controller(scroll.clone())
        .item_controller(&items)
        .into()
    });
    assert_target(&view, &items, 4_000, VIEWPORT - height(4000));
    let exact = expected(10_000);
    assert!((view.scroll.offset() - (exact[4000].1 - VIEWPORT + height(4000))).abs() < 0.1);
    assert!(built.get() < 150, "built {}", built.get());
    items.jump_to(700);
    view.layout();
    assert_target(&view, &items, 700, 0.);
    assert!((view.scroll.offset() - exact[700].1).abs() < 0.1);
}

#[test]
fn addressed_masonry_reports_sparse_visible_indices_and_changes() {
    let items = ItemScrollController::new();
    let mut view = Mounted::new(|scroll| {
        GridView::builder(100, columns(3), |index| {
            tile_of(index, if index == 0 { 900. } else { 40. })
        })
        .controller(scroll.clone())
        .item_controller(&items)
        .masonry()
        .into()
    });
    let updates = Rc::new(RefCell::new(Vec::new()));
    let _subscription = items.on_visible_indices_changed({
        let updates = updates.clone();
        move |indices| updates.borrow_mut().push(indices)
    });
    view.scroll_to(350.);
    let expected: Vec<_> = view.visible(100).into_keys().collect();
    assert!(expected.contains(&0));
    assert!(!expected.contains(&1));
    assert_eq!(items.visible_indices(), expected);
    assert_eq!(items.visible_items().start, 0);
    assert_eq!(updates.borrow().last(), Some(&expected));
    view.layout();
    assert_eq!(updates.borrow().len(), 1);
}

#[test]
fn addressed_masonry_animates_and_interrupts() {
    let items = ItemScrollController::new();
    let mut view = Mounted::new(|scroll| addressed(scroll, &items, 10_000));
    let completion = items.animate_to_completion(
        ItemTarget::centered(700),
        Duration::from_millis(300),
        Curve::Linear,
    );
    let mut frames = 0;
    while view.frame() {
        frames += 1;
        assert!(frames < 40);
    }
    assert!(completion.is_complete());
    assert!(frames > 10);
    assert_target(&view, &items, 700, (VIEWPORT - height(700)) / 2.);
    let cancelled = items.animate_to_completion(5000, Duration::from_millis(300), Curve::EaseInOut);
    for _ in 0..4 {
        view.frame();
    }
    items.jump_to(40);
    for _ in 0..4 {
        view.frame();
    }
    assert!(cancelled.is_complete());
    assert_target(&view, &items, 40, 0.);
}

#[test]
fn addressed_masonry_resolves_optional_end_and_detaches() {
    let items = ItemScrollController::starting_at(900);
    let built = Rc::new(Cell::new(0));
    let mut view = Mounted::new(|scroll| {
        GridView::builder_unbounded(columns(3), {
            let built = built.clone();
            move |index| {
                built.set(built.get() + 1);
                (index < 100).then(|| tile(index))
            }
        })
        .masonry()
        .item_controller(&items)
        .controller(scroll.clone())
        .into()
    });
    assert!(items.visible_indices().contains(&99));
    assert!(items.item_position(100).is_none());
    assert!(built.get() < 150);
    view.rebuild(SizedBox::new().into());
    assert!(!items.is_attached());
    assert!(items.visible_indices().is_empty());
    assert!(items.item_position(99).is_none());
    items.jump_to(55);
    let replacement = addressed(&view.scroll, &items, 100);
    view.rebuild(replacement);
    assert_target(&view, &items, 55, 0.);
}

#[test]
fn addressed_known_distant_prefix_is_bounded_and_interruptible() {
    let items = ItemScrollController::starting_at(250_000);
    let extents = Rc::new(Cell::new(0));
    let built = Rc::new(Cell::new(0));
    let mut view = Mounted::new(|scroll| {
        GridView::builder(1_000_000, columns(3), {
            let built = built.clone();
            move |index| {
                built.set(built.get() + 1);
                tile(index)
            }
        })
        .masonry_extents({
            let extents = extents.clone();
            move |index, _| {
                extents.set(extents.get() + 1);
                height(index)
            }
        })
        .item_controller(&items)
        .controller(scroll.clone())
        .into()
    });
    assert!(extents.get() < 101_000, "first frame: {}", extents.get());
    assert!(view.tree.has_pending_sliver_updates());
    eprintln!(
        "known 250k seek first frame: {} extent calls, {} widget builders",
        extents.get(),
        built.get()
    );
    for _ in 0..4 {
        if !view.tree.has_pending_sliver_updates() {
            break;
        }
        view.layout();
    }
    assert_target(&view, &items, 250_000, 0.);
    assert!(built.get() < 300, "built {}", built.get());
    eprintln!(
        "known 250k landed: {} extent calls, {} widget builders",
        extents.get(),
        built.get()
    );

    items.jump_to(900_000);
    view.layout();
    assert!(view.tree.has_pending_sliver_updates());
    view.scroll.scroll_by(20.);
    view.layout();
    assert!(!view.tree.has_pending_sliver_updates());
    assert!(!items.visible_indices().contains(&900_000));
}

#[test]
fn addressed_masonry_horizontal_reverse_rtl_and_sliver() {
    for reverse in [false, true] {
        for direction in [TextDirection::Ltr, TextDirection::Rtl] {
            let items = ItemScrollController::starting_at(ItemTarget::centered(200));
            let view = Mounted::new(|scroll| {
                Directionality::new(
                    direction,
                    GridView::builder(1000, columns(2), |index| {
                        Widget::from(
                            SizedBox::new()
                                .width(height(index))
                                .child(Widget::box_(Size::new(10., 10.), Color::WHITE)),
                        )
                        .with_key(Key::from(index as u64))
                    })
                    .masonry()
                    .scroll_direction(Axis::Horizontal)
                    .reverse(reverse)
                    .item_controller(&items)
                    .controller(scroll.clone()),
                )
                .into()
            });
            let bounds = view.bounds(200).expect("target");
            let position = items.item_position(200).unwrap();
            assert!((bounds.origin.x + bounds.size.width / 2. - WIDTH / 2.).abs() < 0.1);
            assert!((position.leading - (WIDTH - height(200)) / 2.).abs() < 0.1);
            assert!(items.visible_indices().contains(&200));
        }
    }
    let items = ItemScrollController::starting_at(400);
    let view = Mounted::new(|scroll| {
        let slivers: Vec<Box<dyn Sliver>> = vec![
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(60.))),
            Box::new(
                SliverGrid::builder(1000, columns(3), tile)
                    .masonry()
                    .item_controller(&items),
            ),
        ];
        CustomScrollView::new(slivers)
            .controller(scroll.clone())
            .into()
    });
    assert_target(&view, &items, 400, 0.);
}

#[test]
fn addressed_masonry_empty_then_data_and_rebuild_resize() {
    let items = ItemScrollController::starting_at(400);
    let mut view = Mounted::new(|scroll| addressed(scroll, &items, 0));
    assert!(items.visible_indices().is_empty());
    let next = addressed(&view.scroll, &items, 1000);
    view.rebuild(next);
    assert_target(&view, &items, 400, 0.);
    view.size = Size::new(440., VIEWPORT);
    view.layout();
    items.jump_to(ItemTarget::centered(420));
    view.layout();
    assert_target(&view, &items, 420, (VIEWPORT - height(420)) / 2.);
    let shifted: Widget = GridView::builder(1001, columns(3), |index| {
        if index == 0 {
            tile_of(1000, 37.)
        } else {
            tile(index - 1)
        }
    })
    .find_child_index_callback(|key| {
        let Key::Value(index) = key else {
            return None;
        };
        Some(if *index == 1000 {
            0
        } else {
            *index as usize + 1
        })
    })
    .masonry()
    .item_controller(&items)
    .controller(view.scroll.clone())
    .into();
    view.rebuild(shifted);
    items.jump_to(421);
    view.layout();
    let position = items.item_position(421).unwrap();
    let bounds = view.bounds(420).expect("keyed tile after insertion");
    assert!(position.leading.abs() < 0.1 && bounds.origin.y.abs() < 0.1);
    assert!((position.trailing - position.leading - height(420)).abs() < 0.1);

    // Swap two keys in the current run and address the moved key by its
    // new index. Its descriptor and measured height must move together.
    let reordered: Widget = GridView::builder(1001, columns(3), |index| match index {
        0 => tile_of(1000, 37.),
        421 => tile(422),
        423 => tile(420),
        _ => tile(index - 1),
    })
    .find_child_index_callback(|key| {
        let Key::Value(index) = key else {
            return None;
        };
        Some(match *index {
            1000 => 0,
            420 => 423,
            422 => 421,
            other => other as usize + 1,
        })
    })
    .masonry()
    .item_controller(&items)
    .controller(view.scroll.clone())
    .into();
    view.rebuild(reordered);
    items.jump_to(423);
    view.layout();
    let position = items.item_position(423).unwrap();
    let bounds = view.bounds(420).expect("keyed tile after reorder");
    assert!(position.leading.abs() < 0.1 && bounds.origin.y.abs() < 0.1);
    assert!((position.trailing - position.leading - height(420)).abs() < 0.1);
}

#[test]
fn addressed_masonry_observes_holes_inside_an_unchanged_range() {
    let items = ItemScrollController::new();
    let build = |scroll: &ScrollController| -> Widget {
        GridView::builder(5, columns(3), |i| {
            tile_of(i, [900., 900., 20., 20., 900.][i])
        })
        .masonry()
        .item_controller(&items)
        .controller(scroll.clone())
        .into()
    };
    let mut view = Mounted::new(build);
    assert_eq!(items.visible_indices(), [0, 1, 2, 3, 4]);
    let exact = Rc::new(RefCell::new(Vec::new()));
    let ranges = Rc::new(Cell::new(0));
    let _indices = items.on_visible_indices_changed({
        let exact = exact.clone();
        move |indices| exact.borrow_mut().push(indices)
    });
    let _range = items.on_visible_items_changed({
        let ranges = ranges.clone();
        move |_| ranges.set(ranges.get() + 1)
    });
    view.scroll_to(40.);
    assert_eq!(items.visible_items(), 0..5);
    assert_eq!(items.visible_indices(), [0, 1, 3, 4]);
    view.scroll_to(70.);
    assert_eq!(items.visible_items(), 0..5);
    assert_eq!(items.visible_indices(), [0, 1, 4]);
    let rebuilt = build(&view.scroll);
    view.rebuild(rebuilt);
    assert_eq!(*exact.borrow(), [vec![0, 1, 3, 4], vec![0, 1, 4]]);
    assert_eq!(ranges.get(), 0);
}

#[test]
fn addressed_empty_tiles_do_not_report_estimated_visibility_or_build_the_grid() {
    let items = ItemScrollController::starting_at(500_000);
    let built = Rc::new(Cell::new(0));
    let _view = Mounted::new(|scroll| {
        GridView::builder(1_000_000, SliverGridDelegate::fixed_cross_axis_count(3), {
            let built = built.clone();
            move |index| {
                built.set(built.get() + 1);
                tile_of(index, 0.)
            }
        })
        .masonry()
        .item_controller(&items)
        .controller(scroll.clone())
        .into()
    });
    assert!(
        items.visible_indices().is_empty(),
        "{:?}",
        items.visible_indices()
    );
    assert!(built.get() < 1_000, "built {}", built.get());
}

#[test]
fn addressed_masonry_fallback_keeps_nested_lane_visibility_separate() {
    let empty = ItemScrollController::starting_at(500_000);
    let filled = ItemScrollController::new();
    let view = Mounted::new(|scroll| {
        let lanes: Vec<Box<dyn Sliver>> = vec![
            Box::new(incular_widgets::DecoratedSliver::new(
                incular_rendering::Decoration::default(),
                SliverGrid::builder(
                    1_000_000,
                    SliverGridDelegate::fixed_cross_axis_count(2),
                    |index| tile_of(index, 0.),
                )
                .masonry()
                .item_controller(&empty),
            )),
            Box::new(
                SliverGrid::builder(
                    1_000_000,
                    SliverGridDelegate::fixed_cross_axis_count(2),
                    |index| tile_of(index + 2_000_000, 80.),
                )
                .masonry()
                .item_controller(&filled),
            ),
        ];
        CustomScrollView::new([
            Box::new(incular_widgets::SliverCrossAxisGroup::new(lanes)) as Box<dyn Sliver>
        ])
        .controller(scroll.clone())
        .into()
    });
    assert!(
        empty.visible_indices().is_empty(),
        "{:?}",
        empty.visible_indices()
    );
    let indices = filled.visible_indices();
    assert!(!indices.is_empty());
    for index in indices {
        let bounds = view
            .bounds(index + 2_000_000)
            .expect("visible filled lane tile");
        assert!(bounds.origin.y < VIEWPORT && bounds.origin.y + bounds.size.height > 0.);
        assert_eq!(bounds.size.height, 80.);
        let position = filled.item_position(index).unwrap();
        assert!((position.leading - bounds.origin.y).abs() < 0.1);
    }
}

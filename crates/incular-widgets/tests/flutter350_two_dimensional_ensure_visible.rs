use std::rc::Rc;

use incular_config::{AxisDirection, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_widgets::{
    CacheExtentStyle, ChildVicinity, EnsureVisible, GlobalKey, ScrollController,
    ScrollPositionAlignmentPolicy, Scrollable, TwoDimensionalChildDelegate,
    TwoDimensionalScrollView, Widget, internal::WidgetTree,
};

struct Grid {
    tree: WidgetTree,
    keys: Rc<Vec<GlobalKey>>,
    scroll: [ScrollController; 2],
}

impl Grid {
    fn new(h: AxisDirection, v: AxisDirection) -> Self {
        let keys = Rc::new((0..36).map(|_| GlobalKey::new()).collect::<Vec<_>>());
        let delegate = TwoDimensionalChildDelegate::new(6, 6, {
            let keys = keys.clone();
            move |cell| {
                Some(
                    Widget::box_(Size::new(200.0, 200.0), Color::WHITE)
                        .with_key(keys[cell.y_index * 6 + cell.x_index]),
                )
            }
        });
        let mut view = TwoDimensionalScrollView::new(delegate, 200.0, 200.0);
        view.viewport_mut().set_axis_directions(h, v);
        view.viewport_mut()
            .set_cache_extent(500.0, CacheExtentStyle::Pixels);
        let mut grid = Self {
            tree: WidgetTree::new(),
            keys,
            scroll: [
                view.scrollable().horizontal_controller(),
                view.scrollable().vertical_controller(),
            ],
        };
        grid.tree.mount(view.into()).unwrap();
        grid.frame();
        grid
    }

    fn frame(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(800.0, 600.0)))
            .unwrap();
        self.tree.update_compositor(Instant::now()).unwrap();
    }

    fn rect(&self, cell: ChildVicinity) -> Rect {
        let key = self.keys[cell.y_index * 6 + cell.x_index];
        let element = self.tree.element_with_key(&key.into()).unwrap();
        self.tree.element_bounds(element).unwrap()
    }

    fn reveal(&mut self, cell: ChildVicinity, options: EnsureVisible, moved: bool) {
        let key = self.keys[cell.y_index * 6 + cell.x_index];
        let element = self.tree.element_with_key(&key.into()).unwrap();
        assert_eq!(
            Scrollable::ensure_visible(&self.tree, element, options),
            usize::from(moved)
        );
        self.frame();
    }

    fn offsets(&self) -> (f32, f32) {
        (self.scroll[0].offset(), self.scroll[1].offset())
    }
}

fn rect(x: f32, y: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(200.0, 200.0))
}

#[test]
fn explicit_alignment_and_keep_at_end_apply_to_the_respective_positions() {
    let mut grid = Grid::new(AxisDirection::Right, AxisDirection::Down);
    let origin = ChildVicinity::new(0, 0);
    let far = ChildVicinity::new(0, 3);
    grid.reveal(origin, EnsureVisible::new(), false);
    assert_eq!(grid.rect(origin), rect(0.0, 0.0));
    assert_eq!(grid.rect(far), rect(0.0, 600.0));
    grid.reveal(far, EnsureVisible::new(), true);
    assert_eq!(grid.rect(far), rect(0.0, 0.0));
    assert_eq!(grid.offsets(), (0.0, 600.0));
    grid.reveal(far, EnsureVisible::new(), false);

    let mut grid = Grid::new(AxisDirection::Right, AxisDirection::Down);
    let near = ChildVicinity::new(1, 0);
    let far = ChildVicinity::new(5, 0);
    grid.reveal(near, EnsureVisible::new(), true);
    assert_eq!(grid.rect(near), rect(0.0, 0.0));
    assert_eq!(grid.rect(far), rect(800.0, 0.0));
    let keep =
        EnsureVisible::new().alignment_policy(ScrollPositionAlignmentPolicy::KeepVisibleAtEnd);
    grid.reveal(far, keep.clone(), true);
    assert_eq!(grid.rect(far), rect(600.0, 0.0));
    assert_eq!(grid.offsets(), (400.0, 0.0));
    grid.reveal(far, keep, false);
}

#[test]
fn explicit_reverse_axis_alignment_places_cells_at_the_scroll_leading_side() {
    for (directions, far, origin, before, after, offsets) in [
        (
            (AxisDirection::Right, AxisDirection::Up),
            ChildVicinity::new(0, 3),
            rect(0.0, 400.0),
            rect(0.0, -200.0),
            rect(0.0, 400.0),
            (0.0, 600.0),
        ),
        (
            (AxisDirection::Left, AxisDirection::Down),
            ChildVicinity::new(4, 0),
            rect(600.0, 0.0),
            rect(-200.0, 0.0),
            rect(200.0, 0.0),
            (400.0, 0.0),
        ),
    ] {
        let mut grid = Grid::new(directions.0, directions.1);
        grid.reveal(ChildVicinity::new(0, 0), EnsureVisible::new(), false);
        assert_eq!(grid.rect(ChildVicinity::new(0, 0)), origin);
        assert_eq!(grid.rect(far), before);
        grid.reveal(far, EnsureVisible::new(), true);
        assert_eq!(grid.rect(far), after);
        assert_eq!(grid.offsets(), offsets);
        grid.reveal(far, EnsureVisible::new(), false);
    }
}

#[test]
fn explicit_reveal_uses_both_positions_without_the_implicit_rectangle_handoff() {
    for (directions, near_at, far_before, final_at) in [
        (
            (AxisDirection::Right, AxisDirection::Down),
            rect(0.0, 0.0),
            rect(800.0, 600.0),
            rect(600.0, 400.0),
        ),
        (
            (AxisDirection::Left, AxisDirection::Up),
            rect(600.0, 400.0),
            rect(-200.0, -200.0),
            rect(0.0, 0.0),
        ),
    ] {
        let mut grid = Grid::new(directions.0, directions.1);
        let near = ChildVicinity::new(1, 1);
        let far = ChildVicinity::new(5, 4);
        grid.reveal(near, EnsureVisible::new(), true);
        assert_eq!(grid.rect(near), near_at);
        assert_eq!(grid.rect(far), far_before);
        grid.reveal(far, EnsureVisible::new().alignment(1.0), true);
        assert_eq!(grid.rect(far), final_at);
        assert_eq!(grid.offsets(), (400.0, 400.0));
        grid.reveal(far, EnsureVisible::new().alignment(1.0), false);
    }
}

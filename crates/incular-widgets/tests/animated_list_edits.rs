//! A long animated list takes edits in place. Its rows have to end up where a
//! list puts them that starts over after each edit.

#[path = "common/visible.rs"]
mod visible;

use std::time::Duration;

use incular_config::Constraints;
use incular_core::{Color, Rect, Size, time::Instant};
use incular_widgets::internal::{ScrollController, Sliver, WidgetTree};
use incular_widgets::{
    AnimatedItem, CustomScrollView, SliverAnimatedList, SliverAnimatedListController, Widget,
};

const ROWS: usize = 700;

fn row(id: u64) -> Widget {
    let shade = (id % 251) as u8;
    Widget::box_(
        Size::new(200., 20. + (id % 7) as f32 * 1.5),
        Color::rgba(shade, 9, 9, 255),
    )
}

struct List {
    rows: SliverAnimatedListController,
    scroll: ScrollController,
    tree: WidgetTree,
}

impl List {
    /// A list that looks children up by key starts over with each edit. No row
    /// here has a key, so nothing else about it differs.
    fn new(starts_over: bool, builder_animates: bool) -> Self {
        let rows = SliverAnimatedListController::new(ROWS);
        let scroll = ScrollController::new();
        let mut list = if builder_animates {
            SliverAnimatedList::animated(ROWS, |_, item: AnimatedItem| {
                let size = 20. + (item.id % 7) as f32 * 1.5;
                Widget::box_(Size::new(200., size * item.value), Color::BLACK)
            })
        } else {
            SliverAnimatedList::new(ROWS, |index| row(index as u64))
        }
        .controller(rows.clone());
        if starts_over {
            list = list.find_child_index_callback(|_| None);
        }
        let mut tree = WidgetTree::new();
        tree.mount(
            CustomScrollView::new(vec![Box::new(list) as Box<dyn Sliver>])
                .controller(scroll.clone())
                .into(),
        )
        .expect("mount");
        Self { rows, scroll, tree }
    }

    fn frame(&mut self, now: Instant) -> (f32, f32, Vec<Rect>) {
        self.tree.tick_animations(now);
        self.tree
            .layout(Constraints::tight(Size::new(200., 300.)))
            .expect("layout");
        self.tree.update_compositor(now).expect("compositor");
        let root = self.tree.root().expect("root");
        let children = self.tree.children(root).expect("rows");
        (
            self.scroll.offset(),
            self.scroll.max_offset(),
            children
                .iter()
                .map(|&child| self.tree.element_bounds(child).expect("laid out"))
                .collect(),
        )
    }
}

fn edits_agree(builder_animates: bool) {
    let mut lists = [false, true].map(|starts_over| List::new(starts_over, builder_animates));
    let mut random = 11_u32;
    let mut below = |limit: usize| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) as usize % limit
    };
    let start = Instant::now();
    for step in 0..400_u64 {
        let now = start + Duration::from_millis(step * 45);
        let live = lists[0].rows.live_item_count();
        let (edit, at, many) = (below(9), below(live), 1 + below(5));
        for list in &mut lists {
            let duration = Duration::from_millis(200);
            match edit {
                0..3 => assert!(list.rows.insert_at(0, now)),
                3 => assert_eq!(list.rows.insert_all_at(at, many, now, duration), many),
                4 => assert!(list.rows.remove_at(at, now)),
                5 => assert!(list.rows.remove_at_with_builder_and_duration(
                    at.min(8),
                    now,
                    duration,
                    |item: AnimatedItem| Widget::box_(
                        Size::new(200., 12. * item.value),
                        Color::WHITE
                    ),
                )),
                6 => {
                    list.scroll.jump_to(at as f32 * 9.);
                }
                // Complete an insertion before it is ever laid out.
                7 => {
                    assert!(list.rows.insert_at(at, now - Duration::from_secs(1)));
                    list.rows.tick(now);
                }
                _ => {}
            }
        }
        let [edited, started_over] = lists.each_mut().map(|list| list.frame(now));
        assert_eq!(edited, started_over, "step {step}, edit {edit}");
        let [edited, started_over] = lists
            .each_mut()
            .map(|list| visible::visible(&list.tree.paint()));
        assert!(edited == started_over, "step {step} paints something else");
    }
}

#[test]
fn edits_of_a_long_list_agree_with_starting_over() {
    edits_agree(false);
}

#[test]
fn edits_agree_when_the_builder_sizes_its_rows() {
    edits_agree(true);
}

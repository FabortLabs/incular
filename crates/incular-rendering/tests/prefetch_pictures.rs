//! A flatten hands out the pictures it culled within `PREFETCH_MARGIN` of a
//! clip, placed as they would be drawn, so renderers can prepare them
//! before they scroll into view.

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::*;

const ROW: f32 = 10.;
const ROWS: usize = 100;
const INSET: Offset = Offset::new(2., 1.);

fn viewport() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(100., 40.))
}

fn near() -> Rect {
    let viewport = viewport();
    Rect::from_origin_size(
        Offset::new(-PREFETCH_MARGIN, -PREFETCH_MARGIN),
        Size::new(
            viewport.size.width + PREFETCH_MARGIN * 2.,
            viewport.size.height + PREFETCH_MARGIN * 2.,
        ),
    )
}

fn row_bounds() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(50., ROW - 2.))
}

/// A clipped, scrolled list of rows. `nested` places each row's picture
/// under a transform of its own, so the clip culls whole row subtrees;
/// otherwise the rows are pictures placed directly, which the row index
/// culls by range.
struct List {
    tree: LayerTree,
    scroll: LayerId,
    rows: Vec<LayerId>,
}

impl List {
    fn new(nested: bool) -> Self {
        let mut tree = LayerTree::new();
        let rows: Vec<_> = (0..ROWS)
            .map(|index| {
                let mut list = DisplayList::new();
                list.push(PaintCommand::Rect {
                    rect: row_bounds(),
                    color: Color::rgba(index as u8, 0, 0, 255),
                });
                let picture = tree.create_picture(list, row_bounds());
                let at = Offset::new(INSET.x, index as f32 * ROW + INSET.y);
                if nested {
                    let row = tree.create_transform(Transform::translation(Offset::new(
                        0.,
                        index as f32 * ROW,
                    )));
                    let inset = tree.create_transform(Transform::translation(INSET));
                    tree.set_children(inset, vec![picture]);
                    tree.set_children(row, vec![inset]);
                    row
                } else {
                    let row = tree.create_transform(Transform::translation(at));
                    tree.set_children(row, vec![picture]);
                    row
                }
            })
            .collect();
        let scroll = tree.create_transform(Transform::IDENTITY);
        tree.set_children(scroll, rows.clone());
        let clip = tree.create_clip_rect(viewport());
        tree.set_children(clip, vec![scroll]);
        tree.set_root(clip);
        Self { tree, scroll, rows }
    }

    fn scroll_to(&mut self, y: f32) {
        self.tree
            .update_transform(self.scroll, Transform::translation(Offset::new(0., -y)));
    }

    /// The row each prefetched picture draws, in prefetch order, checking
    /// its transform places it exactly where its row is drawn.
    fn prefetched(&mut self, scrolled: f32) -> Vec<usize> {
        let list = self.tree.flatten();
        list.prefetch_pictures()
            .iter()
            .map(|prefetch| {
                let red = match prefetch.picture().commands() {
                    [PaintCommand::Rect { color, .. }] => color.red,
                    other => panic!("unexpected picture {other:?}"),
                };
                let index = usize::from(red);
                let placed = prefetch.transform().translation_offset();
                assert_eq!(
                    placed,
                    Offset::new(INSET.x, index as f32 * ROW + INSET.y - scrolled),
                    "row {index}"
                );
                index
            })
            .collect()
    }
}

/// Rows the clip culls whose bounds meet the prefetch margin.
fn expected(scrolled: f32) -> Vec<usize> {
    (0..ROWS)
        .filter(|&index| {
            let bounds = Rect::from_origin_size(
                Offset::new(INSET.x, index as f32 * ROW + INSET.y - scrolled),
                row_bounds().size,
            );
            !viewport().intersects(bounds) && near().intersects(bounds)
        })
        .collect()
}

fn sorted(mut rows: Vec<usize>) -> Vec<usize> {
    rows.sort_unstable();
    rows
}

#[test]
fn culled_rows_within_the_margin_are_handed_out() {
    for nested in [false, true] {
        let mut list = List::new(nested);
        let rows = list.prefetched(0.);
        assert!(!rows.is_empty());
        assert_eq!(sorted(rows), expected(0.), "nested: {nested}");
    }
}

#[test]
fn rows_on_both_sides_follow_the_scroll() {
    for nested in [false, true] {
        let mut list = List::new(nested);
        list.scroll_to(405.);
        let rows = list.prefetched(405.);
        let want = expected(405.);
        assert!(want.iter().any(|&row| row < 40) && want.iter().any(|&row| row > 45));
        assert_eq!(sorted(rows), want, "nested: {nested}");
    }
}

#[test]
fn indexed_rows_come_nearest_first() {
    let mut list = List::new(false);
    list.scroll_to(405.);
    let rows = list.prefetched(405.);
    // The row just below the viewport, then further down; then the row
    // just above it, then further up.
    let below: Vec<_> = rows.iter().copied().take_while(|&row| row > 40).collect();
    let above: Vec<_> = rows[below.len()..].to_vec();
    assert!(below.windows(2).all(|pair| pair[0] < pair[1]), "{rows:?}");
    assert!(above.windows(2).all(|pair| pair[0] > pair[1]), "{rows:?}");
    assert_eq!(below.len() + above.len(), rows.len());
}

#[test]
fn an_unchanged_set_keeps_its_slice() {
    let mut list = List::new(false);
    let first = list.tree.flatten();
    let again = list.tree.flatten();
    assert_eq!(
        first.prefetch_pictures().as_ptr(),
        again.prefetch_pictures().as_ptr()
    );
    // Re-walking the same placements keeps it too.
    list.scroll_to(0.);
    let walked = list.tree.flatten();
    assert_eq!(
        first.prefetch_pictures().as_ptr(),
        walked.prefetch_pictures().as_ptr()
    );
}

#[test]
fn changed_sets_reuse_two_slices() {
    let mut list = List::new(true);
    let mut slices = Vec::new();
    // Each step nudges a different culled row: the set changes, its size
    // does not, and no layer moves often enough to become a slot.
    for step in 0..4 {
        let row = 20 + step;
        list.tree.update_transform(
            list.rows[row],
            Transform::translation(Offset::new(0.5, row as f32 * ROW)),
        );
        let scene = list.tree.flatten();
        assert_eq!(scene.prefetch_pictures().len(), expected(0.).len());
        slices.push(scene.prefetch_pictures().as_ptr());
        // Renderers drop a scene once the next one arrives.
    }
    assert_ne!(slices[0], slices[1], "consecutive sets never share a slice");
    assert_eq!(slices[0], slices[2]);
    assert_eq!(slices[1], slices[3]);
}

#[test]
fn a_scrolling_slot_prefetches_beyond_its_overscan() {
    let mut list = List::new(false);
    // Repeated scrolls promote the scroll transform to a slot, recorded
    // against the clip grown by half its size each way: what lies inside
    // that is drawn already, so prefetching continues past it.
    let mut scene = list.tree.flatten();
    for step in 1..=4 {
        list.scroll_to(100. + step as f32);
        scene = list.tree.flatten();
    }
    let viewport = viewport();
    let overscan = Rect::from_origin_size(
        Offset::new(-viewport.size.width / 2., -viewport.size.height / 2.),
        Size::new(viewport.size.width * 2., viewport.size.height * 2.),
    );
    let prefetch = scene.prefetch_pictures();
    assert!(!prefetch.is_empty());
    for picture in prefetch {
        // Placed where the slot was recorded.
        let bounds = picture.transform().transform_rect_bbox(row_bounds());
        assert!(!overscan.intersects(bounds), "{bounds:?} is drawn");
        assert!(near().intersects(Rect::from_origin_size(
            Offset::new(bounds.origin.x, bounds.origin.y - viewport.size.height / 2.),
            Size::new(bounds.size.width, bounds.size.height + viewport.size.height),
        )));
    }
}

#[test]
fn nothing_is_handed_out_without_a_clip() {
    let mut tree = LayerTree::new();
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: row_bounds(),
        color: Color::WHITE,
    });
    let picture = tree.create_picture(list, row_bounds());
    let far = tree.create_transform(Transform::translation(Offset::new(0., 10_000.)));
    tree.set_children(far, vec![picture]);
    tree.set_root(far);
    assert!(tree.flatten().prefetch_pictures().is_empty());
}

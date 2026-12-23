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
    pictures: Vec<LayerId>,
}

impl List {
    fn new(nested: bool) -> Self {
        let mut tree = LayerTree::new();
        let mut pictures = Vec::new();
        let rows: Vec<_> = (0..ROWS)
            .map(|index| {
                let mut list = DisplayList::new();
                list.push(PaintCommand::Rect {
                    rect: row_bounds(),
                    color: Color::rgba(index as u8, 0, 0, 255),
                });
                let picture = tree.create_picture(list, row_bounds());
                pictures.push(picture);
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
        Self {
            tree,
            scroll,
            rows,
            pictures,
        }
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

#[test]
fn only_a_culled_repaint_changes_the_set() {
    let mut list = List::new(false);
    let culled = expected(0.)[0];
    let pictures = [0, culled].map(|row| list.pictures[row]);
    let mut repaint = |picture: LayerId, shade: u8| {
        let mut content = DisplayList::new();
        content.push(PaintCommand::Rect {
            rect: row_bounds(),
            color: Color::rgba(shade, 0, 0, 255),
        });
        list.tree.update_picture(picture, content, row_bounds());
        list.tree.flatten()
    };
    let buffer = repaint(pictures[0], 200).commands().as_ptr();
    let shades = |scene: &DisplayList| -> Vec<u8> {
        scene
            .prefetch_pictures()
            .iter()
            .map(|prefetch| match prefetch.picture().commands() {
                [PaintCommand::Rect { color, .. }] => color.red,
                commands => panic!("unexpected commands {commands:?}"),
            })
            .collect()
    };

    let visible = repaint(pictures[0], 201);
    assert_eq!(visible.commands().as_ptr(), buffer, "replaced in place");
    let before = shades(&visible);
    assert!(before.contains(&(culled as u8)) && !before.contains(&201));
    drop(visible);

    let after = shades(&repaint(pictures[1], 202));
    let expected: Vec<_> = before
        .iter()
        .map(|&shade| if shade == culled as u8 { 202 } else { shade })
        .collect();
    assert_eq!(after, expected);
}

fn first_color(scene: &DisplayList) -> u8 {
    match scene.prefetch_pictures()[0].picture().commands() {
        [PaintCommand::Rect { color, .. }] => color.red,
        commands => panic!("unexpected commands {commands:?}"),
    }
}

#[test]
fn direction_survives_slot_promotion_and_idle_and_reverses_after_overscan() {
    for nested in [false, true] {
        let mut list = List::new(nested);
        list.scroll_to(405.);
        assert_eq!(first_color(&list.tree.flatten()), 45);
        list.scroll_to(395.);
        let reverse = list.tree.flatten();
        // The promoted slot records rows starting at y=375, so row 36
        // is the nearest row beyond the upper overscan.
        assert_eq!(first_color(&reverse), 36);
        // Rewalk a stationary list, rather than taking the no-change path.
        assert!(list.tree.mark_layer_needs_composition(list.scroll));
        let idle = list.tree.flatten();
        assert_eq!(reverse.revision(), idle.revision());
        assert_eq!(
            reverse.prefetch_pictures().as_ptr(),
            idle.prefetch_pictures().as_ptr()
        );
        list.scroll_to(435.);
        let forward = list.tree.flatten();
        let y = forward.prefetch_pictures()[0]
            .transform()
            .translation_offset()
            .y;
        assert!(y > 40., "approaching lower edge, including overscan: {y}");
    }
}

fn strip(
    tree: &mut LayerTree,
    horizontal: bool,
    reversed: bool,
    tag: u8,
    initial: Transform,
) -> (LayerId, LayerId) {
    let scroll = tree.create_transform(initial);
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(8., 8.));
    let mut children: Vec<_> = (0..60)
        .map(|index| {
            let mut picture = DisplayList::new();
            picture.push(PaintCommand::Rect {
                rect: bounds,
                color: Color::rgba(tag + index, 0, 0, 255),
            });
            let picture = tree.create_picture(picture, bounds);
            let pos = f32::from(index) * 10. + 1.;
            let offset = if horizontal {
                Offset::new(pos, 1.)
            } else {
                Offset::new(1., pos)
            };
            let row = tree.create_transform(Transform::translation(offset));
            tree.set_children(row, vec![picture]);
            row
        })
        .collect();
    if reversed {
        children.reverse();
    }
    tree.set_children(scroll, children);
    let clip = tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.)));
    tree.set_children(clip, vec![scroll]);
    (clip, scroll)
}

#[test]
fn horizontal_vertical_reverse_and_mirror_prepare_the_approaching_edge() {
    for horizontal in [false, true] {
        for reversed in [false, true] {
            for mirrored in [false, true] {
                for toward_start in [false, true] {
                    let mut tree = LayerTree::new();
                    let place = |offset: f32| {
                        let shift = if mirrored { 40. + offset } else { -offset };
                        let scale = if mirrored { -1. } else { 1. };
                        if horizontal {
                            Transform::translation(Offset::new(shift, 0.))
                                .then(Transform::scale_non_uniform(scale, 1.))
                        } else {
                            Transform::translation(Offset::new(0., shift))
                                .then(Transform::scale_non_uniform(1., scale))
                        }
                    };
                    let initial = place(if toward_start { 260. } else { 240. });
                    let (clip, scroll) = strip(&mut tree, horizontal, reversed, 0, initial);
                    tree.set_root(clip);
                    let _ = tree.flatten();
                    tree.update_transform(scroll, place(250.));
                    let scene = tree.flatten();
                    let expected = if toward_start { 24 } else { 29 };
                    assert_eq!(
                        first_color(&scene),
                        expected,
                        "horizontal={horizontal}, reversed={reversed}, mirrored={mirrored}, toward_start={toward_start}"
                    );
                }
            }
        }
    }
}

#[test]
fn separate_viewports_predict_independently_and_resize_resets_direction() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let (a, sa) = strip(
        &mut tree,
        false,
        false,
        0,
        Transform::translation(Offset::new(0., -270.)),
    );
    let (b, sb) = strip(
        &mut tree,
        true,
        false,
        100,
        Transform::translation(Offset::new(-230., 0.)),
    );
    tree.set_children(root, vec![a, b]);
    tree.set_root(root);
    let _ = tree.flatten();
    tree.update_transform(sa, Transform::translation(Offset::new(0., -250.)));
    tree.update_transform(sb, Transform::translation(Offset::new(-250., 0.)));
    let scene = tree.flatten();
    assert_eq!(first_color(&scene), 24);
    let second = scene
        .prefetch_pictures()
        .iter()
        .find_map(|p| match p.picture().commands() {
            [PaintCommand::Rect { color, .. }] if color.red >= 100 => Some(color.red),
            _ => None,
        });
    assert_eq!(second, Some(129));
    tree.update_clip(a, Rect::from_origin_size(Offset::ZERO, Size::new(40., 50.)));
    assert_eq!(first_color(&tree.flatten()), 30);
}

#[test]
fn an_approaching_edge_can_use_the_entire_picture_budget() {
    let mut tree = LayerTree::new();
    let scroll = tree.create_transform(Transform::translation(Offset::new(0., -303.)));
    let rows: Vec<_> = (0..220_u8)
        .map(|i| {
            let rect =
                Rect::from_origin_size(Offset::new(1., 3. * f32::from(i) + 1.), Size::new(10., 1.));
            let mut list = DisplayList::new();
            list.push(PaintCommand::Rect {
                rect,
                color: Color::rgba(i, 0, 0, 255),
            });
            tree.create_picture(list, rect)
        })
        .collect();
    tree.set_children(scroll, rows);
    let clip = tree.create_clip_rect(viewport());
    tree.set_children(clip, vec![scroll]);
    tree.set_root(clip);
    let _ = tree.flatten();
    tree.update_transform(scroll, Transform::translation(Offset::new(0., -300.)));
    let scene = tree.flatten();
    assert_eq!(scene.prefetch_pictures().len(), 64);
    for (picture, expected) in scene.prefetch_pictures().iter().zip((36..100).rev()) {
        let [PaintCommand::Rect { color, .. }] = picture.picture().commands() else {
            panic!("expected a single row")
        };
        assert_eq!(color.red, expected);
    }
}

#[test]
fn clip_touching_row_has_priority_even_when_the_margin_fills_the_cap() {
    let mut tree = LayerTree::new();
    let scroll = tree.create_transform(Transform::translation(Offset::new(0., -200.)));
    let rows: Vec<_> = (0..240_u8)
        .map(|i| {
            let rect =
                Rect::from_origin_size(Offset::new(0., 2. * f32::from(i)), Size::new(8., 2.));
            let mut list = DisplayList::new();
            list.push(PaintCommand::Rect {
                rect,
                color: Color::rgba(i, 0, 0, 255),
            });
            tree.create_picture(list, rect)
        })
        .collect();
    tree.set_children(scroll, rows);
    let clip = tree.create_clip_rect(viewport());
    tree.set_children(clip, vec![scroll]);
    tree.set_root(clip);
    let first = tree.flatten();
    assert_eq!(first.prefetch_pictures().len(), 64);
    assert_eq!(first_color(&first), 120);
    tree.update_transform(scroll, Transform::translation(Offset::new(0., -198.)));
    let reverse = tree.flatten();
    assert_eq!(reverse.prefetch_pictures().len(), 64);
    assert_eq!(first_color(&reverse), 98);
}

//! Long lists under a clip flatten only the rows the clip can reach, with
//! exactly the output and culling diagnostics of visiting every row.
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerId, LayerTree, PaintCommand};

const ROW_WIDTH: f32 = 100.;
const ROW_HEIGHT: f32 = 20.;

fn row(tree: &mut LayerTree, index: usize, along_x: bool) -> LayerId {
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(ROW_WIDTH, ROW_HEIGHT));
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect,
        color: Color::rgba(index as u8, 0, 0, 255),
    });
    let picture = tree.create_picture(list, rect);
    let step = index as f32;
    let offset = if along_x {
        Offset::new(step * ROW_WIDTH, 0.)
    } else {
        Offset::new(0., step * ROW_HEIGHT)
    };
    let placed = tree.create_transform(Transform::translation(offset));
    tree.set_children(placed, vec![picture]);
    placed
}

struct List {
    tree: LayerTree,
    scroll: LayerId,
    rows: Vec<LayerId>,
}

/// A clipped, scrolled list of `count` rows. `unindexed` appends an empty
/// child without bounds, which disables the row index without changing
/// what is drawn: the reference walk.
fn list(count: usize, along_x: bool, unindexed: bool) -> List {
    let mut tree = LayerTree::new();
    let mut rows: Vec<_> = (0..count)
        .map(|index| row(&mut tree, index, along_x))
        .collect();
    let scroll = tree.create_transform(Transform::IDENTITY);
    let mut children = rows.clone();
    if unindexed {
        children.push(tree.create_transform(Transform::IDENTITY));
    }
    tree.set_children(scroll, children);
    let viewport = tree.create_clip_rect(Rect::from_origin_size(
        Offset::new(10., 10.),
        Size::new(300., 200.),
    ));
    tree.set_children(viewport, vec![scroll]);
    tree.set_root(viewport);
    rows.shrink_to_fit();
    List { tree, scroll, rows }
}

fn assert_same(indexed: &mut List, reference: &mut List, context: &str) {
    let before = (
        indexed.tree.diagnostics().layers_culled,
        reference.tree.diagnostics().layers_culled,
    );
    let (a, b) = (indexed.tree.flatten(), reference.tree.flatten());
    assert_eq!(a.commands(), b.commands(), "{context}");
    // The reference's empty child has no bounds, so every walk culls it
    // too; an unchanged scene is not walked at all.
    let indexed_culled = indexed.tree.diagnostics().layers_culled - before.0;
    let reference_culled = reference.tree.diagnostics().layers_culled - before.1;
    assert_eq!(
        indexed_culled + u64::from(reference_culled > 0),
        reference_culled,
        "{context}: culled layers"
    );
}

fn both(count: usize, along_x: bool, mut edit: impl FnMut(&mut List, usize)) {
    let mut indexed = list(count, along_x, false);
    let mut reference = list(count, along_x, true);
    assert_same(&mut indexed, &mut reference, "initial");
    for step in 0..60 {
        edit(&mut indexed, step);
        edit(&mut reference, step);
        assert_same(&mut indexed, &mut reference, &format!("step {step}"));
    }
}

fn scroll_to(list: &mut List, transform: Transform) {
    list.tree.update_transform(list.scroll, transform);
}

#[test]
fn scrolling_vertical_lists_matches_a_full_walk() {
    both(500, false, |list, step| {
        // Fractional offsets put rows exactly on and around the clip edges.
        let offset = step as f32 * 37.5 - 100.;
        scroll_to(list, Transform::translation(Offset::new(0., -offset)));
    });
}

#[test]
fn scrolling_horizontal_lists_matches_a_full_walk() {
    both(200, true, |list, step| {
        let offset = step as f32 * 53.25 - 40.;
        scroll_to(list, Transform::translation(Offset::new(-offset, 0.)));
    });
}

#[test]
fn scaled_mirrored_and_rotated_lists_match_a_full_walk() {
    both(100, false, |list, step| {
        let transform = match step % 4 {
            0 => Transform::scale_non_uniform(0.5, 2.),
            1 => Transform::scale_non_uniform(1., -1.)
                .then(Transform::translation(Offset::new(0., -300.))),
            2 => Transform::rotation(0.3),
            _ => Transform::translation(Offset::new(0., -(step as f32) * 11.)),
        };
        scroll_to(list, transform);
    });
}

#[test]
fn moved_reordered_and_removed_rows_match_a_full_walk() {
    both(120, false, |list, step| {
        let index = (step * 7) % list.rows.len();
        match step % 3 {
            // Moving one row out of order disables the index until the
            // order is ascending again.
            0 => {
                list.tree.update_transform(
                    list.rows[index],
                    Transform::translation(Offset::new(0., (step as f32) * 13.)),
                );
            }
            1 => {
                list.tree.update_transform(
                    list.rows[index],
                    Transform::translation(Offset::new(0., index as f32 * ROW_HEIGHT)),
                );
            }
            _ => {
                let removed = list.rows.remove(index);
                list.tree.remove(removed);
            }
        }
        let offset = step as f32 * 23.;
        scroll_to(list, Transform::translation(Offset::new(0., -offset)));
    });
}

#[test]
fn descending_lists_match_full_walk_through_direction_changes() {
    for horizontal in [true, false] {
        let mut indexed = list(100, horizontal, false);
        let mut reference = list(100, horizontal, false);
        indexed.rows.reverse();
        reference.rows.reverse();
        let empty = reference.tree.create_transform(Transform::IDENTITY);
        reference.rows.push(empty);
        indexed
            .tree
            .set_children(indexed.scroll, indexed.rows.clone());
        reference
            .tree
            .set_children(reference.scroll, reference.rows.clone());
        for step in 0..60 {
            let offset = -((step as f32 - 30.).abs() * 49.25);
            let t = if horizontal {
                Offset::new(offset, 0.)
            } else {
                Offset::new(0., offset)
            };
            scroll_to(&mut indexed, Transform::translation(t));
            scroll_to(&mut reference, Transform::translation(t));
            assert_same(&mut indexed, &mut reference, "descending");
        }
    }
}

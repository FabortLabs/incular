//! A flatten inside a scrolled slot copies the rows that did not change
//! instead of walking them, and publishes exactly what walking every row
//! would: the same commands, slot table, picture placements and culling.

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::*;

const ROW: f32 = 20.;
const VIEWPORT: f32 = 100.;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn picture(shade: u8) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: rect(0., 0., 100., ROW),
        color: Color::rgba(shade, 40, 90, 255),
    });
    list
}

/// One change to the list, applied by row number so two lists built the
/// same way can replay it.
#[derive(Clone, Copy, Debug)]
enum Op {
    /// Scrolls with nothing else changed: the scene only moves.
    Scroll(f32),
    /// Scrolls and repaints a row in the same flatten.
    ScrollRepaint(f32, usize, u8),
    /// Appends a new row below the others.
    Append(u8),
    /// Takes a row out of the list, then removes its layer.
    Detach(usize),
    /// Removes a row's layer while the list still names it.
    Remove(usize),
    /// Resizes the viewport clip.
    Viewport(f32),
}

/// A clipped viewport over a scrolled column of rows. Each row is a
/// placed transform over a picture, and every fourth row clips its
/// picture. No row isolates into a texture, which would keep the scroll
/// from moving through the slot table.
struct List {
    tree: LayerTree,
    root: LayerId,
    clip: LayerId,
    scroll: LayerId,
    rows: Vec<LayerId>,
    pictures: Vec<LayerId>,
}

impl List {
    fn new() -> Self {
        let mut tree = LayerTree::new();
        let scroll = tree.create_transform(Transform::IDENTITY);
        let clip = tree.create_clip_rect(rect(0., 0., 100., VIEWPORT));
        tree.set_children(clip, vec![scroll]);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![clip]);
        tree.set_root(root);
        let mut list = Self {
            tree,
            root,
            clip,
            scroll,
            rows: Vec::new(),
            pictures: Vec::new(),
        };
        for index in 0..30 {
            list.append(index as u8);
        }
        list
    }

    fn append(&mut self, shade: u8) {
        let tree = &mut self.tree;
        let index = self.rows.len();
        let picture = tree.create_picture(picture(shade), rect(0., 0., 100., ROW));
        let mut content = picture;
        if index.is_multiple_of(4) {
            let clip = tree.create_clip_rect(rect(4., 2., 92., ROW - 4.));
            tree.set_children(clip, vec![content]);
            content = clip;
        }
        let row =
            tree.create_transform(Transform::translation(Offset::new(0., index as f32 * ROW)));
        tree.set_children(row, vec![content]);
        self.rows.push(row);
        self.pictures.push(picture);
        let mut children = self.children();
        children.push(row);
        self.tree.set_children(self.scroll, children);
    }

    fn children(&self) -> Vec<LayerId> {
        self.tree
            .layer(self.scroll)
            .map(|(_, children)| children.to_vec())
            .unwrap_or_default()
    }

    fn scroll_to(&mut self, y: f32) {
        self.tree
            .update_transform(self.scroll, Transform::translation(Offset::new(0., -y)));
    }

    /// Applies `op`, returning whether it changes more than the scroll.
    fn apply(&mut self, op: Op) -> bool {
        match op {
            Op::Scroll(y) => {
                self.scroll_to(y);
                return false;
            }
            Op::ScrollRepaint(y, row, shade) => {
                self.scroll_to(y);
                self.tree.update_picture(
                    self.pictures[row],
                    picture(shade),
                    rect(0., 0., 100., ROW),
                );
            }
            Op::Append(shade) => self.append(shade),
            Op::Detach(row) => {
                let children: Vec<_> = self
                    .children()
                    .into_iter()
                    .filter(|child| *child != self.rows[row])
                    .collect();
                self.tree.set_children(self.scroll, children);
                self.tree.remove(self.rows[row]);
            }
            Op::Remove(row) => self.tree.remove(self.rows[row]),
            Op::Viewport(height) => {
                self.tree.update_clip(self.clip, rect(0., 0., 100., height));
            }
        }
        true
    }
}

/// What a flatten publishes.
fn published(tree: &mut LayerTree) -> (DisplayList, Vec<FlattenedPicture>, u64) {
    let culled = tree.diagnostics().layers_culled;
    let list = tree.flatten();
    (
        list,
        tree.flattened_pictures().to_vec(),
        tree.diagnostics().layers_culled - culled,
    )
}

/// Applies `ops` one flatten at a time to a list that copies what it can,
/// and to a twin that forgets every copy before each structural flatten
/// and so walks every row. Both publish the same scenes. Returns how many
/// layers the first list copied, and in how many flattens it copied them
/// into a recorded slot.
fn assert_matches_full_walks(ops: &[Op]) -> (u64, usize) {
    let mut list = List::new();
    let mut twin = List::new();
    let _ = list.tree.flatten();
    let _ = twin.tree.flatten();
    let mut reused = 0;
    let mut slotted = 0;
    for (step, op) in ops.iter().enumerate() {
        let structural = list.apply(*op);
        twin.apply(*op);
        if structural {
            list.tree.mark_layer_needs_composition(list.root);
            twin.tree.mark_layer_needs_composition(twin.root);
            twin.tree.forget_flatten_reuse();
        }
        let before = list.tree.diagnostics().layers_reused;
        let incremental = published(&mut list.tree);
        let copied = list.tree.diagnostics().layers_reused - before;
        reused += copied;
        slotted += usize::from(copied > 0 && incremental.0.slot_table().is_some());
        let before = twin.tree.diagnostics().layers_reused;
        let expected = published(&mut twin.tree);
        if structural {
            assert_eq!(
                twin.tree.diagnostics().layers_reused,
                before,
                "step {step}: the twin walks every row"
            );
        }
        assert!(
            incremental.0.commands() == expected.0.commands(),
            "step {step} ({op:?}): commands differ from a full walk"
        );
        assert_eq!(
            incremental.0.slot_table().map(SlotTable::entries),
            expected.0.slot_table().map(SlotTable::entries),
            "step {step} ({op:?}): slot table"
        );
        assert_eq!(
            incremental.1, expected.1,
            "step {step} ({op:?}): placements"
        );
        assert_eq!(
            incremental.2, expected.2,
            "step {step} ({op:?}): culled layers"
        );
    }
    (reused, slotted)
}

/// The scroll layer has moved twice, so the next flatten records it as a
/// slot.
const PROMOTE: [Op; 2] = [Op::Scroll(2.), Op::Scroll(4.)];

#[test]
fn scrolled_rows_that_did_not_change_are_copied() {
    let mut list = List::new();
    let _ = list.tree.flatten();
    for op in PROMOTE {
        list.apply(op);
        let _ = list.tree.flatten();
    }
    // A row repaints while the list scrolls a few pixels: the slot keeps
    // where it was recorded, so the rows around it are copied.
    // Marking the root keeps the repaint from being replaced in place.
    list.apply(Op::ScrollRepaint(7., 3, 200));
    list.tree.mark_layer_needs_composition(list.root);
    let before = list.tree.diagnostics().layers_reused;
    let scene = list.tree.flatten();
    assert!(
        list.tree.diagnostics().layers_reused - before > 0,
        "unchanged rows inside the slot are copied"
    );
    let table = scene.slot_table().expect("still a slot");
    assert_eq!(table.entry(1).offset, Offset::new(0., -3.));
}

#[test]
fn a_row_repainted_while_scrolling_is_replaced_in_place() {
    let mut list = List::new();
    let mut twin = List::new();
    let _ = (list.tree.flatten(), twin.tree.flatten());
    for op in PROMOTE {
        list.apply(op);
        twin.apply(op);
        let _ = (list.tree.flatten(), twin.tree.flatten());
    }
    for (y, row, shade) in [(7., 3, 200), (9., 4, 201), (5., 1, 202)] {
        let op = Op::ScrollRepaint(y, row, shade);
        list.apply(op);
        twin.apply(op);
        twin.tree.mark_layer_needs_composition(twin.root);
        twin.tree.forget_flatten_reuse();
        let before = list.tree.diagnostics().layers_reused;
        let scene = list.tree.flatten();
        assert_eq!(list.tree.diagnostics().layers_reused, before, "no walk");
        let expected = twin.tree.flatten();
        assert!(scene.commands() == expected.commands(), "{op:?}");
        assert_eq!(
            scene.slot_table().map(SlotTable::entries),
            expected.slot_table().map(SlotTable::entries),
            "{op:?}"
        );
        assert_eq!(
            list.tree.flattened_pictures(),
            twin.tree.flattened_pictures(),
            "{op:?}"
        );
    }
}

#[test]
fn scrolling_while_rows_change_publishes_what_full_walks_do() {
    let mut ops = PROMOTE.to_vec();
    ops.extend([
        Op::ScrollRepaint(6., 1, 10),
        Op::Scroll(12.),
        Op::ScrollRepaint(15., 4, 20),
        Op::ScrollRepaint(18., 7, 30),
        Op::Append(40),
        Op::Scroll(25.),
        Op::Detach(2),
        Op::ScrollRepaint(30., 5, 50),
        Op::Remove(6),
        Op::ScrollRepaint(34., 8, 60),
        // Past the overscan: the slot is recorded where it is now.
        Op::ScrollRepaint(140., 9, 70),
        Op::ScrollRepaint(143., 10, 80),
        Op::Viewport(60.),
        Op::ScrollRepaint(146., 11, 90),
        Op::Viewport(VIEWPORT),
        Op::Scroll(150.),
        Op::ScrollRepaint(152., 12, 100),
        Op::Detach(8),
        Op::ScrollRepaint(0., 0, 110),
        Op::ScrollRepaint(3., 3, 120),
    ]);
    let (reused, slotted) = assert_matches_full_walks(&ops);
    assert!(reused > 0 && slotted > ops.len() / 4, "{reused} {slotted}");
}

#[test]
fn pseudo_random_scrolling_publishes_what_full_walks_do() {
    let mut state = 0x9e37_79b9_u32;
    let mut next = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % bound
    };
    let mut ops = PROMOTE.to_vec();
    let mut y: f32 = 4.;
    let mut rows = 30;
    let mut gone = Vec::new();
    for _ in 0..80 {
        y = (y + [-9., -2., 3., 5., 12., 70.][next(6)]).max(0.);
        let mut row = next(rows);
        while gone.contains(&row) {
            row = (row + 1) % rows;
        }
        ops.push(match next(10) {
            0..=3 => Op::ScrollRepaint(y, row, next(256) as u8),
            4 | 5 => Op::Scroll(y),
            6 => {
                rows += 1;
                Op::Append(next(256) as u8)
            }
            7 if gone.len() < 10 => {
                gone.push(row);
                if next(2) == 0 {
                    Op::Detach(row)
                } else {
                    Op::Remove(row)
                }
            }
            8 => Op::Viewport([60., VIEWPORT, 140.][next(3)]),
            _ => Op::ScrollRepaint(y, row, 1),
        });
    }
    let (reused, slotted) = assert_matches_full_walks(&ops);
    assert!(reused > 0 && slotted > ops.len() / 8, "{reused} {slotted}");
}

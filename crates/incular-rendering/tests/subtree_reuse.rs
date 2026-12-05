//! A flatten after a change copies what unchanged subtrees recorded the
//! last time instead of walking them, and publishes exactly what walking
//! the whole scene would: the same commands, picture placements and culling.

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::*;

const ROWS: usize = 24;
const ROW: f32 = 20.;

fn row_rect() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(100., ROW))
}

fn picture(shade: u8) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: row_rect(),
        color: Color::rgba(shade, 40, 90, 255),
    });
    list
}

/// One change to the scene, applied by layer index so two trees built the
/// same way can replay it.
#[derive(Clone, Copy, Debug)]
enum Op {
    Repaint(usize, u8),
    Move(usize, f32),
    Fade(usize, f32),
    Viewport(f32),
    Reorder(usize),
    Regroup(usize),
    Shadow(usize, f32),
    Rotate(usize),
    Remove(usize),
}

/// A clipped viewport over two groups of rows; each row is a placed
/// opacity group holding a rounded clip over a picture, and every third
/// row sits in a drop shadow.
struct Scene {
    tree: LayerTree,
    root: LayerId,
    viewport: LayerId,
    groups: [LayerId; 2],
    placed: Vec<LayerId>,
    fades: Vec<LayerId>,
    pictures: Vec<LayerId>,
    shadows: Vec<Option<LayerId>>,
}

impl Scene {
    fn new() -> Self {
        let mut tree = LayerTree::new();
        let mut placed = Vec::new();
        let mut fades = Vec::new();
        let mut pictures = Vec::new();
        let mut shadows = Vec::new();
        for index in 0..ROWS {
            let picture = tree.create_picture(picture(index as u8), row_rect());
            let clip = tree.create_clip_rrect(RRect::new(row_rect(), CornerRadii::uniform(4.)));
            tree.set_children(clip, vec![picture]);
            let fade = tree.create_opacity(0.9);
            let shadow = (index % 3 == 0).then(|| {
                let shadow = tree.create_drop_shadow(DropShadowEffect::new(
                    Offset::new(0., 2.),
                    3.,
                    Color::rgba(0, 0, 0, 80),
                ));
                tree.set_children(shadow, vec![clip]);
                shadow
            });
            tree.set_children(fade, vec![shadow.unwrap_or(clip)]);
            let place =
                tree.create_transform(Transform::translation(Offset::new(0., index as f32 * ROW)));
            tree.set_children(place, vec![fade]);
            placed.push(place);
            fades.push(fade);
            pictures.push(picture);
            shadows.push(shadow);
        }
        let groups = [
            tree.create_transform(Transform::IDENTITY),
            tree.create_transform(Transform::translation(Offset::new(120., 0.))),
        ];
        tree.set_children(groups[0], placed[..ROWS / 2].to_vec());
        tree.set_children(groups[1], placed[ROWS / 2..].to_vec());
        let viewport =
            tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(400., 200.)));
        tree.set_children(viewport, groups.to_vec());
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![viewport]);
        tree.set_root(root);
        Self {
            tree,
            root,
            viewport,
            groups,
            placed,
            fades,
            pictures,
            shadows,
        }
    }

    fn apply(&mut self, op: Op) {
        let tree = &mut self.tree;
        match op {
            Op::Repaint(row, shade) => {
                tree.update_picture(self.pictures[row], picture(shade), row_rect());
            }
            Op::Move(row, y) => {
                tree.update_transform(self.placed[row], Transform::translation(Offset::new(0., y)));
            }
            Op::Fade(row, alpha) => {
                tree.update_opacity(self.fades[row], alpha);
            }
            Op::Viewport(height) => {
                tree.update_clip(
                    self.viewport,
                    Rect::from_origin_size(Offset::ZERO, Size::new(400., height)),
                );
            }
            Op::Reorder(group) => {
                let mut children = tree
                    .layer(self.groups[group])
                    .map(|(_, children)| children.to_vec())
                    .unwrap_or_default();
                children.rotate_left(1);
                tree.set_children(self.groups[group], children);
            }
            Op::Regroup(row) => {
                // Moves a row to the end of the other group.
                let from = usize::from(
                    tree.layer(self.groups[1])
                        .is_some_and(|(_, children)| children.contains(&self.placed[row])),
                );
                let mut into = tree
                    .layer(self.groups[1 - from])
                    .map(|(_, children)| children.to_vec())
                    .unwrap_or_default();
                into.push(self.placed[row]);
                tree.set_children(self.groups[1 - from], into);
            }
            Op::Shadow(row, sigma) => {
                if let Some(shadow) = self.shadows[row] {
                    tree.update_drop_shadow(
                        shadow,
                        DropShadowEffect::new(Offset::new(0., 2.), sigma, Color::rgba(0, 0, 0, 80)),
                    );
                }
            }
            Op::Rotate(group) => {
                tree.update_transform(
                    self.groups[group],
                    Transform::rotation(0.1)
                        .then(Transform::translation(Offset::new(group as f32 * 120., 0.))),
                );
            }
            Op::Remove(row) => {
                let group = usize::from(
                    tree.layer(self.groups[1])
                        .is_some_and(|(_, children)| children.contains(&self.placed[row])),
                );
                let children = tree
                    .layer(self.groups[group])
                    .map(|(_, children)| {
                        children
                            .iter()
                            .copied()
                            .filter(|child| *child != self.placed[row])
                            .collect()
                    })
                    .unwrap_or_default();
                tree.set_children(self.groups[group], children);
                tree.remove(self.placed[row]);
            }
        }
    }
}

/// What a flatten publishes, without the identities that differ between
/// two trees by design.
fn published(tree: &mut LayerTree) -> (DisplayList, Vec<FlattenedPicture>, u64) {
    let culled = tree.diagnostics().layers_culled;
    let list = tree.flatten().expanded();
    (
        list,
        tree.flattened_pictures().to_vec(),
        tree.diagnostics().layers_culled - culled,
    )
}

/// Applies `ops` one flatten at a time, comparing each flatten with a
/// tree that replays the same changes and walks the whole scene once.
fn assert_matches_full_walks(ops: &[Op]) -> u64 {
    let mut scene = Scene::new();
    let _ = scene.tree.flatten();
    let mut reused = 0;
    for (step, op) in ops.iter().enumerate() {
        scene.apply(*op);
        // Some changes change nothing; walk the root every time regardless.
        scene.tree.mark_layer_needs_composition(scene.root);
        let before = scene.tree.diagnostics().layers_reused;
        let incremental = published(&mut scene.tree);
        reused += scene.tree.diagnostics().layers_reused - before;

        let mut fresh = Scene::new();
        for op in &ops[..=step] {
            fresh.apply(*op);
            fresh.tree.mark_layer_needs_composition(fresh.root);
        }
        let expected = published(&mut fresh.tree);
        assert!(
            incremental.0.commands() == expected.0.commands(),
            "step {step} ({op:?}): commands differ from a full walk"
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
    reused
}

#[test]
fn a_repainted_row_is_walked_and_every_other_row_is_copied() {
    let mut scene = Scene::new();
    let _ = scene.tree.flatten();
    let before = scene.tree.diagnostics().layers_reused;
    scene.apply(Op::Repaint(4, 200));
    let _ = scene.tree.flatten();
    let reused = scene.tree.diagnostics().layers_reused - before;
    // The other eleven rows of the first group (two of them culled, which
    // copies nothing but the count) and the second group whole are copied.
    assert_eq!(
        reused, 12,
        "unchanged rows and the untouched group are copied"
    );
}

#[test]
fn an_unchanged_layer_moved_elsewhere_is_walked_where_it_lands() {
    let reused = assert_matches_full_walks(&[Op::Regroup(2), Op::Repaint(3, 9), Op::Regroup(2)]);
    assert!(reused > 0);
}

#[test]
fn incremental_flattens_publish_what_full_walks_do() {
    let ops = [
        Op::Repaint(1, 10),
        Op::Repaint(13, 20),
        Op::Fade(2, 0.5),
        Op::Fade(2, 0.5),
        Op::Shadow(3, 6.),
        Op::Viewport(90.),
        Op::Repaint(0, 30),
        Op::Viewport(400.),
        Op::Reorder(0),
        Op::Repaint(5, 40),
        Op::Regroup(7),
        Op::Repaint(7, 50),
        Op::Fade(7, 0.25),
        Op::Rotate(1),
        Op::Repaint(14, 60),
        Op::Remove(9),
        Op::Repaint(10, 70),
        Op::Reorder(1),
        Op::Move(11, 500.),
        Op::Repaint(11, 80),
        Op::Fade(11, 1.),
        Op::Repaint(0, 90),
    ];
    let reused = assert_matches_full_walks(&ops);
    assert!(reused > 0, "the incremental flattens copied something");
}

#[test]
fn pseudo_random_changes_publish_what_full_walks_do() {
    let mut state = 0x2545_f491_u32;
    let mut next = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % bound
    };
    let mut ops = Vec::new();
    for _ in 0..60 {
        let row = next(ROWS);
        ops.push(match next(8) {
            0 | 1 => Op::Repaint(row, next(256) as u8),
            2 => Op::Fade(row, [0.3, 0.6, 1.][next(3)]),
            3 => Op::Viewport([60., 200., 500.][next(3)]),
            4 => Op::Reorder(next(2)),
            5 => Op::Regroup(row),
            6 => Op::Shadow(row, [2., 5.][next(2)]),
            _ => Op::Move(row, next(30) as f32 * ROW),
        });
    }
    assert!(assert_matches_full_walks(&ops) > 0);
}

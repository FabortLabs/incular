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
    Anchor(f32),
    Relink(usize),
    RepaintPopup(usize, u8),
    Unlink(usize),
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
    links: Option<Links>,
}

/// A leader over row 4 with a popup following it, and a leader inside that
/// popup with a second popup following that one. The first popup sits in a
/// drop shadow, which describes itself from its whole subtree.
struct Links {
    links: [LayerLink; 2],
    leader: LayerId,
    followers: [LayerId; 2],
    popups: [LayerId; 2],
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
            links: None,
        }
    }

    /// The same scene with [`Links`] over it.
    fn linked() -> Self {
        let mut scene = Self::new();
        let tree = &mut scene.tree;
        let links = [LayerLink::new(), LayerLink::new()];
        let leader = tree.create_leader(links[0].clone(), row_rect().size);
        tree.set_children(leader, vec![scene.pictures[4]]);
        let clip = tree.create_clip_rrect(RRect::new(row_rect(), CornerRadii::uniform(4.)));
        tree.set_children(clip, vec![leader]);
        tree.set_children(scene.fades[4], vec![clip]);
        let popups = [
            tree.create_picture(picture(200), row_rect()),
            tree.create_picture(picture(210), row_rect()),
        ];
        let followers = [0, 1].map(|index| {
            tree.create_follower(FollowerLayer {
                link: links[index].clone(),
                show_when_unlinked: index == 1,
                offset: Offset::new(3., 0.),
                target_anchor: LayerAnchor::new(0., 1.),
                follower_anchor: LayerAnchor::TOP_LEFT,
                size: row_rect().size,
            })
        });
        let nested = tree.create_leader(links[1].clone(), row_rect().size);
        tree.set_children(nested, vec![popups[0]]);
        tree.set_children(followers[0], vec![nested]);
        tree.set_children(followers[1], vec![popups[1]]);
        let shadow = tree.create_drop_shadow(DropShadowEffect::new(
            Offset::new(0., 2.),
            3.,
            Color::rgba(0, 0, 0, 80),
        ));
        tree.set_children(shadow, vec![followers[0]]);
        // The nested popup paints first: it must still see its leader.
        tree.set_children(scene.root, vec![scene.viewport, followers[1], shadow]);
        scene.links = Some(Links {
            links,
            leader,
            followers,
            popups,
        });
        scene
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
            Op::Anchor(x) => {
                let links = self.links.as_ref().expect("linked scene");
                tree.update_leader_offset(links.leader, Offset::new(x, 0.));
            }
            Op::Relink(link) => {
                // The other link has no reachable leader, or two of them.
                let links = self.links.as_ref().expect("linked scene");
                tree.update_leader(links.leader, links.links[link].clone(), row_rect().size);
            }
            Op::RepaintPopup(popup, shade) => {
                let links = self.links.as_ref().expect("linked scene");
                tree.update_picture(links.popups[popup], picture(shade), row_rect());
            }
            Op::Unlink(popup) => {
                let links = self.links.as_ref().expect("linked scene");
                tree.remove(links.followers[popup]);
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
    assert_scene_matches_full_walks(Scene::new, ops)
}

fn assert_scene_matches_full_walks(build: fn() -> Scene, ops: &[Op]) -> u64 {
    let mut scene = build();
    let _ = scene.tree.flatten();
    let mut reused = 0;
    for (step, op) in ops.iter().enumerate() {
        scene.apply(*op);
        // Some changes change nothing; walk the root every time regardless.
        scene.tree.mark_layer_needs_composition(scene.root);
        let before = scene.tree.diagnostics().layers_reused;
        let incremental = published(&mut scene.tree);
        reused += scene.tree.diagnostics().layers_reused - before;

        let mut fresh = build();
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

#[test]
fn a_linked_scene_copies_every_row_a_repaint_leaves_alone() {
    let mut scene = Scene::linked();
    let _ = scene.tree.flatten();
    let before = scene.tree.diagnostics().layers_reused;
    scene.apply(Op::Repaint(7, 200));
    let _ = scene.tree.flatten();
    // The other group and the repainted row's eleven siblings, as without
    // links, and the content of each popup, which did not move.
    assert_eq!(scene.tree.diagnostics().layers_reused - before, 14);
}

#[test]
fn followers_land_where_a_full_walk_puts_them_when_only_the_leader_moves() {
    let ops = [
        Op::Move(4, 100.),
        Op::Repaint(8, 10),
        Op::Anchor(7.),
        Op::RepaintPopup(0, 11),
        Op::RepaintPopup(1, 12),
        Op::Rotate(0),
        // Hidden, clipped away and scrolled back leaders.
        Op::Fade(4, 0.),
        Op::Repaint(9, 13),
        Op::Fade(4, 1.),
        Op::Move(4, 5000.),
        Op::Move(4, 20.),
        Op::Viewport(0.),
        Op::Viewport(200.),
        // Topology and link changes.
        Op::Reorder(0),
        Op::Regroup(4),
        Op::Relink(1),
        Op::Move(4, 60.),
        Op::Relink(0),
        Op::Unlink(1),
        Op::Move(4, 80.),
        Op::Remove(4),
        Op::Repaint(2, 14),
        Op::Unlink(0),
        Op::Repaint(2, 15),
        Op::Move(3, 40.),
        Op::Move(3, 60.),
        Op::Move(3, 80.),
    ];
    assert!(assert_scene_matches_full_walks(Scene::linked, &ops) > 0);
}

#[test]
fn pseudo_random_changes_to_a_linked_scene_publish_what_full_walks_do() {
    let mut state = 0x9e37_79b9_u32;
    let mut next = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % bound
    };
    let mut ops = Vec::new();
    for _ in 0..120 {
        // Half the changes land on the anchored row.
        let row = [4, next(ROWS)][next(2)];
        ops.push(match next(10) {
            0 => Op::Repaint(row, next(256) as u8),
            1 => Op::Fade(row, [0., 0.6, 1.][next(3)]),
            2 => Op::Viewport([60., 200., 500.][next(3)]),
            3 => Op::Reorder(next(2)),
            4 => Op::Regroup(row),
            5 => Op::Anchor(next(20) as f32),
            6 => Op::Relink(next(2)),
            7 => Op::RepaintPopup(next(2), next(256) as u8),
            8 => Op::Rotate(next(2)),
            _ => Op::Move(row, next(30) as f32 * ROW),
        });
    }
    assert!(assert_scene_matches_full_walks(Scene::linked, &ops) > 0);
}

/// The unchanged frame and the in-place repaint skip the walk, so they are
/// compared without the forced root change the oracle above makes.
#[test]
fn linked_frames_that_skip_the_walk_match_a_full_walk() {
    let mut scene = Scene::linked();
    let _ = scene.tree.flatten();
    let ops = [
        Op::Anchor(5.),
        Op::RepaintPopup(1, 30),
        Op::Fade(4, 0.),
        Op::Fade(4, 0.5),
        Op::Repaint(6, 31),
        Op::RepaintPopup(0, 32),
        Op::Move(4, 160.),
    ];
    for op in ops {
        scene.apply(op);
        let changed = published(&mut scene.tree);
        let unchanged = published(&mut scene.tree);
        scene.tree.forget_flatten_reuse();
        let walked = published(&mut scene.tree);
        assert!(changed.0.commands() == walked.0.commands(), "{op:?}");
        assert!(unchanged.0.commands() == walked.0.commands(), "{op:?}");
        assert_eq!(changed.1, walked.1, "{op:?}");
        assert_eq!(unchanged.1, walked.1, "{op:?}");
    }
}

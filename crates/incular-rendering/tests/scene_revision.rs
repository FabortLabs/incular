//! Published scenes carry a revision that changes exactly when the scene
//! does, so renderers can recognize a frame they already presented.
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};

fn rect() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.))
}

fn picture(color: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: rect(),
        color,
    });
    list
}

fn tree() -> (
    LayerTree,
    incular_rendering::LayerId,
    incular_rendering::LayerId,
) {
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(picture(Color::WHITE), rect());
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    (tree, root, picture)
}

#[test]
fn recorded_lists_have_no_revision() {
    assert_eq!(DisplayList::new().revision(), None);
    assert_eq!(picture(Color::WHITE).revision(), None);
}

#[test]
fn unchanged_scenes_keep_their_revision() {
    let (mut tree, _, _) = tree();
    let first = tree.flatten();
    let revision = first.revision().expect("published scenes carry a revision");
    assert_eq!(tree.flatten().revision(), Some(revision));
    // Re-recording identical content through a full walk keeps it too.
    let (mut tree, _, layer) = self::tree();
    let revision = tree.flatten().revision();
    tree.update_picture(layer, picture(Color::WHITE), rect());
    assert_eq!(tree.flatten().revision(), revision);
}

#[test]
fn changed_scenes_get_a_new_revision() {
    let (mut tree, root, layer) = tree();
    let first = tree.flatten().revision();
    tree.update_picture(layer, picture(Color::BLACK), rect());
    let second = tree.flatten().revision();
    assert_ne!(second, first);
    tree.update_transform(root, Transform::translation(Offset::new(1., 0.)));
    let third = tree.flatten().revision();
    assert_ne!(third, second);
    assert!(third.is_some());
}

#[test]
fn separate_trees_never_share_revisions() {
    let (mut a, _, _) = tree();
    let (mut b, _, _) = tree();
    let (a, b) = (a.flatten(), b.flatten());
    assert_eq!(a, b);
    assert_ne!(a.revision(), b.revision());
}

#[test]
fn recording_into_a_published_scene_clears_its_revision() {
    let (mut tree, _, _) = tree();
    let published = tree.flatten();
    let mut edited = published.clone();
    assert_eq!(edited.revision(), published.revision());
    edited.push(PaintCommand::PopTransform);
    assert_eq!(edited.revision(), None);
    let mut extended = published.clone();
    extended.extend_from(&picture(Color::BLACK));
    assert_eq!(extended.revision(), None);
    let mut cleared = published.clone();
    cleared.clear();
    assert_eq!(cleared.revision(), None);
    // The published list itself is untouched by its clones' edits.
    assert!(published.revision().is_some());
}

#[test]
fn a_scene_put_together_again_keeps_its_revision_while_it_is_equal() {
    let first = picture(Color::WHITE).published_after(&DisplayList::new());
    assert!(first.revision().is_some());
    let same = picture(Color::WHITE).published_after(&first);
    assert_eq!(same.revision(), first.revision());
    let changed = picture(Color::BLACK).published_after(&same);
    assert!(changed.revision().is_some());
    assert_ne!(changed.revision(), first.revision());
    // Not equal to a list that was never published, and a flattened scene
    // keeps the revision of its tree.
    let fresh = picture(Color::BLACK).published_after(&picture(Color::BLACK));
    assert_ne!(fresh.revision(), changed.revision());
    let (mut tree, _, _) = tree();
    let scene = tree.flatten();
    assert_eq!(
        scene.clone().published_after(&first).revision(),
        scene.revision()
    );
}

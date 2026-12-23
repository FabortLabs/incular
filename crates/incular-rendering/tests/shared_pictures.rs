use incular_core::{Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_rendering::{
    BlendMode, DisplayList, ImageSampling, LayerKind, LayerTree, PaintCommand,
};
use std::sync::Arc;

#[test]
fn identical_thumbnail_layers_share_one_recording_and_repaint_independently() {
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.));
    let image = ImageHandle::from_rgba8(1, 1, vec![255; 4]).unwrap();
    let record = |destination| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Image {
            image: image.clone(),
            source: Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.)),
            destination,
            sampling: ImageSampling::Linear,
            is_anti_alias: false,
            opacity: 1.,
        });
        list
    };
    let picture = |tree: &LayerTree, id| match tree.layer(id).unwrap().0 {
        LayerKind::Picture { display_list, .. } => Arc::clone(display_list),
        _ => unreachable!(),
    };
    let mut tree = LayerTree::new();
    let original = record(bounds);
    let mut layers = Vec::new();
    for _ in 0..100 {
        let id = tree.create_picture(DisplayList::new(), bounds);
        assert!(tree.update_picture_if_changed(id, &original, bounds));
        layers.push(id);
    }
    let retained = picture(&tree, layers[0]);
    assert!(
        layers
            .iter()
            .all(|&id| Arc::ptr_eq(&retained, &picture(&tree, id)))
    );
    let different = record(Rect::from_origin_size(Offset::ZERO, Size::new(8., 8.)));
    assert!(tree.update_picture_if_changed(layers[1], &different, bounds));
    assert_eq!(*picture(&tree, layers[1]), different);
    assert_eq!(*picture(&tree, layers[0]), original);
}

#[test]
fn a_picture_repainted_every_frame_reuses_its_buffer_without_changing_held_copies() {
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.));
    let record = |width: f32| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(width, 4.)),
            color: incular_core::Color::BLACK,
        });
        list
    };
    let picture = |tree: &LayerTree, id| match tree.layer(id).unwrap().0 {
        LayerKind::Picture { display_list, .. } => Arc::clone(display_list),
        _ => unreachable!(),
    };
    let mut tree = LayerTree::new();
    let id = tree.create_picture(DisplayList::new(), bounds);
    assert!(tree.update_picture_if_changed(id, &record(1.), bounds));
    let first = Arc::as_ptr(&picture(&tree, id));
    for width in 2..10 {
        let next = record(width as f32);
        assert!(tree.update_picture_if_changed(id, &next, bounds));
        assert_eq!(*picture(&tree, id), next);
    }
    assert_eq!(
        Arc::as_ptr(&picture(&tree, id)),
        first,
        "an unshared recording is repainted in place"
    );

    // A recording someone holds is never written through.
    let held = picture(&tree, id);
    let snapshot = (*held).clone();
    assert!(tree.update_picture_if_changed(id, &record(12.), bounds));
    assert_eq!(*held, snapshot);
    assert_eq!(*picture(&tree, id), record(12.));
}

#[test]
fn an_unshared_picture_is_repainted_in_place_between_empty_and_recorded() {
    let record = |width: f32| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(width, 4.)),
            color: incular_core::Color::BLACK,
        });
        list
    };
    let picture = |tree: &LayerTree, id| match tree.layer(id).unwrap().0 {
        LayerKind::Picture { display_list, .. } => Arc::clone(display_list),
        _ => unreachable!(),
    };
    let bounds = |side: f32| Rect::from_origin_size(Offset::ZERO, Size::new(side, side));
    let mut tree = LayerTree::new();
    let id = tree.create_picture(record(1.), bounds(16.));
    assert!(tree.update_picture_if_changed(id, &record(2.), bounds(16.)));
    let first = Arc::as_ptr(&picture(&tree, id));
    // An empty recording whose bounds move every frame, as a resized
    // empty box repaints.
    for side in 17..20 {
        let empty = DisplayList::new();
        assert!(tree.update_picture_if_changed(id, &empty, bounds(side as f32)));
        assert_eq!(*picture(&tree, id), empty);
        assert!(matches!(
            tree.layer(id).unwrap().0,
            LayerKind::Picture { bounds: held, .. } if *held == bounds(side as f32)
        ));
    }
    assert!(tree.update_picture_if_changed(id, &record(3.), bounds(20.)));
    assert_eq!(*picture(&tree, id), record(3.));
    assert_eq!(
        Arc::as_ptr(&picture(&tree, id)),
        first,
        "emptying and refilling an unshared recording keeps it in place"
    );
}

#[test]
fn a_scene_knows_when_a_shared_picture_may_read_the_destination() {
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.));
    let plain = |width: f32| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(width, 4.)),
            color: incular_core::Color::BLACK,
        });
        list
    };
    let mut blended = DisplayList::new();
    blended.push(PaintCommand::CanvasColor {
        color: incular_core::Color::BLACK,
        blend_mode: BlendMode::Multiply,
    });
    assert!(!plain(1.).may_read_destination());
    assert!(blended.may_read_destination());

    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let first = tree.create_picture(plain(1.), bounds);
    let second = tree.create_picture(plain(2.), bounds);
    tree.set_children(root, vec![first, second]);
    tree.set_root(root);
    assert!(!tree.flatten().may_read_destination());

    // A repaint with the same bounds may patch the published scene.
    assert!(tree.update_picture_if_changed(second, &blended, bounds));
    let scene = tree.flatten();
    assert!(scene.may_read_destination());
    assert!(scene.expanded().may_read_destination());

    // A repaint elsewhere copies the picture along with its flag.
    drop(scene);
    let wider = Rect::from_origin_size(Offset::ZERO, Size::new(32., 16.));
    assert!(tree.update_picture_if_changed(first, &plain(20.), wider));
    assert!(tree.flatten().may_read_destination());

    blended.clear();
    assert!(!blended.may_read_destination());
}

#[test]
fn a_picture_that_only_changes_size_keeps_its_recording() {
    let bounds = |side: f32| Rect::from_origin_size(Offset::ZERO, Size::new(side, side));
    let held = |tree: &LayerTree, id| match tree.layer(id).unwrap().0 {
        LayerKind::Picture {
            display_list,
            bounds,
        } => (Arc::clone(display_list), *bounds),
        _ => unreachable!(),
    };
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds(4.),
        color: incular_core::Color::BLACK,
    });
    let mut tree = LayerTree::new();
    // Containers that paint nothing get their size with the first paint and
    // go on sharing one empty recording.
    let empty = [(); 2].map(|()| tree.create_picture(DisplayList::new(), bounds(0.)));
    let recorded = tree.create_picture(list.clone(), bounds(16.));
    let (drawn, _) = held(&tree, recorded);
    for side in [16., 24.] {
        for id in empty {
            assert!(tree.update_picture_if_changed(id, &DisplayList::new(), bounds(side)));
            assert!(!tree.update_picture_if_changed(id, &DisplayList::new(), bounds(side)));
        }
        let [(first, size), (second, _)] = empty.map(|id| held(&tree, id));
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(size, bounds(side));
    }
    assert!(tree.update_picture_if_changed(recorded, &list, bounds(24.)));
    let (resized, size) = held(&tree, recorded);
    assert!(Arc::ptr_eq(&drawn, &resized));
    assert_eq!(size, bounds(24.));
}

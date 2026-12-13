use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    DisplayList, InvalidPaintingContainer, LayerTree, PaintCommand, PaintingContext,
    PictureCacheHints, UnbalancedCanvas,
};

fn rect(width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(width, height))
}

#[test]
fn set_is_complex_hint_lazily_appends_a_picture_even_at_zero_bounds() {
    let mut tree = LayerTree::new();
    let container = tree.create_transform(Transform::IDENTITY);
    let mut context = PaintingContext::new(&mut tree, container, rect(0., 0.)).unwrap();
    assert!(context.layers().depth_first_children(container).is_empty());
    context.set_is_complex_hint();
    let [picture] = context.layers().depth_first_children(container)[..] else {
        panic!("expected exactly one picture");
    };
    assert_eq!(
        context.layers().picture_cache_hints(picture),
        Some(PictureCacheHints::new(true, false))
    );
    assert_eq!(context.stop_recording().unwrap(), Some(picture));
}

#[test]
fn set_will_change_hint_lazily_appends_a_picture_even_at_zero_bounds() {
    let mut tree = LayerTree::new();
    let container = tree.create_transform(Transform::IDENTITY);
    let mut context = PaintingContext::new(&mut tree, container, rect(0., 0.)).unwrap();
    assert!(context.layers().depth_first_children(container).is_empty());
    context.set_will_change_hint();
    let [picture] = context.layers().depth_first_children(container)[..] else {
        panic!("expected exactly one picture");
    };
    assert_eq!(
        context.layers().picture_cache_hints(picture),
        Some(PictureCacheHints::new(false, true))
    );
    assert_eq!(context.stop_recording().unwrap(), Some(picture));
}

#[test]
fn hints_share_the_active_canvas_but_do_not_leak_into_the_next_picture() {
    let mut tree = LayerTree::new();
    let container = tree.create_transform(Transform::IDENTITY);
    tree.set_root(container);
    let bounds = rect(100., 80.);
    assert!(tree.scene_bounds().is_none());
    let mut context = PaintingContext::new(&mut tree, container, bounds).unwrap();
    assert_eq!(context.stop_recording().unwrap(), None);
    context.canvas().rect(rect(10., 9.), Color::BLACK);
    let [first] = context.layers().depth_first_children(container)[..] else {
        panic!("canvas starts a picture");
    };
    context.set_is_complex_hint();
    context.set_is_complex_hint();
    context.set_will_change_hint();
    context.canvas().rect(rect(20., 19.), Color::WHITE);
    let all_hints = PictureCacheHints::new(true, true);
    assert_eq!(context.layers().depth_first_children(container), [first]);
    assert_eq!(context.layers().picture_cache_hints(first), Some(all_hints));
    assert!(!all_hints.recommends_caching());
    assert_eq!(context.stop_recording().unwrap(), Some(first));

    context.canvas().rect(rect(30., 29.), Color::BLACK);
    let second = context.stop_recording().unwrap().unwrap();
    assert_ne!(first, second);
    assert_eq!(
        context.layers().depth_first_children(container),
        [first, second]
    );
    drop(context);
    assert_eq!(tree.picture_cache_hints(first), Some(all_hints));
    assert_eq!(
        tree.picture_cache_hints(second),
        Some(PictureCacheHints::NONE)
    );
    assert_eq!(tree.scene_bounds(), Some(bounds));
    let flattened = tree.flatten();
    assert_eq!(
        flattened
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { rect, color } => Some((*rect, *color)),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [
            (rect(10., 9.), Color::BLACK),
            (rect(20., 19.), Color::WHITE),
            (rect(30., 29.), Color::BLACK)
        ]
    );
    assert_eq!(flattened.picture_cache_hints(), PictureCacheHints::NONE);
}

#[test]
fn malformed_or_abandoned_recordings_remove_only_the_tentative_picture() {
    let mut tree = LayerTree::new();
    let container = tree.create_transform(Transform::IDENTITY);
    let mut context = PaintingContext::new(&mut tree, container, rect(10., 10.)).unwrap();
    context.canvas().rect(rect(1., 1.), Color::BLACK);
    let complete = context.stop_recording().unwrap().unwrap();
    context.set_is_complex_hint();
    context.canvas().save_transform(Transform::IDENTITY);
    let failed = context.layers().depth_first_children(container)[1];
    assert_eq!(
        context.stop_recording(),
        Err(UnbalancedCanvas::UnclosedSaves { count: 1 })
    );
    assert_eq!(context.layers().depth_first_children(container), [complete]);
    assert_eq!(context.layers().picture_cache_hints(failed), None);

    context.canvas().rect(rect(2., 2.), Color::WHITE);
    let abandoned = context.layers().depth_first_children(container)[1];
    assert_eq!(
        context.layers().picture_cache_hints(abandoned),
        Some(PictureCacheHints::NONE)
    );
    drop(context);
    assert_eq!(tree.picture_cache_hints(abandoned), None);
    assert_eq!(tree.depth_first_children(container), [complete]);
}

#[test]
fn a_picture_or_missing_layer_cannot_host_the_context() {
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(DisplayList::new(), rect(1., 1.));
    let stale = tree.create_transform(Transform::IDENTITY);
    tree.remove(stale);
    for invalid in [picture, stale] {
        assert!(matches!(
            PaintingContext::new(&mut tree, invalid, rect(0., 0.)),
            Err(InvalidPaintingContainer(id)) if id == invalid
        ));
    }
    assert_eq!(tree.diagnostics().layers, 1);
}

#[test]
fn requesting_the_canvas_starts_and_reuses_one_zero_bounds_recording() {
    let mut tree = LayerTree::new();
    let container = tree.create_transform(Transform::IDENTITY);
    tree.set_root(container);
    let bounds = rect(0., 0.);
    let mut context = PaintingContext::new(&mut tree, container, bounds).unwrap();

    assert!(!context.is_recording());
    assert!(context.layers().depth_first_children(container).is_empty());

    let first_canvas = std::ptr::from_ref(context.canvas());
    assert!(context.is_recording());
    let [first_picture] = context.layers().depth_first_children(container)[..] else {
        panic!("requesting the canvas should append one picture before any draw");
    };
    assert_eq!(first_canvas, std::ptr::from_ref(context.canvas()));
    assert_eq!(
        context.layers().depth_first_children(container),
        [first_picture]
    );
    assert_eq!(context.stop_recording().unwrap(), Some(first_picture));
    assert!(!context.is_recording());
    assert_eq!(context.stop_recording().unwrap(), None);

    let _ = context.canvas();
    assert!(context.is_recording());
    let second_picture = context.stop_recording().unwrap().unwrap();
    assert_ne!(first_picture, second_picture);
    assert!(!context.is_recording());
    assert_eq!(
        context.layers().depth_first_children(container),
        [first_picture, second_picture]
    );

    drop(context);
    let scene = tree.flatten();
    assert!(
        scene.commands().iter().all(|command| matches!(
            command,
            PaintCommand::PushTransform { .. } | PaintCommand::PopTransform
        )),
        "the retained empty picture slots must not emit drawing commands"
    );
    assert_eq!(
        tree.flattened_pictures()
            .iter()
            .map(|picture| (picture.layer, picture.local_bounds))
            .collect::<Vec<_>>(),
        [(first_picture, bounds), (second_picture, bounds)]
    );
}

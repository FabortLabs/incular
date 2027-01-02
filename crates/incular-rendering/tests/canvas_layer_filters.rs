use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{
    BlendMode, Canvas, CanvasLayerPaint, DisplayList, ImageFilter, LayerImageScene, PaintCommand,
    PictureCaptureError,
};
use std::sync::Arc;

#[test]
fn filtered_layer_has_the_same_save_scope_and_leaves_unfiltered_paint_copyable() {
    let paint = CanvasLayerPaint {
        opacity: 0.5,
        blend_mode: BlendMode::Multiply,
        ..Default::default()
    };
    let mut canvas = Canvas::default();
    canvas.save_layer(None, paint);
    canvas.save_layer_filtered(None, paint, ImageFilter::blur(1., 2.));
    assert_eq!(canvas.save_count(), 3);
    canvas.rect(
        Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.)),
        Color::WHITE,
    );
    canvas.restore_to_count(1);
    assert_eq!(canvas.save_count(), 1);
    let list = canvas.try_finish().unwrap();
    let [
        PaintCommand::PushCanvasLayer { paint: outer, .. },
        PaintCommand::PushCanvasFilterLayer {
            paint: inner,
            filter,
            ..
        },
        PaintCommand::Rect { .. },
        PaintCommand::PopEffect,
        PaintCommand::PopEffect,
    ] = list.commands()
    else {
        panic!("{:?}", list.commands())
    };
    assert_eq!(**outer, **inner);
    assert_eq!(**filter, ImageFilter::blur(1., 2.));
    assert_eq!(inner.opacity, 128. / 255.);
    LayerImageScene::from_display_list(list, Size::new(12., 12.), 1.).unwrap();
}

#[test]
fn raw_recording_with_an_unclosed_filtered_layer_fails_picture_validation() {
    let mut list = DisplayList::default();
    list.push(PaintCommand::PushCanvasFilterLayer {
        bounds: None,
        paint: Arc::new(CanvasLayerPaint::default()),
        filter: Arc::new(ImageFilter::blur(1., 1.)),
    });
    assert!(matches!(
        LayerImageScene::from_display_list(list, Size::new(12., 12.), 1.),
        Err(PictureCaptureError::InvalidRecording)
    ));
}

#[test]
fn filter_flag_propagates_through_the_shared_picture_and_retained_image() {
    let empty = DisplayList::default();
    assert!(!empty.may_contain_canvas_filter());
    let mut canvas = Canvas::default();
    canvas.save_layer_filtered(None, CanvasLayerPaint::default(), ImageFilter::blur(1., 1.));
    canvas.rect(
        Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.)),
        Color::WHITE,
    );
    canvas.restore();
    let list = canvas.finish();
    assert!(list.may_contain_canvas_filter());
    let mut tree = incular_rendering::LayerTree::new();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.));
    let root = tree.create_picture(list.clone(), bounds);
    tree.set_root(root);
    let shared = tree.flatten();
    assert!(shared.may_contain_canvas_filter());
    assert!(shared.expanded().may_contain_canvas_filter());
    let image = LayerImageScene::from_display_list(list, Size::new(4., 4.), 1.).unwrap();
    let mut outer = DisplayList::default();
    outer.push(PaintCommand::LayerImage {
        image: Arc::new(image),
        destination: bounds,
    });
    assert!(outer.may_contain_canvas_filter());
}

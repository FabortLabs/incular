use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_image::{ImageHandle, ImageId};
use incular_rendering::{DisplayList, FilterQuality, ImageSampling, PaintCommand};
use incular_runtime::{FrameStats, Runtime};
use incular_widgets::{Texture, TextureAlreadyRegistered, TextureRegistry, Widget};

const SIZE: Size = Size {
    width: 120.,
    height: 60.,
};

fn sample(bytes: [u8; 4]) -> ImageHandle {
    ImageHandle::from_rgba8(1, 1, bytes.to_vec()).unwrap()
}

fn run(runtime: &mut Runtime) -> (DisplayList, FrameStats) {
    runtime.run_frame(Constraints::tight(SIZE)).unwrap()
}

fn images(list: &DisplayList) -> Vec<(ImageId, Rect, Rect, ImageSampling)> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Image {
                image,
                source,
                destination,
                sampling,
                ..
            } => Some((image.id(), *source, *destination, *sampling)),
            _ => None,
        })
        .collect()
}

fn expected(
    frame: &ImageHandle,
    quality: ImageSampling,
) -> [(ImageId, Rect, Rect, ImageSampling); 1] {
    [(
        frame.id(),
        Rect::from_origin_size(
            Offset::ZERO,
            Size::new(
                frame.decoded().width() as f32,
                frame.decoded().height() as f32,
            ),
        ),
        Rect::from_origin_size(Offset::ZERO, SIZE),
        quality,
    )]
}

#[test]
fn texture_forwards_sampling_and_new_frames_are_paint_only() {
    let registry = TextureRegistry::new();
    let producer = registry.register(1).unwrap();
    let first = sample([255, 0, 0, 255]);
    let second = ImageHandle::from_rgba8(2, 3, [0, 255, 0, 255].repeat(6)).unwrap();
    assert_eq!(Texture::new(1).texture_id(), 1);
    assert!(!Texture::new(1).is_frozen());
    assert_eq!(
        Texture::new(1).configured_filter_quality(),
        FilterQuality::Low
    );
    let texture = |quality: Option<FilterQuality>| {
        let texture = Texture::new(1);
        let texture = quality.map_or(texture, |quality| texture.filter_quality(quality));
        Widget::from(texture).with_key("texture")
    };
    let mut runtime = Runtime::new(registry.scope(texture(None))).unwrap();
    assert!(images(&run(&mut runtime).0).is_empty());
    assert!(producer.publish(first.clone()));
    assert!(runtime.frame_requested());
    let (display, frame) = run(&mut runtime);
    assert_eq!(images(&display), expected(&first, ImageSampling::Linear));
    assert_eq!(frame.laid_out_render_objects, 0);
    assert_eq!(frame.rebuilt_elements, 0);
    assert_eq!(frame.updated_elements, 0);
    assert!(!producer.publish(first.clone()));
    assert!(!runtime.frame_requested());

    let element = runtime.tree().element_with_key(&"texture".into()).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    let extent = runtime.tree().element_layout_size(element);
    runtime
        .schedule_update(element, texture(Some(FilterQuality::None)))
        .unwrap();
    let (display, stats) = run(&mut runtime);
    assert_eq!(images(&display), expected(&first, ImageSampling::Nearest));
    assert_eq!(runtime.tree().render_id(element), Some(render));
    assert_eq!(runtime.tree().element_layout_size(element), extent);
    // Changing an immutable descriptor can revisit the wrapper chain.
    // An incoming producer frame, below, must never do that.
    assert!(stats.laid_out_render_objects <= 2);

    assert!(producer.publish(second.clone()));
    let (display, stats) = run(&mut runtime);
    assert_eq!(images(&display), expected(&second, ImageSampling::Nearest));
    assert_eq!(stats.rebuilt_elements, 0);
    assert_eq!(stats.laid_out_render_objects, 0);

    runtime
        .schedule_update(element, texture(Some(FilterQuality::Low)))
        .unwrap();
    assert_eq!(
        images(&run(&mut runtime).0),
        expected(&second, ImageSampling::Linear)
    );
}

#[test]
fn freeze_keeps_the_last_painted_frame_and_unfreeze_uses_the_latest() {
    let registry = TextureRegistry::new();
    let producer = registry.register(1).unwrap();
    let first = sample([255, 0, 0, 255]);
    let second = sample([0, 255, 0, 255]);
    let third = sample([0, 0, 255, 255]);
    assert!(producer.publish(first.clone()));
    let mut runtime = Runtime::new(registry.scope(Texture::new(1))).unwrap();
    assert_eq!(
        images(&run(&mut runtime).0),
        expected(&first, ImageSampling::Linear)
    );

    let root = runtime.tree().root().unwrap();
    assert!(producer.publish(second));
    runtime
        .schedule_update(root, registry.scope(Texture::new(1).freeze(true)))
        .unwrap();
    assert_eq!(
        images(&run(&mut runtime).0),
        expected(&first, ImageSampling::Linear)
    );
    assert!(producer.publish(third.clone()));
    assert!(
        !runtime.frame_requested(),
        "a frozen consumer does not request a frame"
    );
    assert_eq!(
        images(&run(&mut runtime).0),
        expected(&first, ImageSampling::Linear)
    );

    runtime
        .schedule_update(root, registry.scope(Texture::new(1).freeze(false)))
        .unwrap();
    assert_eq!(
        images(&run(&mut runtime).0),
        expected(&third, ImageSampling::Linear)
    );
}

#[test]
fn unknown_ids_are_blank_and_reused_ids_never_show_a_previous_producer() {
    let registry = TextureRegistry::new();
    let other = TextureRegistry::new();
    let foreign = other.register(1).unwrap();
    let first = sample([255, 0, 0, 255]);
    let foreign_frame = sample([255, 255, 0, 255]);
    let replacement = sample([0, 0, 255, 255]);
    assert!(foreign.publish(foreign_frame));
    let mut runtime = Runtime::new(registry.scope(Texture::new(1).freeze(true))).unwrap();
    assert!(images(&run(&mut runtime).0).is_empty());

    let producer = registry.register(1).unwrap();
    assert!(matches!(
        registry.register(1),
        Err(TextureAlreadyRegistered(1))
    ));
    assert!(producer.publish(first.clone()));
    assert_eq!(
        images(&run(&mut runtime).0),
        expected(&first, ImageSampling::Linear)
    );
    drop(producer);
    assert!(runtime.frame_requested());
    assert!(images(&run(&mut runtime).0).is_empty());

    let new = registry.register(1).unwrap();
    assert!(new.publish(replacement.clone()));
    assert_eq!(
        images(&run(&mut runtime).0),
        expected(&replacement, ImageSampling::Linear)
    );

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, registry.scope(Texture::new(2).freeze(true)))
        .unwrap();
    assert!(images(&run(&mut runtime).0).is_empty());
    assert!(new.publish(first));
    assert!(
        !runtime.frame_requested(),
        "the old ID must no longer wake this widget"
    );
}

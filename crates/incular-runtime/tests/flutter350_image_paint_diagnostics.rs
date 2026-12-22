#![cfg(debug_assertions)]

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_image::ImageHandle;
use incular_rendering::{ImageSampling, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{Image, ImagePaintSizeInfo};

fn bitmap(width: u32, height: u32) -> ImageHandle {
    ImageHandle::from_rgba8(width, height, vec![255; (width * height * 4) as usize]).unwrap()
}

fn witness(runtime: &mut Runtime) -> Rc<RefCell<Vec<ImagePaintSizeInfo>>> {
    let mut environment = runtime.environment();
    environment.scale_factor = 3.;
    runtime.set_environment(environment);
    let seen = Rc::new(RefCell::new(Vec::new()));
    runtime.set_debug_on_paint_image(Some(Rc::new({
        let seen = seen.clone();
        move |info| seen.borrow_mut().push(info.clone())
    })));
    seen
}

fn size(height: f32) -> Constraints {
    Constraints::tight(Size::new(200., height))
}

#[test]
fn image_report_deduplicates_an_actual_repaint_but_reports_new_box_size() {
    let picture = bitmap(300, 300);
    let widget = |sampling| {
        Image::new(picture.clone())
            .debug_image_label("test.png")
            .sampling(sampling)
            .into()
    };
    let mut runtime = Runtime::new(widget(ImageSampling::Linear)).unwrap();
    let seen = witness(&mut runtime);
    let (first, _) = runtime.run_frame(size(100.)).unwrap();
    assert!(first.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::Image { destination, .. }
            if destination.size == Size::new(100., 100.)
    )));
    let info = |height: f32| ImagePaintSizeInfo {
        source: "test.png".into(),
        image_size: Size::new(300., 300.),
        display_size: Size::new(600., height * 3.),
    };
    assert_eq!(*seen.borrow(), [info(100.)]);
    let before = runtime.tree().diagnostics().paints;
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, widget(ImageSampling::Nearest))
        .unwrap();
    runtime.run_frame(size(100.)).unwrap();
    assert!(runtime.tree().diagnostics().paints > before);
    assert_eq!(*seen.borrow(), [info(100.)]);

    runtime.run_frame(size(150.)).unwrap();
    assert_eq!(*seen.borrow(), [info(100.), info(150.)]);
    runtime.run_frame(size(150.)).unwrap();
    assert_eq!(seen.borrow().len(), 2);
}

#[test]
fn unnamed_image_reports_the_actual_decoded_shape_and_empty_boxes_do_not_report() {
    let mut runtime = Runtime::new(Image::new(bitmap(300, 200)).into()).unwrap();
    let seen = witness(&mut runtime);
    runtime.run_frame(size(0.)).unwrap();
    assert!(seen.borrow().is_empty());
    runtime.run_frame(size(100.)).unwrap();
    assert_eq!(
        *seen.borrow(),
        [ImagePaintSizeInfo {
            source: "<Unknown Image(300×200)>".into(),
            image_size: Size::new(300., 200.),
            display_size: Size::new(600., 300.),
        }]
    );
}

#[test]
fn oversized_image_warns_and_flips_vertically_only_while_debug_enabled() {
    use incular_config::EdgeInsets;
    use incular_core::{Offset, Rect, Transform};
    use incular_rendering::ColorFilter;
    use incular_widgets::{BoxFit, DebugOversizedImages, OversizedImageWarning, Padding};

    let image = Image::new(bitmap(300, 300))
        .fit(BoxFit::Fill)
        .debug_image_label("TestImage");
    let mut runtime =
        Runtime::new(Padding::new(EdgeInsets::from_ltrb(50., 50., 0., 0.), image).into()).unwrap();
    let mut environment = runtime.environment();
    environment.scale_factor = 3.;
    runtime.set_environment(environment);
    let seen = Rc::new(RefCell::new(Vec::<OversizedImageWarning>::new()));
    let debug = DebugOversizedImages {
        on_warning: Some(Rc::new({
            let seen = seen.clone();
            move |warning| seen.borrow_mut().push(warning.clone())
        })),
        ..Default::default()
    };
    let size = Constraints::tight(Size::new(150., 100.));
    let bounds = Rect::from_origin_size(Offset::new(50., 50.), Size::new(100., 50.));
    let check = |runtime: &mut Runtime, expected: bool| {
        let (paint, _) = runtime.run_frame(size).unwrap();
        let mut transforms = vec![Transform::IDENTITY];
        let mut variants = Vec::new();
        for command in paint.expanded().commands() {
            match command {
                PaintCommand::PushTransform { transform } => {
                    transforms.push(transforms.last().unwrap().then(*transform));
                }
                PaintCommand::PopTransform => {
                    transforms.pop().unwrap();
                }
                PaintCommand::PushColorFilter {
                    filter,
                    bounds: painted,
                    ..
                } => {
                    assert!(expected);
                    assert_eq!(**filter, ColorFilter::invert(1.));
                    assert_eq!(*painted, bounds);
                }
                PaintCommand::Image { destination, .. } => {
                    let actual = transforms.last().unwrap();
                    assert_eq!(actual.transform_rect_bbox(*destination), bounds);
                    variants.push(actual.transform_point(destination.origin));
                }
                _ => {}
            }
        }
        assert_eq!(transforms.len(), 1);
        assert_eq!(
            variants,
            [Offset::new(50., if expected { 100. } else { 50. })]
        );
        assert_eq!(
            paint
                .expanded()
                .commands()
                .iter()
                .filter(|c| matches!(c, PaintCommand::PushColorFilter { .. }))
                .count(),
            usize::from(expected)
        );
    };
    check(&mut runtime, false);
    assert!(seen.borrow().is_empty());
    assert!(!runtime.frame_requested());

    runtime.set_debug_invert_oversized_images(Some(debug.clone()));
    assert!(runtime.frame_requested());
    check(&mut runtime, true);
    assert!(!runtime.frame_requested());
    assert_eq!(seen.borrow().len(), 1);
    let warning = seen.borrow()[0].clone();
    assert_eq!(warning.overhead_bytes, 240_000);
    assert_eq!(warning.size.display_size, Size::new(300., 150.));
    assert_eq!(
        warning.to_string(),
        "Image TestImage has a display size of 300×150 but a decode size of 300×300, which uses an additional 234KB (assuming a device pixel ratio of 3.0).\n\nConsider resizing the asset ahead of time, supplying a cacheWidth parameter of 300, a cacheHeight parameter of 150, or using a ResizeImage."
    );

    // Flutter's comparison is strictly greater than the allowance.
    runtime.set_debug_invert_oversized_images(Some(DebugOversizedImages {
        overhead_allowance: warning.overhead_bytes,
        ..debug.clone()
    }));
    check(&mut runtime, false);
    assert_eq!(seen.borrow().len(), 1);

    runtime.set_debug_invert_oversized_images(Some(debug));
    check(&mut runtime, true);
    runtime.set_debug_invert_oversized_images(None);
    assert!(runtime.frame_requested());
    check(&mut runtime, false);
    assert!(!runtime.frame_requested());
    runtime.set_debug_invert_oversized_images(None);
    assert!(!runtime.frame_requested());
    assert_eq!(seen.borrow().len(), 2);
}

#[test]
fn a_nearly_native_sized_image_does_not_gain_a_debug_effect() {
    use incular_widgets::{DebugOversizedImages, OversizedImageWarning};

    let picture = Image::new(bitmap(300, 300)).debug_image_label("TestImage");
    let mut runtime = Runtime::new(picture.into()).unwrap();
    let seen = Rc::new(RefCell::new(Vec::<OversizedImageWarning>::new()));
    let mut environment = runtime.environment();
    environment.scale_factor = 3.;
    runtime.set_environment(environment);
    runtime.set_debug_invert_oversized_images(Some(DebugOversizedImages {
        on_warning: Some(Rc::new({
            let seen = seen.clone();
            move |warning| seen.borrow_mut().push(warning.clone())
        })),
        ..Default::default()
    }));
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(290., 290.)))
        .unwrap();
    assert!(seen.borrow().is_empty());
    assert!(
        !paint
            .expanded()
            .commands()
            .iter()
            .any(|c| matches!(c, PaintCommand::PushColorFilter { .. }))
    );
    assert!(
        paint
            .expanded()
            .commands()
            .iter()
            .any(|c| matches!(c, PaintCommand::Image { .. }))
    );
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct StreamImage(incular_image::ImageStream);

impl incular_image::ImageProvider for StreamImage {
    fn load(&self) -> Result<ImageHandle, incular_image::ImageError> {
        panic!("use the provider's stream")
    }

    fn resolve(&self, _: &incular_image::ImageConfiguration) -> incular_image::ImageStream {
        self.0.clone()
    }
}

#[test]
fn mounted_provider_paint_reports_the_label_and_exact_physical_dimensions() {
    use incular_image::ImageStream;
    use incular_widgets::{Center, SizedBox};

    let stream = ImageStream::ready(bitmap(100, 100)).with_debug_label("test.png");
    let screen = Center::new(SizedBox::square(50.).child(Image::provider(StreamImage(stream))));
    let mut runtime = Runtime::new(screen.into()).unwrap();
    let seen = witness(&mut runtime);
    let (list, _) = runtime.run_frame(size(200.)).unwrap();
    assert!(list.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::Image { destination, .. }
            if destination.size == Size::new(50., 50.)
    )));
    assert_eq!(
        *seen.borrow(),
        [ImagePaintSizeInfo {
            source: "test.png".into(),
            image_size: Size::new(100., 100.),
            display_size: Size::new(150., 150.),
        }]
    );
    runtime.run_frame(size(200.)).unwrap();
    assert_eq!(seen.borrow().len(), 1);
}

#[test]
fn gapless_replacement_keeps_the_visible_frame_label_until_the_new_pixels_arrive() {
    use incular_image::ImageStream;

    let first = StreamImage(ImageStream::ready(bitmap(100, 90)).with_debug_label("first.png"));
    let (pending, complete) = ImageStream::loading();
    let second = StreamImage(pending.with_debug_label("second.png"));
    let view = |source, width| {
        Image::provider(source)
            .width(width)
            .height(40.)
            .gapless_playback(true)
            .into()
    };
    let mut runtime = Runtime::new(view(first, 50.)).unwrap();
    let seen = witness(&mut runtime);
    let limits = Constraints::loose(Size::new(100., 100.));
    runtime.run_frame(limits).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, view(second, 30.)).unwrap();
    runtime.run_frame(limits).unwrap();
    assert!(complete.complete(bitmap(70, 80)));
    runtime.run_frame(limits).unwrap();
    let seen = seen.borrow();
    assert_eq!(seen.len(), 3);
    assert_eq!(
        (&*seen[0].source, seen[0].image_size),
        ("first.png", Size::new(100., 90.))
    );
    assert_eq!(
        (&*seen[1].source, seen[1].display_size),
        ("first.png", Size::new(90., 120.))
    );
    assert_eq!(
        (&*seen[2].source, seen[2].image_size),
        ("second.png", Size::new(70., 80.))
    );
}

#[test]
fn raw_image_repaints_live_opacity_without_losing_its_label_or_layout() {
    use incular_animation::AnimationController;
    use incular_widgets::{RawImage, Widget, internal::Key};
    use std::time::Duration;

    let source = bitmap(10, 10);
    let controller = AnimationController::new(Duration::from_millis(200)).with_vsync();
    controller.set_value(0.25);
    let key = Key::Value(350);
    let raw = RawImage::builder()
        .image(source.clone())
        .debug_image_label("Live raw preview")
        .opacity_animation(controller.clone())
        .build();
    let scene = Widget::from(raw).with_key(key.clone());
    let mut runtime = Runtime::new(scene).unwrap();
    let reports = witness(&mut runtime);
    let bounds = Constraints::tight(Size::new(30., 20.));
    let check = |paint: &incular_rendering::DisplayList, alpha| {
        // The image may be recorded in a shared picture; inspect the scene.
        let paint = paint.expanded();
        assert!(paint.commands().iter().any(|command| matches!(
            command, PaintCommand::PushImageOpacity { alpha: value } if *value == alpha
        )));
        assert!(paint.commands().iter().any(|command| matches!(
            command, PaintCommand::Image { image, .. } if image.id() == source.id()
        )));
    };
    let (first, _) = runtime.run_frame(bounds).unwrap();
    check(&first, 0.25);
    assert_eq!(
        reports.borrow().last().unwrap().source.as_ref(),
        "Live raw preview"
    );
    let outer = runtime.tree().element_with_key(&key).unwrap();
    let image = runtime.tree().children(outer).unwrap()[0];
    let render = runtime.tree().render_id(image).unwrap();
    let before = runtime.tree().diagnostics().layouts;
    controller.set_value(0.75);
    let (second, _) = runtime.run_frame(bounds).unwrap();
    check(&second, 0.75);
    assert_eq!(runtime.tree().render_id(image), Some(render));
    assert_eq!(runtime.tree().diagnostics().layouts, before);
    assert_eq!(reports.borrow().len(), 1);
}

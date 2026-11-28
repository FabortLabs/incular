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
    assert!(first.commands().iter().any(|command| matches!(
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

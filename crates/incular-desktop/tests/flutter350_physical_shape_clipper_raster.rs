//! PhysicalShape's layout-sized path through the actual wgpu compositor.
#![cfg(target_os = "linux")]

use std::rc::Rc;

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::LayerTree;
use incular_runtime::Runtime;
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    BorderSide, CircleBorder, PhysicalShape, ShapeBorder, ShapeBorderClipper, SizedBox, Widget,
    internal::Key,
};

const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn capture(renderer: &mut WgpuRenderer, runtime: &mut Runtime, size: Size) -> CapturedFrame {
    let (list, _) = runtime.run_frame(Constraints::tight(size)).unwrap();
    let mut layers = LayerTree::new();
    let boundary = layers.create_transform(Transform::IDENTITY);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let content = layers.create_picture(list, bounds);
    layers.set_root(boundary);
    layers.set_children(boundary, vec![content]);
    renderer
        .capture_layer_image(
            &layers
                .record_offset_layer_for_image(boundary, bounds, 1.)
                .unwrap(),
        )
        .unwrap()
}

fn sample(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = (4 * (y * frame.width + x)) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

#[test]
fn a_shape_border_clipper_resizes_without_leaving_its_old_pixels() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for physical-shape readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for mode in [
        Clip::None,
        Clip::HardEdge,
        Clip::AntiAlias,
        Clip::AntiAliasWithSaveLayer,
    ] {
        let key = Key::from("physical-shape-pixel-child");
        let child = Widget::from(SizedBox::expand()).with_key(key.clone());
        let clipper = ShapeBorderClipper::new(Rc::new(CircleBorder::new(BorderSide::NONE)), None);
        let mut runtime = Runtime::new(
            PhysicalShape::new(clipper, BLUE, child)
                .clip_behavior(mode)
                .into(),
        )
        .unwrap();
        let element = runtime.tree().element_with_key(&key).unwrap();
        for (size, interior) in [
            (Size::new(100., 40.), (35, 20)),
            (Size::new(40., 100.), (20, 35)),
            (Size::new(100., 40.), (35, 20)),
        ] {
            let image = capture(&mut renderer, &mut runtime, size);
            assert_eq!(runtime.tree().element_with_key(&key), Some(element));
            assert_eq!(
                (image.width, image.height),
                (size.width as u32, size.height as u32)
            );
            assert_eq!(sample(&image, interior.0, interior.1), [0, 0, 255, 255]);
            assert_eq!(sample(&image, 20, 20), [0, 0, 0, 0]);

            let outline = CircleBorder::new(BorderSide::NONE)
                .outer_path(Rect::from_origin_size(Offset::ZERO, size));
            let mut control = Runtime::new(
                PhysicalShape::new(outline, BLUE, SizedBox::expand())
                    .clip_behavior(mode)
                    .into(),
            )
            .unwrap();
            assert_eq!(
                image.rgba8,
                capture(&mut renderer, &mut control, size).rgba8,
                "{mode:?}, {size:?}"
            );
        }
    }
}

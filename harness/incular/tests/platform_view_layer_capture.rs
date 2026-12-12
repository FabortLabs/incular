//! Native surfaces are presented by their host, outside WGPU layer images.

#![cfg(not(target_arch = "wasm32"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::{PlatformEvent, PlatformViewCommand, PlatformViewHostEvent};
use incular_rendering::LayerTree;
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{PlatformViewController, PlatformViewSurface, Positioned, Stack, Widget};

#[test]
fn a_host_owned_view_is_placed_but_not_rasterized_into_the_framework_image() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for platform composition fixture: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let controller = PlatformViewController::new("capture-fixture", Vec::new(), TextDirection::Ltr);
    let dimensions = Size::new(32., 16.);
    let view = Rect::from_origin_size(Offset::new(16., 0.), Size::new(16., 16.));
    let blue = Color::rgba(0, 0, 255, 255);
    let mut runtime = Runtime::new(
        Stack::new([
            Widget::box_(Size::new(16., 16.), blue),
            Positioned::from_rect(view, PlatformViewSurface::new(controller.clone())).into(),
        ])
        .into(),
    )
    .unwrap();
    let bounds = Constraints::tight(dimensions);
    let _ = runtime.run_frame(bounds).unwrap();
    let commands = runtime.take_platform_view_commands();
    assert!(commands.iter().any(|command| matches!(command,
        PlatformViewCommand::Create { id, .. } if *id == controller.id())));
    assert!(commands.iter().any(|command| matches!(command,
        PlatformViewCommand::Place { id, bounds, visible: true, .. } if *id == controller.id() && *bounds == view
    )));
    let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
        PlatformViewHostEvent::Created(controller.id()),
    ));
    let (list, _) = runtime.run_frame(bounds).unwrap();
    assert!(controller.is_created());
    assert_eq!(runtime.tree().platform_view_placements()[0].bounds, view);

    let mut layers = LayerTree::new();
    let root = layers.create_transform(Transform::IDENTITY);
    let frame = Rect::from_origin_size(Offset::ZERO, dimensions);
    let picture = layers.create_picture(list, frame);
    layers.set_children(root, vec![picture]);
    layers.set_root(root);
    let scene = layers
        .record_offset_layer_for_image(root, frame, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (32, 16));
    let pixel = |x: usize, y: usize| &image.rgba8[4 * (32 * y + x)..4 * (32 * y + x) + 4];
    assert_eq!(pixel(8, 8), [0, 0, 255, 255]);
    assert_eq!(pixel(24, 8), [0; 4]);
}

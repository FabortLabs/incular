//! A tinted atlas sprite goes through the public, mounted CustomPaint path.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_image::ImageHandle;
use incular_rendering::{AtlasSprite, BlendMode, Canvas, CanvasImagePaint, RSTransform};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{CustomPaint, RepaintBoundary, internal::WidgetTree};

#[test]
fn custom_paint_preserves_atlas_scope_and_texture_source_color() {
    let size = Size::new(12., 10.);
    let blue = ImageHandle::from_rgba8(1, 1, [0, 0, 255, 255]).unwrap();
    let sprite = AtlasSprite::new(
        Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.)),
        RSTransform::new(4., 0., 3., 4.),
    )
    .with_color(Color::rgba(255, 0, 0, 128));
    let mut canvas = Canvas::default();
    canvas.draw_atlas(
        blue,
        &[sprite],
        BlendMode::SrcIn,
        None,
        CanvasImagePaint::default(),
    );
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(CustomPaint::new(size, canvas.finish())).into())
        .unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (12, 10));
    for (i, actual) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
        let covered = (3..7).contains(&(i % 12)) && (4..8).contains(&(i / 12));
        assert_eq!(
            *actual,
            if covered { [0, 0, 255, 128] } else { [0; 4] },
            "pixel {i}"
        );
    }
}

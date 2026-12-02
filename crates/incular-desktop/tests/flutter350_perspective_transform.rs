#![cfg(target_os = "linux")]

use incular_config::{Alignment, Constraints};
use incular_core::{Color, Matrix4, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, ColoredBox, RepaintBoundary, SizedBox, Transform, Widget, internal::WidgetTree,
};

fn widget(matrix: Matrix4) -> Widget {
    let colored = SizedBox::square(100.).child(ColoredBox::empty(Color::rgba(0, 0, 255, 255)));
    RepaintBoundary::new(Align::new(
        Alignment::TOP_LEFT,
        Transform::from_matrix4(matrix, colored).unwrap(),
    ))
    .into()
}

#[test]
fn retained_perspective_paints_the_projected_plane_instead_of_the_affine_rectangle() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the mounted perspective capture: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut values = *Matrix4::IDENTITY.columns();
    values[7] = 0.01;
    let projective = Matrix4::from_columns(values);
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget(projective)).unwrap();
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    for matrix in [projective, Matrix4::IDENTITY, projective] {
        tree.update(root, widget(matrix)).unwrap();
        tree.layout(Constraints::tight(Size::new(200., 150.)))
            .unwrap();
        let _ = tree.paint();
        let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (200, 150));
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let at = (y * 200 + x) * 4;
            image.rgba8[at..at + 4].try_into().unwrap()
        };
        assert_eq!(pixel(25, 30), BLUE);
        assert_eq!(pixel(125, 30), CLEAR);
        let covered_only_without_projection = if matrix == projective { CLEAR } else { BLUE };
        assert_eq!(pixel(80, 30), covered_only_without_projection);
        assert_eq!(pixel(30, 70), covered_only_without_projection);
    }
}

#[test]
fn cylindrical_projection_rasters_identically_with_or_without_a_child_boundary() {
    use incular_core::{CylindricalOrientation, Offset, Rect};
    use incular_rendering::Canvas;
    use incular_widgets::CustomPaint;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for cylindrical capture: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let bounds = Size::new(800., 600.);
    let ink = Rect::from_origin_size(Offset::new(200., 200.), Size::new(10., 10.));
    let mut canvas = Canvas::default();
    canvas.rect(ink, Color::rgba(255, 0, 0, 255));
    let inside: Widget = CustomPaint::new(Size::ZERO, canvas.finish()).into();
    let scene = |composited, angle| {
        let child = if composited {
            RepaintBoundary::new(inside.clone()).into()
        } else {
            inside.clone()
        };
        let matrix = Matrix4::cylindrical_projection_with(
            100.,
            angle,
            0.003,
            CylindricalOrientation::Vertical,
        );
        Widget::from(RepaintBoundary::new(
            Transform::from_matrix4(matrix, child).unwrap(),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, 0.)).unwrap();
    let mut capture = |composited, angle| {
        tree.update(root, scene(composited, angle)).unwrap();
        tree.layout(Constraints::tight(bounds)).unwrap();
        let _ = tree.paint();
        let elements = tree.element_count();
        let picture = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let image = renderer.capture_layer_image(&picture).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        (elements, image)
    };

    let mut angle = 0.;
    let mut samples = 0;
    while angle <= std::f64::consts::FRAC_PI_4 {
        let (with, layered) = capture(true, angle);
        let (without, plain) = capture(false, angle);
        assert_eq!(
            with,
            without + 1,
            "the child boundary really mounted at {angle}"
        );
        assert!(
            layered.rgba8.chunks_exact(4).any(|p| p == [255, 0, 0, 255]),
            "visible red at {angle}"
        );
        // Compare all pixels, including the antialiased edge and clear
        // surroundings, without retaining a sweep's worth of images.
        let first_diff = layered
            .rgba8
            .iter()
            .zip(&plain.rgba8)
            .position(|(a, b)| a != b);
        assert_eq!(first_diff, None, "wgpu readbacks differ at angle {angle}");
        samples += 1;
        angle += 0.01;
    }
    assert_eq!(samples, 79);
}

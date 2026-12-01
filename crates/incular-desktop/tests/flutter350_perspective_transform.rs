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

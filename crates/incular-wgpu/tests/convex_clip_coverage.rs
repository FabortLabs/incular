#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{ClipCoverage, DisplayList, FillRule, LayerTree, PaintCommand, Path};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn polygon(vertices: &[(f32, f32)]) -> Arc<Path> {
    let mut path = Path::builder();
    let mut vertices = vertices.iter().copied();
    let (x, y) = vertices.next().unwrap();
    path.move_to(Offset::new(x, y));
    for (x, y) in vertices {
        path.line_to(Offset::new(x, y));
    }
    path.close();
    Arc::new(path.build())
}

fn capture(renderer: &mut WgpuRenderer, path: Arc<Path>, coverage: ClipCoverage) -> CapturedFrame {
    let mut tree = LayerTree::new();
    let area = Rect::from_origin_size(Offset::ZERO, Size::new(18., 18.));
    let root = tree.create_transform(Transform::IDENTITY);
    let clip = tree.create_clip_path_with_coverage(path, FillRule::NonZero, coverage);
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: area,
        color: Color::WHITE,
    });
    let paint = tree.create_picture(list, area);
    tree.set_children(clip, vec![paint]);
    tree.set_children(root, vec![clip]);
    tree.set_root(root);
    renderer
        .capture_layer_image(&tree.record_offset_layer_for_image(root, area, 1.).unwrap())
        .unwrap()
}

fn alpha(image: &CapturedFrame, x: u32, y: u32) -> u8 {
    image.rgba8[(4 * (y * image.width + x) + 3) as usize]
}

#[test]
fn a_diagonal_convex_path_covers_exactly_half_a_pixel_in_either_winding() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for analytic clip coverage: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };

    for points in [
        [(0., 0.), (16., 0.), (0., 16.)],
        [(0., 0.), (0., 16.), (16., 0.)],
    ] {
        let path = polygon(&points);
        let aa = capture(&mut renderer, path.clone(), ClipCoverage::AntiAlias);
        let hard = capture(&mut renderer, path, ClipCoverage::HardEdge);
        assert_eq!(alpha(&aa, 6, 8), 255);
        assert!(matches!(alpha(&aa, 7, 8), 127 | 128));
        assert_eq!(alpha(&aa, 8, 8), 0);
        assert!(matches!(alpha(&hard, 7, 8), 0 | 255));
    }

    let concave = polygon(&[(0., 0.), (16., 0.), (4., 4.), (0., 16.)]);
    let aa = capture(&mut renderer, concave.clone(), ClipCoverage::AntiAlias);
    let stencil = capture(&mut renderer, concave, ClipCoverage::HardEdge);
    assert_eq!(
        aa.rgba8, stencil.rgba8,
        "concave contours retain the stencil"
    );
    assert_eq!(alpha(&aa, 2, 2), 255);
    assert_eq!(alpha(&aa, 8, 8), 0);
}

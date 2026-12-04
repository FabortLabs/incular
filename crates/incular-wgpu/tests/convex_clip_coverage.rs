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

fn capture(
    renderer: &mut WgpuRenderer,
    path: Arc<Path>,
    coverage: ClipCoverage,
    colors: &[Color],
) -> CapturedFrame {
    let mut tree = LayerTree::new();
    let area = Rect::from_origin_size(Offset::ZERO, Size::new(18., 18.));
    let root = tree.create_transform(Transform::IDENTITY);
    let clip = tree.create_clip_path_with_coverage(path, FillRule::NonZero, coverage);
    let mut list = DisplayList::new();
    for &color in colors {
        list.push(PaintCommand::Rect { rect: area, color });
    }
    let paint = tree.create_picture(list, area);
    tree.set_children(clip, vec![paint]);
    tree.set_children(root, vec![clip]);
    tree.set_root(root);
    renderer
        .capture_layer_image(&tree.record_offset_layer_for_image(root, area, 1.).unwrap())
        .unwrap()
}

fn at(image: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let start = (4 * (y * image.width + x)) as usize;
    image.rgba8[start..start + 4].try_into().unwrap()
}

fn alpha(image: &CapturedFrame, x: u32, y: u32) -> u8 {
    at(image, x, y)[3]
}

fn headless() -> Option<WgpuRenderer> {
    Some(match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for analytic clip coverage: {error}");
            return None;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    })
}

#[test]
fn a_diagonal_convex_path_covers_exactly_half_a_pixel_in_either_winding() {
    let Some(mut renderer) = headless() else {
        return;
    };
    for points in [
        [(0., 0.), (16., 0.), (0., 16.)],
        [(0., 0.), (0., 16.), (16., 0.)],
    ] {
        let path = polygon(&points);
        let aa = capture(
            &mut renderer,
            path.clone(),
            ClipCoverage::AntiAlias,
            &[Color::WHITE],
        );
        let hard = capture(&mut renderer, path, ClipCoverage::HardEdge, &[Color::WHITE]);
        assert_eq!(alpha(&aa, 6, 8), 255);
        assert!(matches!(alpha(&aa, 7, 8), 127 | 128));
        assert_eq!(alpha(&aa, 8, 8), 0);
        assert!(matches!(alpha(&hard, 7, 8), 0 | 255));
    }

    let concave = polygon(&[(0., 0.), (16., 0.), (4., 4.), (0., 16.)]);
    let aa = capture(
        &mut renderer,
        concave.clone(),
        ClipCoverage::AntiAlias,
        &[Color::WHITE],
    );
    let stencil = capture(
        &mut renderer,
        concave,
        ClipCoverage::HardEdge,
        &[Color::WHITE],
    );
    assert_eq!(
        aa.rgba8, stencil.rgba8,
        "concave contours retain the stencil"
    );
    assert_eq!(alpha(&aa, 2, 2), 255);
    assert_eq!(alpha(&aa, 8, 8), 0);

    let twice = polygon(&[
        (0., 0.),
        (16., 0.),
        (0., 16.),
        (0., 0.),
        (16., 0.),
        (0., 16.),
    ]);
    let aa = capture(
        &mut renderer,
        twice.clone(),
        ClipCoverage::AntiAlias,
        &[Color::WHITE],
    );
    let stencil = capture(
        &mut renderer,
        twice,
        ClipCoverage::HardEdge,
        &[Color::WHITE],
    );
    assert_eq!(
        aa.rgba8, stencil.rgba8,
        "a repeated circuit is not an analytic contour"
    );
}

#[test]
fn save_layer_applies_a_convex_path_mask_once_to_the_composed_subtree() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let triangle = polygon(&[(0., 0.), (16., 0.), (0., 16.)]);
    let colors = [Color::rgba(255, 0, 0, 255), Color::WHITE];
    let repeated = capture(
        &mut renderer,
        triangle.clone(),
        ClipCoverage::AntiAlias,
        &colors,
    );
    let isolated = capture(
        &mut renderer,
        triangle,
        ClipCoverage::AntiAliasWithSaveLayer,
        &colors,
    );

    // Two ordinary glancing draws let the red backing show through;
    // isolation composites the white over red before applying half coverage.
    let [red, green, blue, alpha] = at(&repeated, 7, 8);
    assert!(red > green && green == blue && (190..=192).contains(&alpha));
    let [red, green, blue, alpha] = at(&isolated, 7, 8);
    assert!(red == green && green == blue && (127..=128).contains(&alpha));
    assert_eq!(at(&isolated, 6, 8), [255; 4]);
    assert_eq!(at(&isolated, 8, 8), [0; 4]);
}

#[test]
fn an_open_path_hit_test_matches_its_fill_without_closing_its_stroke() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let mut path = Path::builder();
    path.move_to(Offset::new(2., 2.))
        .line_to(Offset::new(15., 2.))
        .line_to(Offset::new(15., 15.));
    let open = Arc::new(path.build());
    let closed = polygon(&[(2., 2.), (15., 2.), (15., 15.)]);
    let fill = |renderer: &mut WgpuRenderer, path: Arc<Path>| {
        capture(renderer, path, ClipCoverage::AntiAlias, &[Color::WHITE])
    };
    let open_fill = fill(&mut renderer, open.clone());
    let closed_fill = fill(&mut renderer, closed.clone());
    assert_eq!(open_fill.rgba8, closed_fill.rgba8);
    for (x, y, inside) in [(11, 5, true), (5, 11, false), (16, 5, false)] {
        assert_eq!(alpha(&open_fill, x, y), if inside { 255 } else { 0 });
        assert_eq!(
            open.contains_filled(Offset::new(x as f32 + 0.5, y as f32 + 0.5)),
            inside
        );
    }
    let stroke = |renderer: &mut WgpuRenderer, path: Arc<Path>| {
        let mut tree = LayerTree::new();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(18., 18.));
        let mut list = DisplayList::new();
        list.push(PaintCommand::StrokePath {
            path,
            brush: incular_rendering::Brush::Solid(Color::WHITE),
            stroke: incular_rendering::Stroke {
                width: 2.,
                ..Default::default()
            },
        });
        let picture = tree.create_picture(list, bounds);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap()
    };
    let open_stroke = stroke(&mut renderer, open);
    let closed_stroke = stroke(&mut renderer, closed);
    assert_eq!(alpha(&open_stroke, 8, 8), 0);
    assert_eq!(alpha(&closed_stroke, 8, 8), 255);
    assert_eq!(alpha(&open_stroke, 10, 2), 255);
}

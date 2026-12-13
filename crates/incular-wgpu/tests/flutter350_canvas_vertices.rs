#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, LayerTree, VertexMode, Vertices};
use incular_wgpu::WgpuRenderer;

const SIZE: Size = Size {
    width: 16.,
    height: 16.,
};

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("Unable to create headless renderer: {error}");
            None
        }
        Err(error) => panic!("Required headless renderer: {error}"),
    }
}

fn capture(renderer: &mut WgpuRenderer, vertices: &Vertices, color: Color) -> Vec<u8> {
    let mut canvas = Canvas::default();
    canvas.draw_solid_vertices(vertices, color);
    capture_canvas(renderer, canvas)
}

fn capture_canvas(renderer: &mut WgpuRenderer, canvas: Canvas) -> Vec<u8> {
    let region = Rect::from_origin_size(Offset::ZERO, SIZE);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let child = tree.create_picture(canvas.finish(), region);
    tree.set_children(root, vec![child]);
    tree.set_root(root);
    renderer
        .capture_layer_image(
            &tree
                .record_offset_layer_for_image(root, region, 1.)
                .unwrap(),
        )
        .unwrap()
        .rgba8
}

#[test]
fn solid_vertex_topologies_match_flutter_without_a_shared_edge_seam() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let [a, b, c, d] = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
        Offset::new(2., 13.),
    ];
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices/vertices.rgba"
    );
    const FRAME: usize = 16 * 16 * 4;
    let color = Color::rgba(128, 64, 32, 128);
    for (frame, vertices) in [
        (
            0,
            Vertices::new(
                VertexMode::Triangles,
                &[a, b, c, d],
                Some(&[0, 1, 2, 0, 2, 3]),
            )
            .unwrap(),
        ),
        (
            2,
            Vertices::new(VertexMode::TriangleStrip, &[a, b, d, c], None).unwrap(),
        ),
        (
            3,
            Vertices::new(VertexMode::TriangleFan, &[a, b, c, d], None).unwrap(),
        ),
    ] {
        let expected = &pinned[frame * FRAME..(frame + 1) * FRAME];
        let actual = capture(&mut renderer, &vertices, color);
        assert_eq!(actual.len(), expected.len());
        assert_eq!(
            actual
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.as_chunks::<4>().0.iter())
                .enumerate()
                .find(|(_, (actual, expected))| actual != expected),
            None,
            "mesh frame {frame}: first mismatched pixel"
        );
    }
}

#[test]
fn true_triangle_overlap_blends_twice_and_a_repeat_reuses_the_mesh() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let positions = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
    ];
    let vertices =
        Vertices::new(VertexMode::Triangles, &positions, Some(&[0, 1, 2, 0, 1, 2])).unwrap();
    let color = Color::rgba(255, 0, 0, 128);
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices/vertices.rgba"
    );
    const FRAME: usize = 16 * 16 * 4;
    let first = capture(&mut renderer, &vertices, color);
    let empty_indices = Vertices::new(VertexMode::Triangles, &positions, Some(&[])).unwrap();
    for (i, actual) in [
        (7, first.clone()),
        (8, capture(&mut renderer, &empty_indices, color)),
    ] {
        let expected = &pinned[i * FRAME..(i + 1) * FRAME];
        assert_eq!(
            actual
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.as_chunks::<4>().0.iter())
                .enumerate()
                .find(|(_, (a, b))| a != b),
            None,
            "mesh frame {i}: first mismatched pixel"
        );
    }
    assert_eq!(&first[..4], [0, 0, 0, 0]);
    let uploads = renderer.counters().path_gpu_uploads;
    assert_eq!(first, capture(&mut renderer, &vertices.clone(), color));
    assert_eq!(renderer.counters().path_gpu_uploads, uploads);
}

#[test]
fn premultiplied_vertex_colors_match_flutter_before_layer_opacity() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let [a, b, c, d] = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
        Offset::new(2., 13.),
    ];
    let colors = [
        Color::rgba(255, 0, 0, 255),
        Color::rgba(0, 255, 0, 255),
        Color::rgba(0, 0, 255, 255),
        Color::rgba(255, 255, 255, 128),
    ];
    let grid = Vertices::new(
        VertexMode::Triangles,
        &[a, b, c, d],
        Some(&[0, 1, 2, 0, 2, 3]),
    )
    .unwrap()
    .with_colors(&colors)
    .unwrap();
    let tri = Vertices::new(VertexMode::Triangles, &[a, b, c], None)
        .unwrap()
        .with_colors(&colors[..3])
        .unwrap();
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices/vertices.rgba"
    );
    const FRAME: usize = 16 * 16 * 4;
    let overlap = Vertices::new(VertexMode::Triangles, &[a, b, c, a, b, c], None)
        .unwrap()
        .with_colors(&[
            colors[0], colors[0], colors[0], colors[2], colors[2], colors[2],
        ])
        .unwrap();
    for (case, mesh) in [(1, grid), (9, tri), (10, overlap)] {
        let mut canvas = Canvas::default();
        canvas.draw_colored_vertices(&mesh, 0.5).unwrap();
        let actual = capture_canvas(&mut renderer, canvas);
        if let Ok(output) = std::env::var("INCULAR_VERTEX_CAPTURE_DIR") {
            std::fs::write(
                std::path::Path::new(&output).join(format!("native-{case}.rgba")),
                &actual,
            )
            .unwrap();
        }
        let expected = &pinned[case * FRAME..(case + 1) * FRAME];
        assert_eq!(actual.len(), expected.len());
        let differences: Vec<_> = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
            .filter(|(_, (actual, expected))| actual != expected)
            .collect();
        assert!(
            differences.is_empty(),
            "mesh frame {case}: {} differences, first {:?}",
            differences.len(),
            differences.first()
        );
    }
}

#[test]
fn linear_shader_samples_vertex_texture_coordinates_instead_of_positions() {
    use incular_rendering::{BlendMode, GradientStops, LinearGradient};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let a = Offset::new(2., 2.);
    let b = Offset::new(13., 2.);
    let c = Offset::new(13., 13.);
    let d = Offset::new(2., 13.);
    let red = Color::rgba(255, 0, 0, 255);
    let mesh = Vertices::new(VertexMode::Triangles, &[a, b, c], None)
        .unwrap()
        .with_colors(&[
            red,
            Color::rgba(0, 255, 0, 255),
            Color::rgba(0, 0, 255, 255),
        ])
        .unwrap();
    let stops = GradientStops::even(&[Color::rgba(255, 255, 255, 128), red]);
    let brush = LinearGradient::new(a, c, stops);
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices/vertices.rgba"
    );
    let mut problems = Vec::new();
    let gradient_uploads = renderer.counters().gradient_resource_uploads;
    const FRAME: usize = 16 * 16 * 4;
    for (case, mode) in [
        (4, BlendMode::Src),
        (5, BlendMode::Dst),
        (6, BlendMode::Modulate),
    ] {
        let mesh = if case == 6 {
            mesh.with_texture_coordinates(&[d, c, b]).unwrap()
        } else {
            mesh.clone()
        };
        let mut canvas = Canvas::default();
        canvas.draw_linear_gradient_vertices(&mesh, brush.clone(), mode, 0.5);
        let actual = capture_canvas(&mut renderer, canvas);
        if let Ok(output) = std::env::var("INCULAR_VERTEX_CAPTURE_DIR") {
            std::fs::write(
                std::path::Path::new(&output).join(format!("native-shader-{case}.rgba")),
                &actual,
            )
            .unwrap();
        }
        let expected = &pinned[case * FRAME..(case + 1) * FRAME];
        let differences: Vec<_> = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
            .filter(|(_, (actual, expected))| actual != expected)
            .collect();
        if !differences.is_empty() {
            problems.push((
                case,
                differences.len(),
                differences[0].0,
                *differences[0].1.0.first().unwrap(),
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        renderer.counters().gradient_resource_uploads,
        gradient_uploads
    );
}

#[test]
fn linear_mesh_tiles_sample_the_explicit_texture_space_outside_the_ramp() {
    use incular_rendering::{BlendMode, GradientStops, LinearGradient, TileMode};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let positions = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
    ];
    let uv = [
        Offset::new(-4., 0.),
        Offset::new(14., 0.),
        Offset::new(14., 11.),
    ];
    let geometry = Vertices::new(VertexMode::Triangles, &positions, None)
        .unwrap()
        .with_texture_coordinates(&uv)
        .unwrap();
    let stops = GradientStops::even(&[Color::rgba(255, 0, 0, 255), Color::rgba(0, 0, 255, 255)]);
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices-tiles/vertices-tiles.rgba"
    );
    const FRAME: usize = 16 * 16 * 4;
    assert_eq!(pinned.len(), 4 * FRAME);
    let mut problems = Vec::new();
    for (tile, expected) in [
        TileMode::Clamp,
        TileMode::Repeated,
        TileMode::Mirror,
        TileMode::Decal,
    ]
    .into_iter()
    .zip(pinned.as_chunks::<FRAME>().0.iter())
    {
        let mut shader = LinearGradient::new(Offset::ZERO, Offset::new(8., 0.), stops.clone());
        shader.tile_mode = tile;
        let mut canvas = Canvas::default();
        canvas.draw_linear_gradient_vertices(&geometry, shader, BlendMode::Modulate, 1.);
        let actual = capture_canvas(&mut renderer, canvas);
        assert_eq!(actual.len(), expected.len());
        if let Some((pixel, (a, e))) = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
            .find(|(_, (a, e))| a != e)
        {
            problems.push(format!("{tile:?} at {pixel}: wgpu {a:?}, Flutter {e:?}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn radial_and_sweep_mesh_shaders_match_in_texture_space() {
    use incular_rendering::{
        BlendMode, Brush, GradientStops, RadialGradient, SweepGradient, TileMode,
    };

    let Some(mut renderer) = renderer() else {
        return;
    };
    let p = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
    ];
    let uv = [
        Offset::new(-2., 4.),
        Offset::new(13., 4.),
        Offset::new(13., 15.),
    ];
    let local = Vertices::new(VertexMode::Triangles, &p, None).unwrap();
    let texture = local.with_texture_coordinates(&uv).unwrap();
    let stops =
        GradientStops::even(&[Color::rgba(255, 255, 255, 128), Color::rgba(0, 0, 255, 255)]);
    let center = Offset::new(8., 6.);
    let radial = RadialGradient::new(center, 7., stops.clone());
    let mirrored = RadialGradient {
        tile_mode: TileMode::Mirror,
        ..radial.clone()
    };
    let sweep = SweepGradient::new(center, 0., stops);
    let sector = SweepGradient {
        tile_mode: TileMode::Decal,
        ..sweep.clone().with_end_angle(1.5 * std::f32::consts::PI)
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices-radial-sweep/vertices-radial-sweep.rgba"
    );
    const STRIDE: usize = 16 * 16 * 4;
    let mut differences = Vec::new();
    for (i, (mesh, shader)) in [
        (&local, Brush::RadialGradient(radial)),
        (&texture, Brush::RadialGradient(mirrored)),
        (&local, Brush::SweepGradient(sweep)),
        (&texture, Brush::SweepGradient(sector)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut canvas = Canvas::default();
        canvas
            .draw_gradient_vertices(mesh, shader, BlendMode::Src, 0.6)
            .unwrap();
        let actual = capture_canvas(&mut renderer, canvas);
        let expected = &pinned[i * STRIDE..(i + 1) * STRIDE];
        if let Some((pixel, (actual, expected))) = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
            .find(|(_, (actual, expected))| actual != expected)
        {
            differences.push(format!(
                "case {i} pixel {pixel}: {actual:?} vs {expected:?}"
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn short_linear_mesh_ramp_keeps_its_interpolation_and_tiling() {
    use incular_rendering::{BlendMode, GradientStops, LinearGradient, TileMode};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let positions = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
    ];
    let mesh = Vertices::new(VertexMode::Triangles, &positions, None).unwrap();
    let stops = GradientStops::even(&[Color::rgba(255, 0, 0, 255), Color::rgba(0, 0, 255, 255)]);
    // Binary scaling avoids changing UV rounding while shortening the ramp.
    let mut frame = |span: f32, coordinates: [f32; 3], tile: TileMode| {
        let uv = coordinates.map(|x| Offset::new(x, 0.));
        let geometry = mesh.with_texture_coordinates(&uv).unwrap();
        let mut shader = LinearGradient::new(Offset::ZERO, Offset::new(span, 0.), stops.clone());
        shader.tile_mode = tile;
        let mut canvas = Canvas::default();
        canvas.draw_linear_gradient_vertices(&geometry, shader, BlendMode::Src, 1.);
        capture_canvas(&mut renderer, canvas)
    };
    for tile in [
        TileMode::Clamp,
        TileMode::Repeated,
        TileMode::Mirror,
        TileMode::Decal,
    ] {
        let uv = [-0.25, 1.25, 1.25];
        assert_eq!(
            frame(1. / 128., uv.map(|x| x / 128.), tile),
            frame(1., uv, tile),
            "{tile:?}"
        );
    }
    assert_eq!(
        frame(0., [0.; 3], TileMode::Clamp),
        frame(1., [1.; 3], TileMode::Clamp)
    );
    assert_eq!(
        frame(0., [0.; 3], TileMode::Repeated),
        frame(1., [0.; 3], TileMode::Repeated)
    );
}

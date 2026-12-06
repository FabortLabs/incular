#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, DisplayList, LayerTree, Paint};
use incular_wgpu::WgpuRenderer;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn capture(renderer: &mut WgpuRenderer, list: DisplayList) -> Vec<u8> {
    let region = rect(0., 0., 16., 16.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, region);
    tree.set_children(root, vec![picture]);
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

fn draw(canvas: &mut Canvas, bounds: Rect, color: Color) {
    canvas.draw_rect(bounds, &Paint::new().color(color));
}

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

#[test]
fn source_over_opacity_layers_match_flutter_on_restore() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-save-layer/save-layer.rgba"
    );
    const STRIDE: usize = 16 * 16 * 4;
    assert_eq!(pinned.len(), 8 * STRIDE);
    let red = Color::rgba(255, 0, 0, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    for case in [0, 1, 2, 6] {
        let mut canvas = Canvas::default();
        if case == 6 {
            draw(&mut canvas, rect(0., 0., 16., 16.), blue);
        }
        let hint = matches!(case, 1 | 2).then(|| rect(6., 6., 4., 4.));
        canvas.save_opacity_layer(hint, if case == 2 { 1. } else { 0.5 });
        if case == 6 {
            canvas.save_opacity_layer(None, 0.5);
        }
        draw(&mut canvas, rect(2., 2., 8., 8.), red);
        if case <= 2 {
            draw(&mut canvas, rect(6., 5., 8., 8.), green);
        } else {
            canvas.restore();
        }
        canvas.restore();
        if case == 1 {
            draw(&mut canvas, rect(14., 0., 2., 2.), Color::WHITE);
        }
        let actual = capture(&mut renderer, canvas.finish());
        let expected = &pinned[case * STRIDE..(case + 1) * STRIDE];
        assert_eq!(actual.len(), expected.len());
        let difference = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
            .find(|(_, (actual, expected))| actual != expected);
        assert_eq!(difference, None, "case {case}: first mismatched pixel");
    }
}

#[test]
fn reused_recording_gets_independent_isolation_under_reflection() {
    use incular_rendering::PaintCommand;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut canvas = Canvas::default();
    canvas.save_opacity_layer(Some(rect(0., 0., 6., 6.)), 0.5);
    draw(
        &mut canvas,
        rect(0., 0., 2., 6.),
        Color::rgba(255, 0, 0, 255),
    );
    draw(
        &mut canvas,
        rect(2., 0., 4., 6.),
        Color::rgba(0, 255, 0, 255),
    );
    canvas.restore();
    let layer = canvas.finish();
    let mut scene = DisplayList::default();
    scene.extend_from(&layer);
    scene.push(PaintCommand::PushTransform {
        transform: Transform::from_coefficients([-1., 0., 0., 1., 15., 0.]),
    });
    scene.extend_from(&layer);
    scene.push(PaintCommand::PopTransform);

    let pixels = capture(&mut renderer, scene.clone());
    let pixel = |x: usize, y: usize| &pixels[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4];
    assert_eq!(pixel(0, 2), [255, 0, 0, 128]);
    assert_eq!(pixel(3, 2), [0, 255, 0, 128]);
    assert_eq!(pixel(8, 2), [0, 0, 0, 0]);
    assert_eq!(pixel(11, 2), [0, 255, 0, 128]);
    assert_eq!(pixel(14, 2), [255, 0, 0, 128]);
    assert_eq!(pixel(15, 2), [0, 0, 0, 0]);
    assert_eq!(capture(&mut renderer, scene), pixels);
}

#[test]
fn layer_color_filter_uses_faded_source_and_can_fill_transparent_pixels() {
    use incular_rendering::{BlendMode, CanvasLayerPaint, ColorFilter};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-save-layer-filters/filtered-layers.rgba"
    );
    let original = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-save-layer/save-layer.rgba"
    );
    const STRIDE: usize = 16 * 16 * 4;
    assert_eq!(pinned.len(), 5 * STRIDE);
    let blue = Color::rgba(0, 0, 255, 255);
    let red = Color::rgba(255, 0, 0, 255);
    let green = Color::rgba(0, 255, 0, 255);
    for case in 0..6 {
        let mut canvas = Canvas::default();
        draw(&mut canvas, rect(0., 0., 16., 16.), blue);
        canvas.save_clip(if case == 5 {
            rect(4., 4., 8., 8.)
        } else {
            rect(2., 2., 12., 12.)
        });
        let filter = match case {
            0 => ColorFilter::blend(green, BlendMode::SrcIn),
            5 => ColorFilter::blend(Color::rgba(0, 255, 0, 128), BlendMode::SrcIn),
            _ => ColorFilter::blend(green, BlendMode::Src),
        };
        canvas.save_layer(
            matches!(case, 1 | 2).then(|| rect(4., 4., 8., 8.)),
            CanvasLayerPaint {
                opacity: match case {
                    4 => 0.,
                    5 => 1.,
                    _ => 0.5,
                },
                color_filter: Some(filter),
                ..CanvasLayerPaint::default()
            },
        );
        if !matches!(case, 2 | 3) {
            let mark = if case == 5 {
                rect(2., 2., 8., 8.)
            } else {
                rect(6., 6., 3., 3.)
            };
            draw(&mut canvas, mark, red);
        }
        canvas.restore();
        canvas.restore();
        let expected = if case == 5 {
            &original[7 * STRIDE..8 * STRIDE]
        } else {
            &pinned[case * STRIDE..(case + 1) * STRIDE]
        };
        let actual = capture(&mut renderer, canvas.finish());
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
            "filtered frame {case}: first mismatched pixel"
        );
    }
}

#[test]
fn source_restore_replaces_transparent_pixels_but_preserves_the_previous_clip() {
    use incular_rendering::{BlendMode, CanvasLayerPaint, ClipOp, ColorFilter};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-save-layer-source/source-layers.rgba"
    );
    let original = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-save-layer/save-layer.rgba"
    );
    const STRIDE: usize = 16 * 16 * 4;
    assert_eq!(pinned.len(), 5 * STRIDE);
    let blue = Color::rgba(0, 0, 255, 255);
    let red = Color::rgba(255, 0, 0, 255);
    let green = Color::rgba(0, 255, 0, 255);
    for case in 0..8 {
        let mut canvas = Canvas::default();
        draw(&mut canvas, rect(0., 0., 16., 16.), blue);
        let previous_clip = match case {
            1 | 2 => Some((rect(3.25, 3.25, 9.5, 9.5), ClipOp::Intersect, true)),
            3 => Some((rect(3.25, 3.25, 9.5, 9.5), ClipOp::Difference, true)),
            4 | 6 | 7 => Some((rect(4., 4., 8., 8.), ClipOp::Intersect, false)),
            _ => None,
        };
        if let Some((rect, op, aa)) = previous_clip {
            canvas.save_clip_rect(rect, op, aa);
        }
        canvas.save_layer(
            matches!(case, 3 | 4 | 7).then(|| rect(6., 6., 4., 4.)),
            CanvasLayerPaint {
                opacity: if case == 4 { 64. / 255. } else { 1. },
                color_filter: (case == 4).then(|| ColorFilter::blend(green, BlendMode::SrcIn)),
                blend_mode: BlendMode::Src,
            },
        );
        if !matches!(case, 0 | 1 | 6) {
            draw(&mut canvas, rect(2., 2., 8., 8.), red);
        }
        canvas.restore();
        if previous_clip.is_some() {
            canvas.restore();
        }
        let expected = if case >= 5 {
            &original[(case - 2) * STRIDE..(case - 1) * STRIDE]
        } else {
            &pinned[case * STRIDE..(case + 1) * STRIDE]
        };
        let actual = capture(&mut renderer, canvas.finish());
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
            "Source frame {case}: first mismatched pixel"
        );
    }
}

#[test]
fn blend_mode_controls_whether_transparent_layer_pixels_ignore_the_bounds_hint() {
    use incular_rendering::{BlendMode, CanvasLayerPaint};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-save-layer-blend-modes/blend-modes.rgba"
    );
    const STRIDE: usize = 16 * 16 * 4;
    let modes = [
        BlendMode::Clear,
        BlendMode::Dst,
        BlendMode::SrcIn,
        BlendMode::DstIn,
        BlendMode::SrcOut,
        BlendMode::DstAtop,
        BlendMode::Modulate,
        BlendMode::Multiply,
        BlendMode::DstOut,
        BlendMode::Plus,
        BlendMode::SrcAtop,
        BlendMode::Screen,
    ];
    assert_eq!(pinned.len(), modes.len() * STRIDE);
    for (mode, expected) in modes.into_iter().zip(pinned.as_chunks::<STRIDE>().0.iter()) {
        let mut canvas = Canvas::default();
        draw(
            &mut canvas,
            rect(0., 0., 16., 16.),
            Color::rgba(0, 0, 255, 255),
        );
        canvas.save_clip(rect(2., 2., 12., 12.));
        canvas.save_layer(
            Some(rect(6., 6., 4., 4.)),
            CanvasLayerPaint {
                blend_mode: mode,
                ..CanvasLayerPaint::default()
            },
        );
        draw(
            &mut canvas,
            rect(4., 4., 4., 4.),
            Color::rgba(255, 0, 0, 255),
        );
        canvas.restore();
        canvas.restore();
        let actual = capture(&mut renderer, canvas.finish());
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
            "mode {mode:?}: first mismatched pixel"
        );
    }
}

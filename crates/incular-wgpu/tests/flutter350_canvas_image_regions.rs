#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_rendering::{
    BlendMode, Canvas, CanvasImagePaint, ColorFilter, ImageSampling, LayerTree,
};
use incular_wgpu::WgpuRenderer;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn source() -> ImageHandle {
    let palette = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
        [255, 0, 255, 255],
        [0, 255, 255, 255],
        [32, 80, 128, 255],
        [160, 64, 32, 255],
        [96, 160, 32, 255],
    ];
    let pixels = (0..5)
        .flat_map(|y| {
            (0..5).flat_map(move |x| {
                let row = usize::from(y >= 2) + usize::from(y >= 4);
                let column = usize::from(x >= 1) + usize::from(x >= 3);
                palette[row * 3 + column]
            })
        })
        .collect::<Vec<_>>();
    ImageHandle::from_rgba8(5, 5, pixels)
        .unwrap()
        .with_scale(2.)
}

#[test]
fn canvas_images_match_pinned_regions_and_nine_slices() {
    const WIDTH: usize = 20;
    const HEIGHT: usize = 16;
    const STRIDE: usize = WIDTH * HEIGHT * 4;
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-image-regions/regions.rgba"
    );
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("Unable to create headless renderer: {error}");
            return;
        }
        Err(error) => panic!("Required headless renderer: {error}"),
    };
    let image = source();
    let area = rect(0., 0., WIDTH as f32, HEIGHT as f32);
    let full = rect(0., 0., 5., 5.);
    let destination = rect(2., 2., 12., 8.);
    let center = rect(1., 2., 2., 2.);
    let baseline = CanvasImagePaint::default();
    let half = CanvasImagePaint {
        opacity: 128. / 255.,
        ..baseline
    };
    let linear = CanvasImagePaint {
        sampling: ImageSampling::Linear,
        ..baseline
    };
    let tint = CanvasImagePaint {
        color_filter: ColorFilter::mode(Color::rgba(0, 255, 0, 255), BlendMode::SrcIn),
        ..half
    };
    let mut report = Vec::new();
    for (case, expected) in pinned.chunks_exact(STRIDE).enumerate() {
        let mut canvas = Canvas::default();
        match case {
            0 => canvas.draw_image(image.clone(), Offset::new(3., 2.), baseline),
            1 => {
                canvas.draw_image_rect(image.clone(), rect(-2., 1., 4., 4.), destination, baseline)
            }
            2 => canvas.draw_image_rect(image.clone(), rect(5., 5., 3., 3.), destination, baseline),
            3 => canvas.draw_image_nine(image.clone(), center, destination, baseline),
            4 => canvas.draw_image_nine(image.clone(), center, rect(2., 2., 2., 2.), baseline),
            5 => canvas.draw_image_nine(
                image.clone(),
                rect(0.6, 1.6, 2.8, 2.),
                destination,
                baseline,
            ),
            6 => {
                canvas.draw_image_nine(image.clone(), rect(-1., 2., 4., 2.), destination, baseline)
            }
            7 => canvas.draw_image_rect(image.clone(), full, destination, half),
            8 => canvas.draw_image(image.clone(), Offset::new(3.25, 2.75), baseline),
            9 => canvas.draw_image_rect(image.clone(), rect(1., 0., 2., 2.), destination, linear),
            10 => canvas.draw_image_nine(image.clone(), center, destination, linear),
            11 => canvas.draw_image_rect(image.clone(), full, rect(2.1, 2.3, 8.6, 5.2), baseline),
            12 => canvas.draw_image_nine(image.clone(), center, destination, tint),
            13 => {
                canvas.draw_image_nine(image.clone(), rect(2., 2., 0., 2.), destination, baseline)
            }
            14 => canvas.draw_image_rect(
                image.clone(),
                full,
                rect(3.25, 2.75, 5., 5.),
                CanvasImagePaint {
                    is_anti_alias: false,
                    ..baseline
                },
            ),
            _ => unreachable!(),
        };
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(canvas.finish(), area);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let captured = renderer
            .capture_layer_image(&tree.record_offset_layer_for_image(root, area, 1.).unwrap())
            .unwrap();
        let differences: Vec<_> = captured
            .rgba8
            .chunks_exact(4)
            .zip(expected.chunks_exact(4))
            .enumerate()
            .filter(|(_, (actual, expected))| actual != expected)
            .collect();
        if !differences.is_empty() {
            report.push(format!(
                "case {case}: {} mismatches; samples {:?}",
                differences.len(),
                &differences[..differences.len().min(6)]
            ));
        }
    }
    assert_eq!(pinned.len(), 15 * STRIDE);
    assert!(report.is_empty(), "{}", report.join("\n"));
}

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
    for (case, expected) in pinned.as_chunks::<STRIDE>().0.iter().enumerate() {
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
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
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

#[test]
fn atlas_matches_pinned_sprite_geometry_and_painter_order() {
    use incular_rendering::{AtlasSprite, RSTransform};
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("Unable to create headless renderer: {error}");
            return;
        }
        Err(error) => panic!("Required headless renderer: {error}"),
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-atlas/atlas.rgba"
    );
    let sprites = [
        AtlasSprite::new(rect(0., 0., 2., 2.), RSTransform::new(2., 0., 2., 2.)),
        AtlasSprite::new(
            rect(2., 2., 3., 3.),
            RSTransform::from_components(
                std::f64::consts::FRAC_PI_2,
                1.,
                Offset::new(1., 0.),
                Offset::new(12., 3.),
            ),
        ),
        AtlasSprite::new(
            rect(3., 0., 2., 3.),
            RSTransform::new(0.75, 0.5, 3.25, 3.25),
        ),
    ];
    let area = rect(0., 0., 20., 16.);
    let texture = source();
    let colors = [
        Color::rgba(128, 255, 0, 128),
        Color::rgba(160, 0, 0, 255),
        Color::rgba(0, 0, 255, 255),
    ];
    let tinted = std::array::from_fn::<_, 3, _>(|i| sprites[i].with_color(colors[i]));
    let transforms = sprites.map(|sprite| {
        let t = sprite.transform();
        [t.scos, t.ssin, t.tx, t.ty]
    });
    let sources = sprites.map(|sprite| {
        let r = sprite.source();
        [
            r.origin.x,
            r.origin.y,
            r.origin.x + r.size.width,
            r.origin.y + r.size.height,
        ]
    });
    let packed_colors =
        colors.map(|rgba| u32::from_be_bytes([rgba.alpha, rgba.red, rgba.green, rgba.blue]));
    assert_eq!(pinned.len(), 11 * 1280);
    for case in 0..11 {
        let mut canvas = Canvas::default();
        let paint = CanvasImagePaint {
            is_anti_alias: case != 1,
            opacity: if (2..=9).contains(&case) && case != 5 {
                128. / 255.
            } else {
                1.
            },
            color_filter: if case == 9 {
                ColorFilter::mode(Color::rgba(255, 0, 0, 255), BlendMode::SrcIn)
            } else {
                None
            },
            ..CanvasImagePaint::default()
        };
        if case == 5 || case == 6 {
            canvas
                .draw_raw_atlas(
                    texture.clone(),
                    transforms.as_flattened(),
                    sources.as_flattened(),
                    (case == 6).then_some(packed_colors.as_slice()),
                    if case == 6 {
                        BlendMode::SrcIn
                    } else {
                        BlendMode::Src
                    },
                    None,
                    paint,
                )
                .unwrap();
        } else {
            let mode = match case {
                3 | 9 => BlendMode::SrcIn,
                7 => BlendMode::Dst,
                8 => BlendMode::Clear,
                10 => BlendMode::Overlay,
                _ => BlendMode::Src,
            };
            canvas.draw_atlas(
                texture.clone(),
                if case >= 3 { &tinted } else { &sprites },
                mode,
                (case == 1).then_some(area),
                paint,
            );
        }
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(canvas.finish(), area);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let frame = renderer
            .capture_layer_image(&tree.record_offset_layer_for_image(root, area, 1.).unwrap())
            .unwrap();
        let expected = &pinned[case * 1280..(case + 1) * 1280];
        let diff = frame
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(10)
            .collect::<Vec<_>>();
        assert!(diff.is_empty(), "case {case}: {diff:?}");
    }
}

#[test]
fn malformed_raw_atlas_input_never_records_a_partial_draw() {
    use incular_rendering::RawAtlasError;
    let mut canvas = Canvas::default();
    let image = source();
    let transforms = [1., 0., 2., 2., 1., 0., 5., 1.];
    let sources = [0., 0., 2., 2., 0., 0., 2., 2.];
    let paint = CanvasImagePaint::default();
    let invalid =
        |canvas: &mut Canvas, transforms: &[f32], sources: &[f32], colors: Option<&[u32]>| {
            canvas.draw_raw_atlas(
                image.clone(),
                transforms,
                sources,
                colors,
                BlendMode::Src,
                None,
                paint,
            )
        };
    assert_eq!(
        invalid(&mut canvas, &transforms[..7], &sources, None),
        Err(RawAtlasError::TransformLength { entries: 7 })
    );
    assert_eq!(
        invalid(&mut canvas, &transforms, &sources[..7], None),
        Err(RawAtlasError::SourceLength { entries: 7 })
    );
    assert_eq!(
        invalid(&mut canvas, &transforms, &sources[..4], None),
        Err(RawAtlasError::SpriteCount {
            transforms: 2,
            sources: 1
        })
    );
    assert_eq!(
        invalid(&mut canvas, &transforms, &sources, Some(&[0xff000000])),
        Err(RawAtlasError::ColorCount {
            sprites: 2,
            colors: 1
        })
    );
    let mut bad_rect = sources;
    bad_rect[6] = -1.;
    assert_eq!(
        invalid(&mut canvas, &transforms, &bad_rect, None),
        Err(RawAtlasError::InvalidSource { sprite: 1 })
    );
    let mut bad_transform = transforms;
    bad_transform[6] = f32::NAN;
    assert_eq!(
        invalid(&mut canvas, &bad_transform, &sources, None),
        Err(RawAtlasError::InvalidTransform { sprite: 1 })
    );
    assert_eq!(invalid(&mut canvas, &[], &[], None), Ok(()));
    assert!(canvas.finish().is_empty());
}

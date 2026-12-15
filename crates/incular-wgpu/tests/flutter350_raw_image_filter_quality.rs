//! Pinned Flutter's raw image filtering on actual WGPU output.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_rendering::{DisplayList, FilterQuality, LayerTree, PaintCommand};
use incular_wgpu::WgpuRenderer;

fn row(renderer: &mut WgpuRenderer, quality: FilterQuality, image: &ImageHandle) -> Vec<[u8; 4]> {
    let source = Rect::from_origin_size(Offset::ZERO, Size::new(4., 1.));
    let destination = Rect::from_origin_size(Offset::ZERO, Size::new(12., 3.));
    let mut list = DisplayList::new();
    list.push(PaintCommand::Image {
        image: image.clone(),
        source,
        destination,
        sampling: quality.sampling(),
        is_anti_alias: false,
        opacity: 1.,
    });
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, destination);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, destination, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    frame.rgba8[48..96].as_chunks::<4>().0.to_vec()
}

#[test]
fn raw_cubic_and_linear_magnification_follow_the_pinned_flutter_values() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for raw image readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let pixels = [0, 64, 240, 255]
        .into_iter()
        .flat_map(|red| [red, 0, 0, 255])
        .collect::<Vec<_>>();
    let image = ImageHandle::from_rgba8(4, 1, pixels).unwrap();
    let mut calculated = Vec::new();
    for (quality, expected) in [
        (
            FilterQuality::Low,
            [0, 0, 21, 43, 64, 123, 181, 240, 245, 250, 255, 255],
        ),
        (
            FilterQuality::High,
            [0, 4, 17, 38, 70, 123, 184, 231, 251, 254, 254, 255],
        ),
    ] {
        let row = row(&mut renderer, quality, &image);
        assert!(row.iter().all(|pixel| pixel[1..] == [0, 0, 255]));
        let red: Vec<u8> = row.iter().map(|pixel| pixel[0]).collect();
        if quality == FilterQuality::High {
            assert_eq!(red, expected, "{quality:?}");
        } else {
            // Native linear-sampler subtexel rounding can differ by one byte.
            assert!(
                red.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
                "{red:?}"
            );
        }
        calculated.push(red);
    }
    assert_ne!(
        calculated[0], calculated[1],
        "cubic cannot use the linear path"
    );
}

#[test]
fn cubic_weights_cannot_reveal_color_from_fully_transparent_texels() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for raw transparency readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let a = ImageHandle::from_rgba8(
        4,
        1,
        vec![0, 255, 0, 255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 255, 0, 255],
    )
    .unwrap();
    let b = ImageHandle::from_rgba8(
        4,
        1,
        vec![0, 255, 0, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 255],
    )
    .unwrap();
    let left = row(&mut renderer, FilterQuality::High, &a);
    let right = row(&mut renderer, FilterQuality::High, &b);
    assert_eq!(left, right);
    assert!(left.iter().any(|pixel| pixel[3] > 0 && pixel[3] < 255));
}

fn minified(
    renderer: &mut WgpuRenderer,
    image: &ImageHandle,
    source_size: Size,
    output_size: Size,
    quality: FilterQuality,
    through_transform: bool,
) -> Vec<[u8; 4]> {
    let scene = minification_scene(image, source_size, output_size, quality, through_transform);
    renderer
        .capture_layer_image(&scene)
        .unwrap()
        .rgba8
        .as_chunks::<4>()
        .0
        .to_vec()
}

fn minification_scene(
    image: &ImageHandle,
    source_size: Size,
    output_size: Size,
    quality: FilterQuality,
    through_transform: bool,
) -> incular_rendering::LayerImageScene {
    let source = Rect::from_origin_size(Offset::ZERO, source_size);
    let output = Rect::from_origin_size(Offset::ZERO, output_size);
    let destination = if through_transform { source } else { output };
    let mut list = DisplayList::new();
    list.push(PaintCommand::Image {
        image: image.clone(),
        source,
        destination,
        sampling: quality.sampling(),
        is_anti_alias: false,
        opacity: 1.,
    });
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, destination);
    if through_transform {
        let transform =
            tree.create_transform(Transform::scale(output_size.width / source_size.width));
        tree.set_children(transform, vec![picture]);
        tree.set_children(root, vec![transform]);
    } else {
        tree.set_children(root, vec![picture]);
    }
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, output, 1.)
        .unwrap()
}

fn medium_renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for mipmapped image readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

#[test]
fn medium_minification_matches_flutter_across_octave_boundaries() {
    let Some(mut renderer) = medium_renderer() else {
        return;
    };
    let image = ImageHandle::from_rgba8(
        8,
        1,
        [0, 255, 255, 255, 0, 0, 0, 255u8]
            .into_iter()
            .flat_map(|r| [r, 0, 0, 255])
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let source = Size::new(8., 1.);
    for (quality, width, expected) in [
        (FilterQuality::Low, 2., &[255, 0][..]),
        (FilterQuality::Medium, 2., &[191, 63][..]),
        (FilterQuality::Medium, 3., &[154, 128, 100][..]),
    ] {
        let actual = minified(
            &mut renderer,
            &image,
            source,
            Size::new(width, 1.),
            quality,
            false,
        );
        let expected: Vec<_> = expected.iter().map(|&r| [r, 0, 0, 255]).collect();
        assert_eq!(actual, expected, "{quality:?} at width {width}");
    }
}

#[test]
fn medium_minification_observes_parent_scale_and_reuses_the_retained_chain() {
    let Some(mut renderer) = medium_renderer() else {
        return;
    };
    let image = ImageHandle::from_rgba8(
        32,
        32,
        (0..32 * 32)
            .flat_map(|i| {
                let value = if i % 4 == 0 { 255 } else { 0 };
                [value, value, value, 255]
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let source = Size::new(32., 32.);
    let output = Size::new(8., 8.);
    for transform in [false, true] {
        assert_eq!(
            minified(
                &mut renderer,
                &image,
                source,
                output,
                FilterQuality::Low,
                transform
            ),
            [[0, 0, 0, 255]; 64],
        );
    }
    assert!(
        renderer
            .shared_context()
            .shared_memory_usage()
            .iter()
            .all(|e| e.name != "Shared image mipmaps")
    );
    for transform in [false, true] {
        assert_eq!(
            minified(
                &mut renderer,
                &image,
                source,
                output,
                FilterQuality::Medium,
                transform
            ),
            [[63, 63, 63, 255]; 64],
        );
        let entry = renderer
            .shared_context()
            .shared_memory_usage()
            .into_iter()
            .find(|e| e.name == "Shared image mipmaps")
            .unwrap();
        assert_eq!(entry.count, 1);
        assert_eq!(
            entry.bytes,
            (32 * 32 + 16 * 16 + 8 * 8 + 4 * 4 + 2 * 2 + 1) * 4
        );
    }
}

#[test]
fn sibling_views_share_submitted_mips_and_regenerate_after_source_eviction() {
    let Some(mut first) = medium_renderer() else {
        return;
    };
    let context = first.shared_context();
    let mut second =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(context.clone())).unwrap();
    let image = ImageHandle::from_rgba8(
        32,
        32,
        (0..1024)
            .flat_map(|i| [i as u8, (i / 3) as u8, 225, (i / 2) as u8])
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let scene = minification_scene(
        &image,
        Size::new(32., 32.),
        Size::new(8., 8.),
        FilterQuality::Medium,
        true,
    );
    let capture = |gpu: &mut WgpuRenderer| gpu.capture_layer_image(&scene).unwrap().rgba8;
    let pending = first.submit_layer_image(&scene).unwrap();
    let identity = context.image_resource_identity(image.id()).unwrap();
    assert_eq!(first.counters().image_mip_chains_built, 1);
    // Submit the sibling read before waiting for the producer's owned
    // capture. Only shared queue ordering can make the chain observable.
    let actual = capture(&mut second);
    let before = pending.read_rgba8().unwrap().rgba8;
    assert!(before.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    assert_eq!(actual, before);
    assert_eq!(second.counters().image_mip_chains_built, 0);
    assert_eq!(second.counters().shared_image_mip_hits, 1);
    let shared = context.shared_memory_usage();
    let mip = shared
        .iter()
        .find(|e| e.name == "Shared image mipmaps")
        .unwrap();
    assert_eq!((mip.count, mip.bytes), (1, 5460));
    assert_eq!(context.cache_usage().shared_bytes[0], 4096 + 5460);
    for local in [&first, &second] {
        assert!(
            local
                .memory_usage()
                .iter()
                .all(|e| e.name != "Retained image mipmaps")
        );
    }

    assert!(context.trim_memory_pressure([&mut first, &mut second]));
    assert!(context.shared_memory_usage().is_empty());
    assert_eq!(capture(&mut second), before);
    assert_ne!(
        context.image_resource_identity(image.id()).unwrap(),
        identity
    );
    assert_eq!(second.counters().image_mip_chains_built, 1);
    assert_eq!(capture(&mut first), before);
    assert_eq!(first.counters().image_mip_chains_built, 1);
    assert_eq!(first.counters().shared_image_mip_hits, 1);
}

#[test]
fn mip_chain_that_exceeds_spare_device_grant_remains_local() {
    let Some(mut gpu) = medium_renderer() else {
        return;
    };
    let context = gpu.shared_context();
    assert!(context.set_cache_budget(16 * 1024, [&mut gpu]));
    let image = ImageHandle::from_rgba8(32, 32, [23, 61, 231, 155].repeat(1024)).unwrap();
    let shared_grant = context.cache_usage().grants[0];
    assert!(
        (4096..4096 + 5460).contains(&shared_grant),
        "{shared_grant}"
    );
    let pixels = minified(
        &mut gpu,
        &image,
        Size::new(32., 32.),
        Size::new(8., 8.),
        FilterQuality::Medium,
        false,
    );
    assert!(pixels.iter().all(|p| *p == pixels[0]));
    assert_eq!(pixels[0][3], 155);
    assert_eq!(gpu.counters().image_mip_chains_built, 1);
    assert_eq!(context.cache_usage().shared_bytes[0], 4096);
    assert!(
        context
            .shared_memory_usage()
            .iter()
            .all(|e| e.name != "Shared image mipmaps")
    );
    let local = gpu.memory_usage();
    let chain = local
        .iter()
        .find(|e| e.name == "Retained image mipmaps")
        .unwrap();
    assert_eq!((chain.count, chain.bytes), (1, 5460));
}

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
    frame.rgba8[48..96]
        .chunks_exact(4)
        .map(|pixel| pixel.try_into().unwrap())
        .collect()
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

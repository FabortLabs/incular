#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_image::ImageHandle;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, BoxDecoration, BoxFit, Container, DecorationImage, ImageRepeat, Padding,
    RepaintBoundary, Widget, Wrap, internal::WidgetTree,
};

fn repeated(rgba: [u8; 4]) -> DecorationImage {
    let mut image = DecorationImage::new(ImageHandle::from_rgba8(1, 1, rgba.to_vec()).unwrap());
    image.repeat = ImageRepeat::Repeat;
    image
}

fn lerp(a: &DecorationImage, b: &DecorationImage, t: f32) -> DecorationImage {
    DecorationImage::lerp_optional(Some(a), Some(b), t).unwrap()
}

#[test]
fn repeated_red_green_and_nested_green_crossfades_match_flutter_pixels() {
    let green = repeated([0, 255, 0, 255]);
    let red = repeated([255, 0, 0, 255]);
    let mut images = vec![green.clone()];
    for t in [0., 0.1, 0.2, 0.5, 0.8, 0.9, 1.] {
        images.push(lerp(&green, &red, t));
    }
    images.push(red);
    for (reverse_first, reverse_second) in
        [(false, false), (true, false), (false, true), (true, true)]
    {
        for step in 0..8 {
            let t = step as f32 / 8.;
            let first = lerp(
                &green.clone(),
                &green.clone(),
                if reverse_first { 1. - t } else { t },
            );
            let second = lerp(
                &green.clone(),
                &green.clone(),
                if reverse_second { 1. - t } else { t },
            );
            images.push(lerp(&first, &second, t));
        }
    }
    assert_eq!(images.len(), 41);
    let root = image_wrap(images);
    check_rgba(
        root.into(),
        (792, 48),
        1.,
        false,
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decoration-image-lerp-0.rgba.zlib"
        ),
    );
}

fn image_wrap(images: Vec<DecorationImage>) -> Wrap {
    Wrap::new(images.into_iter().map(|image| {
        Padding::all(
            2.,
            Container::new()
                .width(20.)
                .height(20.)
                .decoration(BoxDecoration::new().image(image)),
        )
    }))
    .text_direction(TextDirection::Ltr)
}

fn check_rgba(
    root: Widget,
    (width, height): (usize, usize),
    scale: f64,
    interpolated_color: bool,
    packed: &[u8],
) {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for decoration image readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(RepaintBoundary::new(root).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(
        (width as f64 / scale) as f32,
        (height as f64 / scale) as f32,
    )))
    .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, scale)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!(
        (frame.width as usize, frame.height as usize),
        (width, height)
    );

    let expected = miniz_oxide::inflate::decompress_to_vec_zlib(packed).unwrap();
    assert_eq!(expected.len(), frame.rgba8.len());
    let mut count = 0;
    let mut examples = Vec::new();
    let mut errors_by_cell = [0usize; 42];
    let mut max_by_cell = [[0u8; 4]; 42];
    let cell_width = (24. * scale) as usize;
    for (index, (wanted, actual)) in expected
        .as_chunks::<4>()
        .0
        .iter()
        .zip(frame.rgba8.as_chunks::<4>().0.iter())
        .enumerate()
    {
        let (x, y) = (index % width, index / width);
        let cell = (y / cell_width) * (width / cell_width) + x / cell_width;
        let padding = (2. * scale) as usize;
        let inside_picture = (padding..cell_width - padding).contains(&(x % cell_width))
            && (padding..cell_width - padding).contains(&(y % cell_width));
        // The first 14 mixed cells filter and composite varying source
        // colors at subpixel positions. Skia and wgpu round the blending
        // stages differently (up to 2 bytes at 1x and 3 at 3x). This
        // does not relax the nine-slice seams, alpha, or padding.
        let rgb_tolerance = if interpolated_color && cell < 14 && inside_picture {
            if scale > 1. { 3 } else { 2 }
        } else {
            1
        };
        if actual[..3]
            .iter()
            .zip(&wanted[..3])
            .any(|(&a, &b)| a.abs_diff(b) > rgb_tolerance)
            || actual[3].abs_diff(wanted[3]) > 1
        {
            count += 1;
            if let Some(errors) = errors_by_cell.get_mut(cell) {
                *errors += 1;
                for channel in 0..4 {
                    max_by_cell[cell][channel] =
                        max_by_cell[cell][channel].max(actual[channel].abs_diff(wanted[channel]));
                }
            }
            if examples.len() < 12 {
                examples.push((x, y, wanted, actual));
            }
        }
    }
    assert_eq!(
        count, 0,
        "errors by cell: {errors_by_cell:?}; maximum by channel and cell: {max_by_cell:?}; examples: {examples:?}"
    );
}

fn quadrant_bitmap(quadrants: [[u8; 3]; 4]) -> DecorationImage {
    let mut raw = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            raw.extend_from_slice(&quadrants[(y / 2) * 2 + x / 2]);
            raw.push(255);
        }
    }
    DecorationImage::new(ImageHandle::from_rgba8(4, 4, raw).unwrap())
}

fn mixed_image_cells() -> Vec<DecorationImage> {
    let wrgb = quadrant_bitmap([[255, 255, 255], [255, 0, 0], [0, 255, 0], [0, 0, 255]]);
    let cmyk = quadrant_bitmap([[0, 255, 255], [255, 0, 255], [255, 255, 0], [0, 0, 0]]);
    let mut a = wrgb.clone();
    let mut b = cmyk.clone();
    a.fit = Some(BoxFit::Contain);
    b.fit = Some(BoxFit::Contain);
    let mut images: Vec<_> = [0., 0.1, 0.2, 0.5, 0.8, 0.9, 1.]
        .map(|t| lerp(&a, &b, t))
        .to_vec();
    a.fit = Some(BoxFit::Cover);
    b.fit = None;
    b.repeat = ImageRepeat::Repeat;
    images.push(lerp(&a, &b, 0.5));
    a.fit = None;
    a.repeat = ImageRepeat::Repeat;
    b.repeat = ImageRepeat::RepeatY;
    images.push(lerp(&a, &b, 0.5));
    a.repeat = ImageRepeat::RepeatX;
    b.repeat = ImageRepeat::Repeat;
    images.push(lerp(&a, &b, 0.5));

    a.repeat = ImageRepeat::Repeat;
    a.opacity = 0.2;
    b.opacity = 0.2;
    images.extend([0.25, 0.5, 0.75].map(|t| lerp(&a, &b, t)));

    a.opacity = 1.;
    b.opacity = 1.;
    a.scale = 0.5;
    b.scale = 0.25;
    a.repeat = ImageRepeat::RepeatX;
    b.repeat = ImageRepeat::RepeatY;
    images.push(lerp(&a, &b, 0.5));

    let mut slice_lower_right = cmyk.clone();
    let mut slice_upper_left = cmyk;
    slice_lower_right.center_slice = Some(Rect::from_origin_size(
        Offset::new(2., 2.),
        Size::new(1., 1.),
    ));
    slice_upper_left.center_slice = Some(Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.)));
    images.extend(
        [0., 0.25, 0.5, 0.75, 1.].map(|t| lerp(&slice_lower_right, &slice_lower_right.clone(), t)),
    );
    images
        .extend([0., 0.25, 0.5, 0.75, 1.].map(|t| lerp(&slice_upper_left, &slice_lower_right, t)));
    assert_eq!(images.len(), 24);
    images
}

#[test]
fn image_crossfades_keep_each_endpoint_fit_repetition_opacity_scale_and_nine_slice() {
    check_rgba(
        image_wrap(mixed_image_cells()).into(),
        (576, 24),
        1.,
        true,
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decoration-image-lerp-1.rgba.zlib"
        ),
    );
}

#[test]
fn the_same_image_crossfades_preserve_the_opaque_pink_background_at_three_times_scale() {
    check_rgba(
        Container::new()
            .color(Color::from_argb32(0xffe91e63))
            .child(Align::new(
                Alignment::TOP_LEFT,
                image_wrap(mixed_image_cells()),
            ))
            .into(),
        (2400, 1800),
        3.,
        true,
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decoration-image-lerp-2.rgba.zlib"
        ),
    );
}

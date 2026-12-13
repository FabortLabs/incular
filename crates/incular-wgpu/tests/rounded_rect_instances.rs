//! Rounded rectangles upload a compact instance: the colour as four bytes,
//! a two-lane translation and no unused second colour, and solid fills leave
//! out the gradient lanes too. The colour is read back as `byte / 255`,
//! exactly the value the renderer derived before, so fills, borders,
//! gradients and rounded clips keep their pixels.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    Border, Brush, ClipCoverage, CornerRadii, DisplayList, GradientStops, LinearGradient,
    PaintCommand, RRect, RadialGradient, SweepGradient,
};
use incular_wgpu::{FrameOutcome, WgpuRenderer};

const SIDE: u32 = 256;
const CELL: f32 = 32.;

fn renderer(name: &str) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(SIDE, SIDE));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for {name}: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn render(gpu: &mut WgpuRenderer, list: &DisplayList, scale: f64) -> Vec<u8> {
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, scale).unwrap(),
        FrameOutcome::Presented(_)
    ));
    gpu.take_capture()
        .expect("requested capture")
        .unwrap()
        .rgba8
}

fn radii(top_left: f32, top_right: f32, bottom_right: f32, bottom_left: f32) -> CornerRadii {
    CornerRadii {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    }
}

/// Cell `index` of an 8-column grid, inset and nudged off the pixel grid.
fn cell(index: usize) -> Rect {
    let (column, row) = ((index % 8) as f32, (index / 8) as f32);
    Rect::from_origin_size(
        Offset::new(column * CELL + 3.3, row * CELL + 2.6),
        Size::new(CELL - 6.5, CELL - 5.2),
    )
}

/// Every way the renderer draws a rounded rectangle: solid and translucent
/// fills with uniform, mixed and zero radii (the square-rect shader), thin
/// and thick borders, each gradient kind, rounded clips, and all of them
/// again under a rotation.
fn scene() -> DisplayList {
    let stops = || {
        GradientStops::even(&[
            Color::rgba(250, 40, 90, 255),
            Color::rgba(20, 180, 240, 200),
            Color::rgba(240, 220, 30, 255),
        ])
    };
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(SIDE as f32, SIDE as f32)),
        color: Color::rgba(245, 243, 238, 255),
    });
    let mut index = 0;
    let mut next = || {
        index += 1;
        cell(index - 1)
    };
    for pass in 0..2 {
        if pass == 1 {
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(0., 128.)),
            });
            list.push(PaintCommand::PushTransform {
                transform: Transform::rotation(0.07),
            });
        }
        for (shape, color) in [
            (radii(6., 6., 6., 6.), Color::rgba(30, 90, 200, 255)),
            (radii(2., 9., 0., 12.5), Color::rgba(200, 60, 40, 255)),
            (radii(0., 0., 0., 0.), Color::rgba(40, 160, 80, 255)),
            (radii(13., 13., 13., 13.), Color::rgba(90, 30, 120, 137)),
            (radii(0., 0., 0., 0.), Color::rgba(255, 128, 1, 77)),
            (radii(4.5, 0., 4.5, 0.), Color::rgba(3, 7, 11, 255)),
        ] {
            let rect = next();
            list.push(PaintCommand::RRect {
                rrect: RRect::new(rect, shape),
                brush: Brush::Solid(color),
            });
        }
        for (width, shape) in [
            (1.5, radii(6., 6., 6., 6.)),
            (3.25, radii(10., 2., 10., 2.)),
            (2., radii(0., 0., 0., 0.)),
            (0.6, radii(5., 5., 5., 5.)),
        ] {
            let rect = next();
            list.push(PaintCommand::Border {
                rrect: RRect::new(rect, shape),
                border: Border::new(width, Color::rgba(60, 60, 200, 230)),
            });
        }
        for brush in [
            Brush::LinearGradient(LinearGradient::new(
                Offset::ZERO,
                Offset::new(CELL, CELL),
                stops(),
            )),
            Brush::RadialGradient(RadialGradient::new(Offset::new(12., 12.), 14., stops())),
            Brush::SweepGradient(SweepGradient::new(Offset::new(13., 11.), 0.4, stops())),
        ] {
            let rect = next();
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(rect.origin),
            });
            list.push(PaintCommand::RRect {
                rrect: RRect::new(
                    Rect::from_origin_size(Offset::ZERO, rect.size),
                    radii(7., 3., 7., 3.),
                ),
                brush,
            });
            list.push(PaintCommand::PopTransform);
        }
        for coverage in [ClipCoverage::AntiAlias, ClipCoverage::HardEdge] {
            let rect = next();
            list.push(PaintCommand::PushClipRRect {
                rrect: RRect::new(rect, radii(9., 9., 4., 4.)),
                coverage,
                isolation: None,
            });
            list.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(
                    Offset::new(rect.origin.x - 4., rect.origin.y - 4.),
                    Size::new(rect.size.width + 8., rect.size.height + 8.),
                ),
                color: Color::rgba(180, 30, 150, 255),
            });
            list.push(PaintCommand::PopClip);
        }
        if pass == 1 {
            list.push(PaintCommand::PopTransform);
            list.push(PaintCommand::PopTransform);
        }
    }
    list
}

/// `count` rounded rectangles in one batch, none overlapping, filled with
/// `brush(index)`.
fn rounded_rects(count: usize, brush: impl Fn(usize) -> Brush) -> DisplayList {
    let mut list = DisplayList::new();
    for index in 0..count {
        let (column, row) = ((index % 16) as f32, (index / 16) as f32);
        list.push(PaintCommand::RRect {
            rrect: RRect::new(
                Rect::from_origin_size(
                    Offset::new(column * 16. + 1., row * 16. + 1.),
                    Size::new(13., 13.),
                ),
                CornerRadii::uniform(4.),
            ),
            brush: brush(index),
        });
    }
    list
}

/// Buffer bytes one frame of `list` uploads on a fresh renderer.
fn upload_bytes(list: &DisplayList) -> Option<u64> {
    let mut gpu = renderer("rounded rect uploads")?;
    let before = gpu.counters().buffer_upload_bytes;
    render(&mut gpu, list, 1.);
    Some(gpu.counters().buffer_upload_bytes - before)
}

/// Bytes each extra rounded rectangle filled by `brush` adds to the upload.
fn bytes_per_rrect(brush: impl Fn(usize) -> Brush + Copy) -> Option<u64> {
    let fewer = upload_bytes(&rounded_rects(64, brush))?;
    let more = upload_bytes(&rounded_rects(128, brush))?;
    assert_eq!((more - fewer) % 64, 0, "{fewer} and {more} bytes");
    Some((more - fewer) / 64)
}

#[test]
fn a_solid_rounded_rect_uploads_no_gradient_lanes() {
    let solid = |index: usize| Brush::Solid(Color::rgba(20, 40, (index % 256) as u8, 255));
    if let Some(bytes) = bytes_per_rrect(solid) {
        assert_eq!(bytes, 96, "bytes per solid rounded rect instance");
    }
}

#[test]
fn a_gradient_rounded_rect_uploads_its_compact_instance() {
    let gradient = |_| {
        Brush::LinearGradient(LinearGradient::new(
            Offset::ZERO,
            Offset::new(16., 16.),
            GradientStops::even(&[
                Color::rgba(250, 40, 90, 255),
                Color::rgba(20, 180, 240, 255),
            ]),
        ))
    };
    if let Some(bytes) = bytes_per_rrect(gradient) {
        assert_eq!(bytes, 128, "bytes per gradient rounded rect instance");
    }
}

#[test]
fn rounded_rect_fills_keep_their_exact_colors() {
    let Some(mut gpu) = renderer("rounded rect colors") else {
        return;
    };
    let pixels = render(&mut gpu, &scene(), 1.);
    for (index, [red, green, blue]) in [
        (0, [30, 90, 200]),
        (1, [200, 60, 40]),
        (2, [40, 160, 80]),
        (5, [3, 7, 11]),
    ] {
        let rect = cell(index);
        let (x, y) = (
            rect.origin.x + rect.size.width / 2.,
            rect.origin.y + rect.size.height / 2.,
        );
        let at = (y as usize * SIDE as usize + x as usize) * 4;
        assert_eq!(
            pixels[at..at + 4],
            [red, green, blue, 255],
            "center of cell {index}"
        );
    }
}

#[test]
fn sparse_recolors_write_one_aligned_span_and_keep_the_other_pixels() {
    let Some(mut gpu) = renderer("sparse recolors") else {
        return;
    };
    let Some(mut reference) = renderer("full uploads") else {
        return;
    };
    // 96-byte solid instances, one packed RGBA word at byte 72. Start
    // with a fresh buffer, then alternate staged patches and full writes.
    let mut check = |count, changes: &[usize], bytes| {
        let list = rounded_rects(count, |index| {
            let red = if changes.contains(&index) { 200 } else { 40 };
            Brush::Solid(Color::rgba(red, 20, 120, 255))
        });
        let before = gpu.counters();
        let pixels = render(&mut gpu, &list, 1.);
        let after = gpu.counters();
        assert_eq!(
            after.buffer_upload_bytes - before.buffer_upload_bytes,
            bytes,
            "count {count}, changes {changes:?}"
        );
        assert_eq!(
            after.buffer_uploads - before.buffer_uploads,
            u64::from(bytes != 0)
        );
        // Force changes at both ends of the control stream before each
        // capture so no inner patch can affect the reference pixels.
        let control = rounded_rects(count, |_| Brush::Solid(Color::rgba(0, 0, 0, 255)));
        render(&mut reference, &control, 1.);
        let expected = render(&mut reference, &list, 1.);
        assert!(pixels == expected, "count {count}, changes {changes:?}");
    };
    check(128, &[], 128 * 96);
    check(128, &[64], 4);
    check(128, &[64], 0);
    check(128, &[5, 64, 125], 120 * 96 + 4);
    check(64, &[5], 0); // Unchanged shorter prefix keeps the known tail.
    check(128, &[5, 64, 125], 0);
    check(64, &[], 4); // A short patch leaves colors 64 and 125 in the tail.
    check(128, &[], 61 * 96 + 4); // Restore just the span between them.
    check(256, &[], 256 * 96); // Growth replaces the GPU buffer.
    check(256, &[255], 4);
    check(256, &[0, 255], 4);
}

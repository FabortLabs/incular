//! Real shader coverage for affine, solid rectangles, including their corners.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_wgpu::WgpuRenderer;

type Point = [f64; 2];

fn intersection(mut polygon: Vec<Point>, x: u32, y: u32) -> f64 {
    for (axis, boundary, sign) in [
        (0, f64::from(x), 1.),
        (0, f64::from(x + 1), -1.),
        (1, f64::from(y), 1.),
        (1, f64::from(y + 1), -1.),
    ] {
        let Some(&last) = polygon.last() else {
            return 0.;
        };
        let mut next = Vec::new();
        let mut previous = last;
        for point in polygon {
            let previous_inside = (previous[axis] - boundary) * sign >= 0.;
            let inside = (point[axis] - boundary) * sign >= 0.;
            if inside != previous_inside {
                let t = (boundary - previous[axis]) / (point[axis] - previous[axis]);
                next.push(std::array::from_fn(|i| {
                    previous[i] + t * (point[i] - previous[i])
                }));
            }
            if inside {
                next.push(point);
            }
            previous = point;
        }
        polygon = next;
    }
    polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        .abs()
        * 0.5
}

#[test]
fn affine_solid_rectangles_integrate_the_complete_device_pixel() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for affine rectangle coverage: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let size = Size::new(56., 56.);
    let frame = Rect::from_origin_size(Offset::ZERO, size);
    let bounds = Rect::from_origin_size(Offset::new(0.25, 0.5), Size::new(20.25, 13.75));
    let rotation = Transform::translation(Offset::new(25.25, 8.5)).then(Transform::rotation(0.73));

    let capture = |renderer: &mut WgpuRenderer, transform, rect, hard_clip, dpr| {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushTransform { transform });
        if let Some(rect) = hard_clip {
            list.push(PaintCommand::PushClip { rect });
        }
        list.push(PaintCommand::Rect {
            rect,
            color: Color::rgba(255, 0, 0, 255),
        });
        if hard_clip.is_some() {
            list.push(PaintCommand::PopClip);
        }
        list.push(PaintCommand::PopTransform);
        let picture = tree.create_picture(list, frame);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, frame, dpr)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap()
    };

    for (name, transform) in [
        ("rotation", rotation),
        (
            "skew and reflection",
            Transform::from_coefficients([-0.6, 0.31, 0.32, 1.0, 33.25, 11.5]),
        ),
        (
            "downscaled fringe",
            Transform::from_coefficients([0.17, 0.08, 0.03, 0.13, 7.1, 12.17]),
        ),
    ] {
        let points = [(0.25, 0.5), (20.5, 0.5), (20.5, 14.25), (0.25, 14.25)];
        let [a, b, c, d, e, f] = transform.coefficients();
        let polygon = points.map(|(x, y)| [a * x + c * y + e, b * x + d * y + f]);

        let readback = capture(&mut renderer, transform, bounds, None, 1.);
        let mut partial_pixels = 0;
        for y in 0..56 {
            for x in 0..56 {
                let area = intersection(polygon.to_vec(), x, y);
                let expected = (255. * area).round() as u8;
                partial_pixels += usize::from((1..255).contains(&expected));
                let alpha = readback.rgba8[(4 * (y * 56 + x) + 3) as usize];
                assert!(
                    alpha.abs_diff(expected) <= 1,
                    "{name} ({x}, {y}): got {alpha}, ideal {expected}"
                );
            }
        }
        assert!(
            partial_pixels >= 5,
            "proof must include the edge, not only solid pixels"
        );
    }
    // A hard affine clip admits or rejects the pixel center, but the
    // surviving fill still covers exactly its fraction of that pixel.
    let clip = Rect::from_origin_size(Offset::new(4.125, 2.25), Size::new(17.5, 8.5));
    let [a, b, c, d, e, f] = rotation.coefficients();
    let determinant = a * d - b * c;
    for dpr in [1., 2.] {
        let masked = capture(&mut renderer, rotation, bounds, Some(clip), dpr);
        let side = (56. * dpr) as u32;
        assert_eq!((masked.width, masked.height), (side, side));
        let polygon = [(0.25, 0.5), (20.5, 0.5), (20.5, 14.25), (0.25, 14.25)]
            .map(|(x, y)| [(a * x + c * y + e) * dpr, (b * x + d * y + f) * dpr]);
        let mut admitted_edge = 0;
        let mut rejected_nonzero = 0;
        for y in 0..side {
            for x in 0..side {
                let px = (f64::from(x) + 0.5) / dpr - e;
                let py = (f64::from(y) + 0.5) / dpr - f;
                let local_x = (d * px - c * py) / determinant;
                let local_y = (a * py - b * px) / determinant;
                let admitted =
                    (4.125..21.625).contains(&local_x) && (2.25..10.75).contains(&local_y);
                let coverage = (255. * intersection(polygon.to_vec(), x, y)).round() as u8;
                let expected = if admitted { coverage } else { 0 };
                admitted_edge += usize::from(admitted && (1..255).contains(&coverage));
                rejected_nonzero += usize::from(!admitted && coverage != 0);
                let alpha = masked.rgba8[(4 * (y * side + x) + 3) as usize];
                assert!(
                    alpha.abs_diff(expected) <= 1,
                    "{dpr}x affine stencil at ({x}, {y}): got {alpha}, expected {expected}"
                );
            }
        }
        assert!(
            admitted_edge >= 5,
            "the clip must admit fractional fill edges"
        );
        assert!(
            rejected_nonzero >= 60,
            "the clip must still reject outside pixels"
        );
    }

    for size in [Size::new(0., 20.), Size::new(20., 0.)] {
        let empty = Rect::from_origin_size(bounds.origin, size);
        let readback = capture(&mut renderer, rotation, empty, None, 1.);
        assert!(readback.rgba8.iter().all(|value| *value == 0));
    }
}

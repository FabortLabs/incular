//! Read back the real soft-mask shader under an affine and fractional DPR.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{ClipCoverage, DisplayList, FillRule, LayerTree, PaintCommand, Path};
use incular_wgpu::WgpuRenderer;

const RADII: [[f32; 2]; 4] = [[13., 9.], [8., 11.], [16., 12.], [11., 7.]];

fn inside(x: f64, y: f64) -> bool {
    let (x, y) = (x - 1.25, y - 2.5);
    let (right, bottom) = (39. - x, 27. - y);
    if x.min(y).min(right).min(bottom) < 0. {
        return false;
    }
    [[x, y], [right, y], [right, bottom], [x, bottom]]
        .into_iter()
        .zip(RADII)
        .all(|([x, y], [rx, ry])| {
            let dx = (1. - x / f64::from(rx)).max(0.);
            let dy = (1. - y / f64::from(ry)).max(0.);
            x >= f64::from(rx) || y >= f64::from(ry) || dx * dx + dy * dy <= 1.
        })
}

#[test]
fn clockwise_radii_fit_together_and_compose_with_path_placement() {
    let rect = Rect::from_origin_size(Offset::new(1.25, 2.5), Size::new(40., 30.));
    let path = Path::elliptical_rounded_rect(rect, [[30., 10.], [20., 15.], [5., 8.], [10., 4.]]);
    let shape = path.elliptical_rrect_clip().unwrap();
    assert_eq!(shape.rect, rect);
    assert_eq!(shape.radii, [[24., 8.], [16., 12.], [4., 6.4], [8., 3.2]]);
    assert_eq!(shape.transform, Transform::IDENTITY);

    let translation = Transform::translation(Offset::new(7.25, -3.));
    let skew_and_reflection = Transform::from_coefficients([-1., 0.25, 0.125, 1., 0., 0.]);
    let moved = path
        .transformed(translation)
        .transformed(skew_and_reflection);
    let shape = moved.elliptical_rrect_clip().unwrap();
    assert_eq!(shape.transform, skew_and_reflection.then(translation));
    assert_eq!(shape.radii, path.elliptical_rrect_clip().unwrap().radii);
    assert!(
        Path::rect_excluding(rect, &path)
            .elliptical_rrect_clip()
            .is_none()
    );
    assert!(Path::default().elliptical_rrect_clip().is_none());
}

#[test]
fn elliptical_clip_readback_preserves_the_affine_corners_and_real_aa_fringe() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for elliptical clip coverage: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = Rect::from_origin_size(Offset::new(1.25, 2.5), Size::new(39., 27.));
    let path = Path::elliptical_rounded_rect(rect, RADII);
    let outer = Transform::translation(Offset::new(60.125, 12.375));
    let inner = Transform::from_coefficients([-1., 0.19, 0.25, 1.05, 0., 0.]);
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(80., 60.));
    let capture = |gpu: &mut WgpuRenderer, coverage, baked| {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushTransform {
            transform: if baked { outer } else { outer.then(inner) },
        });
        list.push(PaintCommand::PushClipPath {
            path: Arc::new(if baked {
                path.transformed(inner)
            } else {
                path.clone()
            }),
            fill_rule: FillRule::NonZero,
            coverage,
            isolation: None,
        });
        for command in [
            PaintCommand::PopTransform,
            PaintCommand::Rect {
                rect: frame,
                color: Color::rgba(255, 0, 0, 255),
            },
            PaintCommand::PopClip,
            // An outside sibling must not inherit the retired mask.
            PaintCommand::Rect {
                rect: Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.)),
                color: Color::rgba(0, 255, 0, 255),
            },
        ] {
            list.push(command);
        }
        let picture = tree.create_picture(list, frame);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree
            .record_offset_layer_for_image(root, frame, 1.25)
            .unwrap();
        gpu.capture_layer_image(&scene).unwrap()
    };

    let soft = capture(&mut gpu, ClipCoverage::AntiAlias, false);
    let baked = capture(&mut gpu, ClipCoverage::AntiAlias, true);
    let hard = capture(&mut gpu, ClipCoverage::HardEdge, false);
    assert_eq!(soft.rgba8, baked.rgba8, "baked and recorded placements");
    assert_eq!(
        &soft.rgba8[..4],
        &[0, 255, 0, 255],
        "clip never affects next draw"
    );
    assert_eq!(soft.rgba8.len(), 4 * 100 * 75);
    let [a, b, c, d, e, f] = outer.then(inner).inverse().unwrap().coefficients();
    let mut partial = 0;
    let mut worst = 0;
    let mut sum = 0;
    let mut worst_at = (0, 0);
    for y in 0..75 {
        for x in 0..100 {
            if x < 5 && y < 5 {
                continue;
            }
            let index = 4 * (y * 100 + x);
            let aa = soft.rgba8[index + 3];
            let aliased = hard.rgba8[index + 3];
            assert!(aliased == 0 || aliased == 255, "hard edge ({x}, {y})");
            partial += usize::from((1..255).contains(&aa));
            // Count the flat regions as well as the silhouette, so a
            // missing, offset or unintended border cannot pass.
            let sample = |dx, dy| {
                let u = (x as f64 + dx) / 1.25;
                let v = (y as f64 + dy) / 1.25;
                inside(a * u + c * v + e, b * u + d * v + f)
            };
            let mut samples = 0;
            for j in 0..32 {
                for i in 0..32 {
                    samples += u32::from(sample(
                        (f64::from(i) + 0.5) / 32.,
                        (f64::from(j) + 0.5) / 32.,
                    ));
                }
            }
            let expected = ((255 * samples + 512) / 1024) as u8;
            let error = aa.abs_diff(expected);
            sum += u32::from(error);
            if error > worst {
                worst = error;
                worst_at = (x, y);
            }
        }
    }
    assert!(
        partial > 90,
        "expected a visible antialias fringe: {partial}"
    );
    assert!(
        worst <= 16 && sum < 650,
        "peak {worst} at {worst_at:?}, total {sum}"
    );
}

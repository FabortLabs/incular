#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_config::Axis;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerId, LayerTree, PaintCommand};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for nonlinear stretch: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn ink(tree: &mut LayerTree, bounds: Rect) -> LayerId {
    let mut source = DisplayList::new();
    source.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::rgba(255, 0, 0, 255),
    });
    tree.create_picture(source, bounds)
}

fn pixel(image: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * image.width + x) * 4) as usize;
    image.rgba8[offset..offset + 4].try_into().unwrap()
}

fn read(
    renderer: &mut WgpuRenderer,
    tree: &mut LayerTree,
    root: LayerId,
    bounds: Rect,
) -> CapturedFrame {
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

#[test]
fn nonlinear_viewport_matches_pinned_pixel_centers_in_all_four_directions() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let stretch = tree.create_viewport_stretch(Axis::Vertical, 0.);
    tree.set_children(root, vec![stretch]);
    tree.set_root(root);
    let full = rect(0., 0., 800., 600.);
    let mut previous_source = None;
    for (axis, end, band) in [
        (Axis::Vertical, false, rect(0., 0., 800., 50.)),
        (Axis::Vertical, true, rect(0., 550., 800., 50.)),
        (Axis::Horizontal, false, rect(0., 0., 50., 600.)),
        (Axis::Horizontal, true, rect(750., 0., 50., 600.)),
    ] {
        let vertical = axis == Axis::Vertical;
        let source = ink(&mut tree, band);
        tree.set_children(stretch, vec![source]);
        if let Some(old) = previous_source.replace(source) {
            tree.remove(old);
        }
        let expected = if vertical {
            [50, 71, 94, 141]
        } else {
            [50, 72, 95, 144]
        };
        let mut input_generation = None;
        for (strength, length) in [0., 0.25, 0.5, 1.].into_iter().zip(expected) {
            tree.update_viewport_stretch(
                stretch,
                axis,
                if end { -strength } else { strength },
                full.size,
            );
            let list = tree.flatten();
            let pass = list.commands().iter().find_map(|command| match command {
                PaintCommand::PushViewportStretch { generation, .. } => Some(*generation),
                _ => None,
            });
            if strength == 0. {
                assert_eq!(pass, None);
            } else if let Some(first) = input_generation {
                assert_eq!(
                    pass,
                    Some(first),
                    "retained source stays stable as strength changes"
                );
            } else {
                input_generation = Some(pass.expect("active stretch is isolated"));
            }
            let image = read(&mut renderer, &mut tree, root, full);
            let count = if vertical { image.height } else { image.width };
            for distance in 0..count {
                let idx = if end { count - 1 - distance } else { distance };
                let color = if vertical {
                    pixel(&image, 400, idx)
                } else {
                    pixel(&image, idx, 300)
                };
                let expected = if distance < length {
                    [255, 0, 0, 255]
                } else {
                    [0; 4]
                };
                assert_eq!(
                    color, expected,
                    "{axis:?} end={end}, strength={strength}, distance={distance}"
                );
            }
        }
    }
}

#[test]
fn stretch_samples_its_local_viewport_before_projection_and_crop() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let placed = tree.create_transform(Transform::from_coefficients([0., 1., -1., 0., 65., 15.]));
    let stretch = tree.create_viewport_stretch(Axis::Vertical, 1.);
    tree.update_viewport_stretch(stretch, Axis::Vertical, 1., Size::new(100., 60.));
    let source = ink(&mut tree, rect(0., 0., 100., 5.));
    tree.set_children(stretch, vec![source]);
    tree.set_children(placed, vec![stretch]);
    tree.set_children(root, vec![placed]);
    tree.set_root(root);

    // The 14px warped band is painted at x=[51,65) after the quarter-turn.
    // A crop whose left/top edges intersect it must not renormalize the
    // sampled coordinates or change the projected width.
    let full = read(&mut renderer, &mut tree, root, rect(0., 0., 80., 120.));
    let crop = read(&mut renderer, &mut tree, root, rect(48., 34., 20., 40.));
    for y in 0..crop.height {
        for x in 0..crop.width {
            let expected = if (3..17).contains(&x) {
                [255, 0, 0, 255]
            } else {
                [0; 4]
            };
            assert_eq!(pixel(&crop, x, y), expected, "cropped pixel ({x},{y})");
            assert_eq!(pixel(&full, x + 48, y + 34), expected);
        }
    }
}

//! Read back a true projected retained source, not an affine surrogate.

#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Matrix4, Offset, Point64, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = (4 * (y * frame.width + x)) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

#[test]
fn homogeneous_composite_samples_perspectively_and_respects_ancestor_clip() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for projective readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let projection = Matrix4::from_columns([
        1., 0., 0., 0., 0., 1., 0., 0.025, 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let clip = tree.create_clip_rect(rect(3., 0., 32., 30.));
    let source = Offset::new(10.25, 8.5);
    let to_local = Matrix4::translation(-f64::from(source.x), -f64::from(source.y), 0.);
    let projection_from_source = projection.multiply(to_local);
    let projected_list = |matrix, generation| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushProjectiveTransform {
            layer: root,
            matrix: Arc::new(matrix),
            generation,
            bounds: rect(source.x, source.y, 40., 40.),
            projected_bounds: rect(0., 0., 40., 20.),
            draw_affine_direct: false,
        });
        list.push(PaintCommand::Rect {
            rect: rect(source.x, source.y, 20., 40.),
            color: Color::rgba(255, 0, 0, 255),
        });
        list.push(PaintCommand::Rect {
            rect: rect(source.x + 20., source.y, 20., 40.),
            color: Color::rgba(0, 0, 255, 255),
        });
        list.push(PaintCommand::PopEffect);
        list
    };
    let list = projected_list(projection_from_source, 1);
    let picture = tree.create_picture(list, rect(0., 0., 40., 20.));
    tree.set_children(root, vec![clip]);
    tree.set_children(clip, vec![picture]);
    tree.set_root(root);

    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., 48., 32.), 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    let mut compared = 0;
    for y in 0..32 {
        for x in 0..48 {
            let actual = pixel(&image, x, y);
            if !(3..35).contains(&x) || y >= 30 {
                assert_eq!(actual, [0; 4], "ancestor clip at ({x}, {y})");
                continue;
            }
            let local = projection
                .unproject_xy_plane(Point64::new(f64::from(x) + 0.5, f64::from(y) + 0.5))
                .unwrap();
            // Sampling and edge coverage can blend adjacent colors within
            // two source pixels of a boundary. Compare the exact interiors.
            if [
                local.x,
                local.x - 20.,
                local.x - 40.,
                local.y,
                local.y - 40.,
            ]
            .into_iter()
            .any(|distance| distance.abs() <= 2.)
            {
                continue;
            }
            let expected = if !(0. ..40.).contains(&local.x) || !(0. ..40.).contains(&local.y) {
                [0, 0, 0, 0]
            } else if local.x < 20. {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            assert_eq!(actual, expected, "pixel ({x}, {y}), local {local:?}");
            compared += 1;
        }
    }
    assert!(compared > 700);
    assert_eq!(pixel(&image, 10, 16), [255, 0, 0, 255]);
    assert_eq!(pixel(&image, 16, 16), [0, 0, 255, 255]);
    assert_eq!(pixel(&image, 30, 16), [0, 0, 0, 0]);

    // Dividing by negative W would produce the same mathematical points
    // with this flipped matrix, but the whole source is behind the camera.
    let behind = Matrix4::from_columns(projection_from_source.columns().map(|value| -value));
    tree.update_picture(picture, projected_list(behind, 2), rect(0., 0., 40., 20.));
    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., 48., 32.), 1.)
        .unwrap();
    let before = renderer.counters().effect_source_rerenders;
    let hidden = renderer.capture_layer_image(&scene).unwrap();
    assert!(hidden.rgba8.iter().all(|&channel| channel == 0));
    assert_eq!(renderer.counters().effect_source_rerenders, before);
}

#[test]
fn captured_retained_projective_layer_conjugates_its_ancestor_and_crop() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for retained projective layer: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let parent = tree
        .create_transform(Transform::translation(Offset::new(12., 8.)).then(Transform::scale(2.)));
    let matrix = |perspective| {
        Matrix4::from_columns([
            1.,
            0.,
            0.,
            0.,
            0.,
            1.,
            0.,
            perspective,
            0.,
            0.,
            1.,
            0.,
            0.,
            0.,
            0.,
            1.,
        ])
    };
    let effect = tree.create_projective_transform(matrix(0.025));
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: rect(0., 0., 20., 40.),
        color: Color::rgba(255, 0, 0, 255),
    });
    list.push(PaintCommand::Rect {
        rect: rect(20., 0., 20., 40.),
        color: Color::rgba(0, 0, 255, 255),
    });
    let picture = tree.create_picture(list, rect(0., 0., 40., 40.));
    tree.set_children(root, vec![parent]);
    tree.set_children(parent, vec![effect]);
    tree.set_children(effect, vec![picture]);
    tree.set_root(root);
    let raster = |tree: &mut LayerTree, renderer: &mut WgpuRenderer| {
        let scene = tree
            .record_offset_layer_for_image(root, rect(8., 5., 100., 90.), 1.)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap()
    };

    let first = raster(&mut tree, &mut renderer);
    assert_eq!(pixel(&first, 3, 3), [0; 4]);
    assert_eq!(pixel(&first, 20, 30), [255, 0, 0, 255]);
    assert_eq!(pixel(&first, 34, 30), [0, 0, 255, 255]);
    assert_eq!(pixel(&first, 60, 30), [0; 4]);

    assert!(tree.update_projective_transform(effect, matrix(0.05)));
    let second = raster(&mut tree, &mut renderer);
    assert_eq!(pixel(&second, 20, 30), [0; 4]);
    assert_eq!(pixel(&second, 7, 15), [255, 0, 0, 255]);
    assert_eq!(pixel(&first, 20, 30), [255, 0, 0, 255]);
}

#[test]
fn an_effectful_affine_piece_preserves_its_nested_isolation() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for nested projective effects: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |width, height| Rect::from_origin_size(Offset::ZERO, Size::new(width, height));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let isolated = tree.create_opacity(0.5);
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushProjectiveTransform {
        layer: root,
        matrix: Arc::new(Matrix4::scale(2., 2., 1.)),
        generation: 1,
        bounds: rect(12., 12.),
        projected_bounds: rect(24., 24.),
        draw_affine_direct: true,
    });
    list.push(PaintCommand::PushOpacity {
        layer: isolated,
        alpha: 0.5,
        generation: 1,
        bounds: rect(12., 12.),
    });
    list.push(PaintCommand::Rect {
        rect: rect(12., 12.),
        color: Color::rgba(255, 0, 0, 255),
    });
    list.push(PaintCommand::PopOpacity);
    list.push(PaintCommand::PopEffect);
    let picture = tree.create_picture(list, rect(24., 24.));
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, rect(30., 30.), 1.)
        .unwrap();
    let before = renderer.counters().projective_affine_direct_passes;
    let raster = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!(renderer.counters().projective_affine_direct_passes, before);
    assert_eq!(pixel(&raster, 16, 16), [255, 0, 0, 128]);
    assert_eq!(pixel(&raster, 26, 16), [0; 4]);
}

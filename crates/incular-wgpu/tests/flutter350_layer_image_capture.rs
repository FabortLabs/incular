#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};
use incular_wgpu::{CapturedFrame, FrameOutcome, FrameSkipReason, WgpuRenderer};

fn pixel(image: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let index = (4 * (y * image.width + x)) as usize;
    image.rgba8[index..index + 4].try_into().unwrap()
}

#[test]
fn cropped_subtree_keeps_a_follower_linked_to_an_external_leader() {
    use incular_rendering::{FollowerLayer, LayerAnchor, LayerLink};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for linked subtree readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = LayerTree::new();
    let window = tree.create_transform(Transform::IDENTITY);
    let target = tree.create_transform(Transform::translation(Offset::new(30., 50.)));
    let capture = tree.create_transform(Transform::translation(Offset::new(90., 20.)));
    let picture = |tree: &mut LayerTree, color, side| {
        let rect = Rect::from_origin_size(Offset::ZERO, Size::new(side, side));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect { rect, color });
        tree.create_picture(list, rect)
    };
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    let red = picture(&mut tree, Color::rgba(255, 0, 0, 255), 16.);
    let green = picture(&mut tree, Color::rgba(0, 255, 0, 255), 8.);
    let blue = picture(&mut tree, Color::rgba(0, 0, 255, 255), 12.);
    let link = LayerLink::new();
    let leader = tree.create_leader(link.clone(), Size::new(16., 16.));
    let follower = tree.create_follower(FollowerLayer {
        link,
        show_when_unlinked: false,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(8., 8.),
    });
    tree.set_children(leader, vec![red]);
    tree.set_children(follower, vec![green]);
    tree.set_children(target, vec![leader]);
    tree.set_children(capture, vec![blue, follower]);
    tree.set_children(window, vec![target, capture]);
    tree.set_root(window);
    let _ = tree.flatten();
    let before = tree.flattened_pictures().to_vec();

    let local = Rect::from_origin_size(Offset::new(-62., -2.), Size::new(76., 42.));
    let scene = tree
        .record_offset_layer_for_image(capture, local, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (76, 42));
    assert_eq!(pixel(&image, 2, 32), GREEN);
    assert_eq!(pixel(&image, 9, 39), GREEN);
    assert_eq!(
        pixel(&image, 10, 32),
        CLEAR,
        "the external target must not leak into the image"
    );
    assert_eq!(pixel(&image, 62, 2), BLUE);
    assert_eq!(pixel(&image, 74, 2), CLEAR);

    let crop = Rect::from_origin_size(Offset::new(28., 48.), Size::new(14., 14.));
    let scene = tree
        .record_offset_layer_for_image(window, crop, 1.)
        .unwrap();
    let crop = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!(pixel(&crop, 2, 2), GREEN);
    assert_eq!(pixel(&crop, 10, 10), RED);
    assert_eq!(pixel(&crop, 1, 2), CLEAR);

    let _ = tree.flatten();
    assert_eq!(tree.flattened_pictures(), before);

    let scaled_parent = tree.create_transform(Transform::scale_non_uniform(2., 1.));
    tree.set_children(window, vec![target, scaled_parent]);
    tree.set_children(scaled_parent, vec![capture]);
    let _ = tree.flatten();
    let before = tree.flattened_pictures().to_vec();

    // The capture excludes its ancestors' transforms but still needs
    // their inverse to place a link expressed in the containing scene.
    let local = Rect::from_origin_size(Offset::new(-77., -2.), Size::new(91., 42.));
    let scene = tree
        .record_offset_layer_for_image(capture, local, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!(pixel(&image, 2, 32), GREEN);
    assert_eq!(pixel(&image, 5, 39), GREEN);
    assert_eq!(pixel(&image, 6, 32), CLEAR);
    assert_eq!(pixel(&image, 77, 2), BLUE);
    let _ = tree.flatten();
    assert_eq!(tree.flattened_pictures(), before);
}

/// Authored companion to widget_inspector_test.dart:6000.
#[test]
fn rotated_follower_capture_keeps_its_local_pixels_without_capturing_the_leader() {
    use incular_rendering::{FollowerLayer, LayerAnchor, LayerLink};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for rotated linked subtree readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let mut tree = LayerTree::new();
    let window = tree.create_transform(Transform::IDENTITY);
    let leader_branch =
        tree.create_transform(Transform::from_coefficients([0., 1., -1., 0., 30., 50.]));
    let follower_branch =
        tree.create_transform(Transform::from_coefficients([0., -1., 1., 0., 90., 20.]));
    let capture = tree.create_transform(Transform::IDENTITY);
    let ink = |tree: &mut LayerTree, rgba: [u8; 4], width, height| {
        let area = rect(0., 0., width, height);
        let [r, g, b, a] = rgba;
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: area,
            color: Color::rgba(r, g, b, a),
        });
        tree.create_picture(list, area)
    };
    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    let red = ink(&mut tree, RED, 16., 16.);
    let green = ink(&mut tree, GREEN, 8., 6.);
    let blue = ink(&mut tree, BLUE, 12., 12.);

    let link = LayerLink::new();
    let leader = tree.create_leader(link.clone(), Size::new(16., 16.));
    let follower = tree.create_follower(FollowerLayer {
        link,
        show_when_unlinked: false,
        offset: Offset::ZERO,
        target_anchor: LayerAnchor::TOP_LEFT,
        follower_anchor: LayerAnchor::TOP_LEFT,
        size: Size::new(8., 6.),
    });
    tree.set_children(leader, vec![red]);
    tree.set_children(follower, vec![green]);
    tree.set_children(leader_branch, vec![leader]);
    tree.set_children(capture, vec![blue, follower]);
    tree.set_children(follower_branch, vec![capture]);
    tree.set_children(window, vec![leader_branch, follower_branch]);
    tree.set_root(window);
    let _ = tree.flatten();
    let settled_placements = tree.flattened_pictures().to_vec();

    let mut read = |tree: &mut LayerTree, layer, bounds| {
        let recording = tree
            .record_offset_layer_for_image(layer, bounds, 1.)
            .unwrap();
        renderer.capture_layer_image(&recording).unwrap()
    };
    let whole = rect(0., 0., 120., 75.);
    let before = read(&mut tree, window, whole);
    assert_eq!((before.width, before.height), (120, 75));
    assert_eq!(pixel(&before, 24, 50), GREEN);
    assert_eq!(pixel(&before, 23, 50), RED);
    assert_eq!(pixel(&before, 90, 8), BLUE);

    let crop = read(&mut tree, capture, rect(-40., -68., 54., 82.));
    assert_eq!((crop.width, crop.height), (54, 82));
    for y in 0..crop.height {
        for x in 0..crop.width {
            let expected = match (x, y) {
                (2..=9, 2..=7) => GREEN,
                (40..=51, 68..=79) => BLUE,
                _ => [0; 4],
            };
            assert_eq!(pixel(&crop, x, y), expected, "pixel ({x}, {y})");
        }
    }
    let after = read(&mut tree, window, whole);
    assert_eq!(after.rgba8, before.rgba8);
    let _ = tree.flatten();
    assert_eq!(tree.flattened_pictures(), settled_placements);
}

#[test]
fn rasterizes_the_retained_boundary_with_local_origin_and_independent_dpr() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for layer readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };

    let mut tree = LayerTree::new();
    let window = tree.create_transform(Transform::IDENTITY);
    let boundary = tree.create_transform(Transform::translation(Offset::new(80., 70.)));
    tree.set_children(window, vec![boundary]);
    tree.set_root(window);
    let blank = Rect::from_origin_size(Offset::ZERO, Size::new(100., 200.));
    for ratio in [1., 2.] {
        let scene = tree
            .record_offset_layer_for_image(boundary, blank, ratio)
            .unwrap();
        let image = renderer.submit_layer_image(&scene).unwrap();
        assert_eq!(
            image.physical_size(),
            ((100. * ratio) as u32, (200. * ratio) as u32)
        );
        let pixels = image.read_rgba8().unwrap();
        assert_eq!(
            (pixels.width, pixels.height),
            ((100. * ratio) as u32, (200. * ratio) as u32)
        );
        assert!(pixels.rgba8.iter().all(|&byte| byte == 0));
    }

    let rect = |tree: &mut LayerTree, color, side| {
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(side, side));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: bounds,
            color,
        });
        tree.create_picture(list, bounds)
    };
    let outside = rect(&mut tree, Color::rgba(255, 0, 0, 255), 300.);
    let black = rect(&mut tree, Color::BLACK, 20.);
    let white = rect(&mut tree, Color::WHITE, 10.);
    let opacity = tree.create_opacity(0.5);
    let offset = tree.create_transform(Transform::translation(Offset::new(10., 0.)));
    tree.set_children(opacity, vec![black]);
    tree.set_children(offset, vec![white]);
    tree.set_children(boundary, vec![opacity, offset]);
    tree.set_children(window, vec![outside, boundary]);
    let window_scene = tree.flatten();

    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const HALF_BLACK: [u8; 4] = [0, 0, 0, 128];
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(20., 20.));
    let scene = tree
        .record_offset_layer_for_image(boundary, bounds, 1.)
        .unwrap();
    let pending = renderer.capture_layer_image_async(&scene);
    assert!(matches!(
        renderer.render(&window_scene, 1.).unwrap(),
        FrameOutcome::Skipped(FrameSkipReason::UnconfiguredSurface)
    ));
    let pixels = pollster::block_on(pending).unwrap();
    assert_eq!(
        (pixels.width, pixels.height, pixels.rgba8.len()),
        (20, 20, 1600)
    );
    assert_eq!(pixel(&pixels, 0, 0), HALF_BLACK);
    assert_eq!(pixel(&pixels, 19, 0), WHITE);

    let padded = Rect::from_origin_size(Offset::new(-10., -10.), Size::new(30., 30.));
    for ratio in [1, 2] {
        let scene = tree
            .record_offset_layer_for_image(boundary, padded, f64::from(ratio))
            .unwrap();
        let pixels = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((pixels.width, pixels.height), (30 * ratio, 30 * ratio));
        assert_eq!(pixel(&pixels, 0, 0), CLEAR);
        assert_eq!(pixel(&pixels, 10 * ratio, 10 * ratio), HALF_BLACK);
        assert_eq!(pixel(&pixels, pixels.width - 1, 0), CLEAR);
        assert_eq!(pixel(&pixels, pixels.width - 1, 10 * ratio), WHITE);
    }

    let held = renderer
        .submit_layer_image(
            &tree
                .record_offset_layer_for_image(boundary, bounds, 2.)
                .unwrap(),
        )
        .unwrap();
    assert_eq!(held.physical_size(), (40, 40));
    let huge = Rect::from_origin_size(Offset::ZERO, Size::new(100_000., 100_000.));
    let huge = tree
        .record_offset_layer_for_image(boundary, huge, 1.)
        .unwrap();
    assert!(
        renderer
            .submit_layer_image(&huge)
            .err()
            .unwrap()
            .contains("exceeds")
    );
    assert!(matches!(
        renderer.render(&window_scene, 1.).unwrap(),
        FrameOutcome::Skipped(FrameSkipReason::UnconfiguredSurface)
    ));
    drop(renderer);
    let retained = held.read_rgba8().unwrap();
    assert_eq!(pixel(&retained, 0, 0), HALF_BLACK);
    assert_eq!(pixel(&retained, 39, 0), WHITE);
}

#[test]
fn independently_recorded_boundaries_do_not_share_layer_local_image_caches() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for independent layer capture: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };

    let record = |color| {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let group = tree.create_opacity(0.5);
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: bounds,
            color,
        });
        let picture = tree.create_picture(list, bounds);
        tree.set_children(group, vec![picture]);
        tree.set_children(root, vec![group]);
        tree.set_root(root);
        tree.record_offset_layer_for_image(root, bounds, 1.)
            .unwrap()
    };
    // Both fresh LayerTrees allocate the same local slot and paint
    // generation. They are unrelated raster sources nevertheless.
    let red = record(Color::rgba(255, 0, 0, 255));
    let blue = record(Color::rgba(0, 0, 255, 255));
    for (scene, expected) in [
        (&red, [255, 0, 0, 128]),
        (&blue, [0, 0, 255, 128]),
        (&red, [255, 0, 0, 128]),
    ] {
        let image = renderer.capture_layer_image(scene).unwrap();
        assert_eq!(pixel(&image, 5, 5), expected);
        assert_eq!(renderer.counters().offscreen_cached_bytes, 0);
    }
}

#[test]
fn retained_opacity_rasterizes_only_live_sources_and_bypasses_full_alpha_isolation() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for opacity readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let opacity = tree.create_opacity(128. / 255.);
    tree.set_children(root, vec![opacity]);
    tree.set_root(root);
    let viewport = Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.));

    let picture = |tree: &mut LayerTree, x| {
        let rect = Rect::from_origin_size(Offset::new(x, 0.), Size::new(8., 8.));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect,
            color: Color::BLACK,
        });
        // Keep this a source lifetime test rather than a disjoint fold.
        list.push(PaintCommand::Rect {
            rect,
            color: Color::BLACK,
        });
        tree.create_picture(list, rect)
    };
    let raster = |renderer: &mut WgpuRenderer, tree: &mut LayerTree| {
        let before = renderer.counters();
        let scene = tree
            .record_offset_layer_for_image(root, viewport, 1.)
            .unwrap();
        let pixels = renderer
            .submit_layer_image(&scene)
            .unwrap()
            .read_rgba8()
            .unwrap();
        let after = renderer.counters();
        (
            pixels,
            after.offscreen_group_rerenders - before.offscreen_group_rerenders,
            after.opacity_one_fast_paths - before.opacity_one_fast_paths,
        )
    };

    let (blank, isolated, passed_through) = raster(&mut renderer, &mut tree);
    assert_eq!((isolated, passed_through), (0, 0));
    assert!(blank.rgba8.iter().all(|&byte| byte == 0));

    let first = picture(&mut tree, 0.);
    tree.set_children(opacity, vec![first]);
    for (alpha, expected_passes) in [(128, (1, 0)), (200, (1, 0)), (255, (0, 1)), (200, (1, 0))] {
        tree.update_opacity(opacity, f32::from(alpha) / 255.);
        let (pixels, isolated, passed_through) = raster(&mut renderer, &mut tree);
        assert_eq!((isolated, passed_through), expected_passes);
        assert_eq!(pixel(&pixels, 2, 2), [0, 0, 0, alpha]);
        assert_eq!(pixel(&pixels, 10, 2), [0, 0, 0, 0]);
    }

    tree.set_children(opacity, vec![]);
    tree.remove(first);
    let (blank, isolated, passed_through) = raster(&mut renderer, &mut tree);
    assert_eq!((isolated, passed_through), (0, 0));
    assert!(blank.rgba8.iter().all(|&byte| byte == 0));

    let second = picture(&mut tree, 8.);
    tree.set_children(opacity, vec![second]);
    let (pixels, isolated, passed_through) = raster(&mut renderer, &mut tree);
    assert_eq!((isolated, passed_through), (1, 0));
    assert_eq!(pixel(&pixels, 2, 2), [0, 0, 0, 0]);
    assert_eq!(pixel(&pixels, 10, 2), [0, 0, 0, 200]);
}

#[cfg(debug_assertions)]
#[test]
fn debug_opacity_bypass_preserves_exact_coverage_and_translated_pixels() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for opacity readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let origin = tree.create_transform(Transform::translation(Offset::new(140., 40.)));
    let opacity = tree.create_opacity(128. / 255.);
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.));
    let mut red = DisplayList::new();
    red.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::rgba(255, 0, 0, 255),
    });
    let red = tree.create_picture(red, bounds);
    tree.set_children(opacity, vec![red]);
    tree.set_children(origin, vec![opacity]);
    tree.set_children(root, vec![origin]);
    tree.set_root(root);

    let viewport = Rect::from_origin_size(Offset::ZERO, Size::new(400., 300.));
    for (disabled, expected_alpha) in [(false, 128), (true, 255), (false, 128)] {
        tree.set_debug_disable_opacity_layers(disabled);
        let scene = tree
            .record_offset_layer_for_image(root, viewport, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        for (x, y) in [(140, 40), (180, 80), (239, 139)] {
            assert_eq!(pixel(&image, x, y), [255, 0, 0, expected_alpha]);
        }
        for (x, y) in [(139, 40), (140, 39), (240, 139), (239, 140)] {
            assert_eq!(pixel(&image, x, y), [0; 4]);
        }
    }
}

#[test]
fn synchronous_and_async_interior_captures_leave_the_parent_scene_renderable() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for interior layer readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };

    let mut tree = LayerTree::new();
    let parent = tree.create_transform(Transform::IDENTITY);
    let child = tree.create_transform(Transform::translation(Offset::new(4., 3.)));
    let interior = tree.create_transform(Transform::translation(Offset::new(2., 1.)));
    let opacity = tree.create_opacity(0.5);
    let picture = |tree: &mut LayerTree, width, height, color| {
        let rect = Rect::from_origin_size(Offset::ZERO, Size::new(width, height));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect { rect, color });
        tree.create_picture(list, rect)
    };
    let blue = picture(&mut tree, 24., 20., Color::rgba(0, 0, 255, 255));
    let red = picture(&mut tree, 5., 4., Color::rgba(255, 0, 0, 255));
    tree.set_children(parent, vec![blue, child]);
    tree.set_children(child, vec![interior]);
    tree.set_children(interior, vec![opacity]);
    tree.set_children(opacity, vec![red]);
    tree.set_root(parent);

    let bounds = |width, height| Rect::from_origin_size(Offset::ZERO, Size::new(width, height));
    let record_parent = |tree: &mut LayerTree| {
        tree.record_offset_layer_for_image(parent, bounds(24., 20.), 1.)
            .unwrap()
    };
    let record_interior = |tree: &mut LayerTree| {
        tree.record_offset_layer_for_image(interior, bounds(10., 10.), 1.)
            .unwrap()
    };
    let first_parent = renderer
        .capture_layer_image(&record_parent(&mut tree))
        .unwrap();
    assert_eq!(pixel(&first_parent, 0, 0), [0, 0, 255, 255]);
    assert_eq!(pixel(&first_parent, 5, 4), [0, 0, 255, 255]);
    assert_ne!(pixel(&first_parent, 6, 4), [0, 0, 255, 255]);
    assert_eq!(pixel(&first_parent, 11, 4), [0, 0, 255, 255]);

    let async_scene = record_interior(&mut tree);
    let pending_interior = renderer.capture_layer_image_async(&async_scene);
    let after_async_submission = renderer
        .capture_layer_image(&record_parent(&mut tree))
        .unwrap();
    assert_eq!(after_async_submission.rgba8, first_parent.rgba8);
    let from_async = pollster::block_on(pending_interior).unwrap();
    let from_sync = renderer
        .capture_layer_image(&record_interior(&mut tree))
        .unwrap();
    assert_eq!((from_async.width, from_async.height), (10, 10));
    assert_eq!(pixel(&from_async, 0, 0), [255, 0, 0, 128]);
    assert_eq!(pixel(&from_async, 4, 3), [255, 0, 0, 128]);
    assert_eq!(pixel(&from_async, 5, 3), [0, 0, 0, 0]);
    assert_eq!(from_sync.rgba8, from_async.rgba8);

    let after_sync = renderer
        .capture_layer_image(&record_parent(&mut tree))
        .unwrap();
    assert_eq!(after_sync.rgba8, first_parent.rgba8);
    tree.update_opacity(opacity, 0.);
    let parent_after_edit = renderer
        .capture_layer_image(&record_parent(&mut tree))
        .unwrap();
    assert_eq!(pixel(&parent_after_edit, 6, 4), [0, 0, 255, 255]);
    assert_eq!(pixel(&from_async, 0, 0), [255, 0, 0, 128]);
}

#[test]
fn renderer_neutral_layer_families_produce_actual_capture_pixels() {
    use incular_image::ImageHandle;
    use incular_rendering::{
        BlendMode, Brush, ColorFilter, CornerRadii, GaussianBlur, ImageSampling, LayerId, RRect,
    };

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for composited layer capture: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let scene_bounds = rect(0., 0., 16., 16.);
    let area = rect(3., 3., 10., 10.);
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let clear = [0_u8; 4];

    let mut capture = |setup: &dyn Fn(&mut LayerTree, LayerId)| {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_root(root);
        setup(&mut tree, root);
        let scene = tree
            .record_offset_layer_for_image(root, scene_bounds, 1.)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap()
    };
    let picture = |tree: &mut LayerTree, area, color| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect { rect: area, color });
        tree.create_picture(list, area)
    };
    // Offsets and isolated opacity survive native raster capture.
    let image = capture(&|tree, root| {
        let shifted = tree.create_transform(Transform::translation(Offset::new(4., 3.)));
        let layer = tree.create_opacity(128. / 255.);
        let src = picture(tree, rect(0., 0., 5., 5.), red);
        tree.set_children(root, vec![shifted]);
        tree.set_children(shifted, vec![layer]);
        tree.set_children(layer, vec![src]);
    });
    assert_eq!(pixel(&image, 4, 3), [255, 0, 0, 128]);
    assert_eq!(pixel(&image, 3, 3), clear);
    assert_eq!(pixel(&image, 4, 8), clear);

    for clip_kind in 0..3 {
        let image = capture(&|tree, root| {
            let clip = match clip_kind {
                0 => tree.create_clip_rect(area),
                1 => tree.create_clip_rrect(RRect::uniform(area, 4.)),
                _ => tree.create_clip_rsuperellipse(area, CornerRadii::uniform(4.)),
            };
            let src = picture(tree, scene_bounds, Color::WHITE);
            tree.set_children(root, vec![clip]);
            tree.set_children(clip, vec![src]);
        });
        assert_eq!(pixel(&image, 8, 8), [255; 4]);
        assert_eq!(pixel(&image, 2, 2), clear);
        let corner = pixel(&image, 3, 3)[3];
        if clip_kind == 0 {
            assert_eq!(corner, 255);
        } else {
            assert!(corner < 255, "kind {clip_kind} did not clip its corner");
        }
    }

    // Image filtering produces coverage outside the original source.
    let blur = capture(&|tree, root| {
        let effect = tree.create_blur(GaussianBlur::uniform(1.5));
        let src = picture(tree, area, Color::WHITE);
        tree.set_children(root, vec![effect]);
        tree.set_children(effect, vec![src]);
    });
    assert!(pixel(&blur, 8, 8)[3] > 240);
    assert!((1..255).contains(&pixel(&blur, 2, 8)[3]));

    // Backdrop filtering samples the already-painted siblings.
    let backdrop = capture(&|tree, root| {
        let left = picture(tree, rect(0., 0., 8., 16.), Color::WHITE);
        let right = picture(tree, rect(8., 0., 8., 16.), Color::BLACK);
        let effect =
            tree.create_backdrop_filter(GaussianBlur::uniform(1.5), BlendMode::SrcOver, true);
        let bounds = picture(tree, area, Color::TRANSPARENT);
        tree.set_children(root, vec![left, right, effect]);
        tree.set_children(effect, vec![bounds]);
    });
    let adjacent = [pixel(&backdrop, 7, 8), pixel(&backdrop, 8, 8)];
    assert!(
        adjacent
            .iter()
            .all(|p| p[3] == 255 && (1..255).contains(&p[0]))
    );
    assert!(adjacent[0][0] > adjacent[1][0]);

    let filtered = capture(&|tree, root| {
        let effect = tree.create_color_filter(ColorFilter::mode(blue, BlendMode::SrcIn).unwrap());
        let src = picture(tree, area, red);
        tree.set_children(root, vec![effect]);
        tree.set_children(effect, vec![src]);
    });
    assert_eq!(pixel(&filtered, 8, 8), [0, 0, 255, 255]);
    assert_eq!(pixel(&filtered, 2, 2), clear);

    let masked = capture(&|tree, root| {
        let effect = tree.create_shader_mask(
            Brush::Solid(Color::rgba(255, 255, 255, 128)),
            BlendMode::DstIn,
            scene_bounds.size,
            Transform::IDENTITY,
        );
        let src = picture(tree, area, red);
        tree.set_children(root, vec![effect]);
        tree.set_children(effect, vec![src]);
    });
    assert_eq!(pixel(&masked, 8, 8), [255, 0, 0, 128]);
    assert_eq!(pixel(&masked, 2, 2), clear);

    let texture = capture(&|tree, root| {
        let texture = ImageHandle::from_rgba8(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let mut list = DisplayList::new();
        list.push(PaintCommand::Image {
            image: texture,
            source: rect(0., 0., 2., 1.),
            destination: area,
            sampling: ImageSampling::Nearest,
            is_anti_alias: false,
            opacity: 1.,
        });
        let layer = tree.create_picture(list, area);
        tree.set_children(root, vec![layer]);
    });
    assert_eq!(pixel(&texture, 5, 8), [255, 0, 0, 255]);
    assert_eq!(pixel(&texture, 10, 8), [0, 0, 255, 255]);
    assert_eq!(pixel(&texture, 2, 2), clear);
}

#[cfg(debug_assertions)]
#[test]
fn completed_capture_publishes_one_balanced_debug_image_lifetime() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use std::{cell::RefCell, rc::Rc};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for allocation observer fixture: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let scene = {
        let rect = Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.));
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let mut commands = DisplayList::new();
        commands.push(PaintCommand::Rect {
            rect,
            color: Color::WHITE,
        });
        let picture = tree.create_picture(commands, rect);
        tree.set_root(root);
        tree.set_children(root, vec![picture]);
        tree.record_offset_layer_for_image(root, rect, 1.).unwrap()
    };
    let events = Rc::new(RefCell::new(Vec::new()));
    let _observe = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "LayerGpuImage" {
                events.borrow_mut().push(event);
            }
        }
    });

    let capture = renderer.submit_layer_image(&scene).unwrap();
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(events.borrow()[0].kind, ObjectEventKind::Created);
    assert_eq!(pixel(&capture.read_rgba8().unwrap(), 0, 0), [255; 4]);
    assert_eq!(events.borrow().len(), 1);
    drop(capture);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
    assert_eq!(renderer.owned_layer_image_count(), 0);
}

#[test]
fn typed_rsuperellipse_updates_elliptical_corners_without_changing_wgpu_coverage() {
    use incular_rendering::{Annotation, ClipCoverage, FillRule, LayerKind, RSuperellipse};
    use std::sync::Arc;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for superellipse readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let area = Rect::from_origin_size(Offset::ZERO, Size::new(40., 30.));
    let left = RSuperellipse::new(
        area,
        [Size::new(16., 12.), Size::ZERO, Size::ZERO, Size::ZERO],
    );
    let right = RSuperellipse::new(
        area,
        [Size::ZERO, Size::new(16., 12.), Size::ZERO, Size::ZERO],
    );
    let coverage = ClipCoverage::AntiAliasWithSaveLayer;
    let mut actual = LayerTree::new();
    let mut control = LayerTree::new();
    let typed_layer = actual.create_clip_rsuperellipse_shape(left, coverage);
    let path_layer = control.create_clip_path_with_coverage(
        Arc::new(left.to_path()),
        FillRule::NonZero,
        coverage,
    );
    let fill = [0, 128, 0, 255];
    let mut display = DisplayList::new();
    display.push(PaintCommand::Rect {
        rect: area,
        color: Color::rgba(0, 128, 0, 255),
    });
    for (tree, clip, annotate) in [
        (&mut actual, typed_layer, true),
        (&mut control, path_layer, false),
    ] {
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(display.clone(), area);
        let child = if annotate {
            let annotation =
                tree.create_annotated_region(Annotation::new("corner"), true, area.size);
            tree.set_children(annotation, vec![picture]);
            annotation
        } else {
            picture
        };
        tree.set_children(clip, vec![child]);
        tree.set_children(root, vec![clip]);
        tree.set_root(root);
    }
    for (mirror, shape) in [(false, left), (true, right)] {
        if mirror {
            assert!(actual.update_clip_rsuperellipse(typed_layer, shape));
            assert!(control.update_clip_path(
                path_layer,
                Arc::new(shape.to_path()),
                FillRule::NonZero
            ));
        }
        assert!(matches!(actual.layer(typed_layer).unwrap().0,
            LayerKind::ClipRSuperellipse { shape: current, coverage: ClipCoverage::AntiAliasWithSaveLayer, .. }
            if *current == shape));
        let capture = |tree: &mut LayerTree, renderer: &mut WgpuRenderer| {
            let scene = tree
                .record_offset_layer_for_image(tree.root().unwrap(), area, 1.)
                .unwrap();
            renderer.capture_layer_image(&scene).unwrap()
        };
        let typed = capture(&mut actual, &mut renderer);
        let generic = capture(&mut control, &mut renderer);
        assert_eq!(
            typed.rgba8, generic.rgba8,
            "same wgpu path coverage after typed-layer update"
        );
        assert_eq!(pixel(&typed, 1, 1), if mirror { fill } else { [0; 4] });
        assert_eq!(pixel(&typed, 38, 1), if mirror { [0; 4] } else { fill });
        assert_eq!(pixel(&typed, 20, 15), fill);
        let _ = actual.flatten();
        for x in [1., 38.] {
            assert_eq!(
                actual.find_annotation::<&str>(Offset::new(x, 1.)),
                Some("corner")
            );
        }
        assert_eq!(actual.find_annotation::<&str>(Offset::new(40., 1.)), None);
    }
}

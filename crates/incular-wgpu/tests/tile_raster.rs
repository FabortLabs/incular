//! A/B the live compute dispatch and the standard hard-edge path renderer.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, Canvas, DisplayList, FillRule, LayerImageScene, LayerTree, Paint, PaintCommand, Path,
};
use incular_wgpu::WgpuRenderer;
use std::sync::Arc;

fn renderer() -> Option<WgpuRenderer> {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {e}");
            return None;
        }
        Err(e) => panic!("Required GPU: {e}"),
    };
    if !gpu.set_experimental_tile_raster(true) {
        assert!(
            std::env::var_os("INCULAR_REQUIRE_TILE_RASTER").is_none(),
            "compute required"
        );
        return None;
    }
    Some(gpu)
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn scene(list: DisplayList, scale: f64) -> LayerImageScene {
    let bounds = rect(0., 0., 79., 65.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, bounds, scale)
        .unwrap()
}

fn draw(path: Arc<Path>, fill_rule: FillRule, color: Color) -> PaintCommand {
    PaintCommand::HardEdgePath {
        path,
        brush: Brush::Solid(color),
        fill_rule,
        stroke: None,
    }
}

fn mixed(path: Arc<Path>, rule: FillRule, placement: Transform, scale: f64) -> LayerImageScene {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: rect(0., 0., 79., 65.),
        color: Color::rgba(99, 140, 170, 153),
    });
    list.push(PaintCommand::PushClip {
        rect: rect(11., 7., 53., 46.),
    });
    list.push(PaintCommand::PushTransform {
        transform: placement,
    });
    list.push(draw(path, rule, Color::rgba(22, 48, 92, 255)));
    list.push(PaintCommand::PopTransform);
    list.push(PaintCommand::PopClip);
    list.push(PaintCommand::Rect {
        rect: rect(17., 11., 3., 48.),
        color: Color::rgba(203, 70, 4, 103),
    });
    scene(list, scale)
}

fn crossing() -> Arc<Path> {
    let mut p = Path::builder();
    // Same-winding contours overlap. Also cross a contour in the opposite
    // direction, leave edges on tile boundaries, and close a contour implicitly.
    for x in 0..24 {
        p.add_rect(rect((x * 3) as f32, 2., 2., 54.));
    }
    for y in 0..14 {
        p.add_rect(rect(-4., (y * 4) as f32, 72., 2.));
    }
    p.move_to(Offset::new(14., 8.))
        .line_to(Offset::new(14., 37.))
        .line_to(Offset::new(52., 37.))
        .line_to(Offset::new(52., 8.));
    Arc::new(p.build())
}

fn mask_bytes(gpu: &WgpuRenderer) -> u64 {
    gpu.memory_usage()
        .iter()
        .find(|e| e.name == "Compute tile masks")
        .map_or(0, |e| e.bytes)
}

fn parity(gpu: &mut WgpuRenderer, scene: &LayerImageScene) -> Vec<u8> {
    gpu.set_experimental_tile_raster(false);
    let reference = gpu.capture_layer_image(scene).unwrap().rgba8;
    gpu.set_experimental_tile_raster(true);
    let before = gpu.counters();
    let pixels = gpu.capture_layer_image(scene).unwrap().rgba8;
    let after = gpu.counters();
    assert_eq!(
        after.path_tessellation_requests,
        before.path_tessellation_requests
    );
    assert_eq!(
        after.tile_raster_dispatches,
        before.tile_raster_dispatches + 1
    );
    let (width, _) = scene.physical_size();
    if let Some(i) = reference.iter().zip(&pixels).position(|(a, b)| a != b) {
        let start = i / 4 * 4;
        panic!(
            "pixel ({},{}): {:?} vs {:?}",
            i / 4 % width as usize,
            i / 4 / width as usize,
            &reference[start..start + 4],
            &pixels[start..start + 4]
        );
    }
    assert_eq!(reference.len(), pixels.len());
    assert!(pixels == gpu.capture_layer_image(scene).unwrap().rgba8);
    assert_eq!(gpu.counters().tile_raster_hits, after.tile_raster_hits + 1);
    pixels
}

#[test]
fn winding_scissor_painter_order_dpi_and_reflection_match_mesh() {
    let Some(mut gpu) = renderer() else { return };
    let path = crossing();
    for (placement, scale) in [
        (Transform::IDENTITY, 1.),
        (Transform::translation(Offset::new(7., -5.)), 2.),
        (Transform::from_coefficients([-1., 0., 0., 1., 71., 3.]), 1.),
        (
            Transform::from_coefficients([0., 1., -1., 0., 68., -3.]),
            1.,
        ),
    ] {
        let nz = parity(
            &mut gpu,
            &mixed(path.clone(), FillRule::NonZero, placement, scale),
        );
        let eo = parity(
            &mut gpu,
            &mixed(path.clone(), FillRule::EvenOdd, placement, scale),
        );
        assert!(nz != eo);
    }
    let c = gpu.counters();
    eprintln!(
        "{} cold dispatches, {} groups, {} bin bytes, {} warm hits; {} mask bytes; mesh control: {} uploads, {} vertices, {} indices, {} retained mesh bytes",
        c.tile_raster_dispatches,
        c.tile_raster_workgroups,
        c.tile_raster_upload_bytes,
        c.tile_raster_hits,
        mask_bytes(&gpu),
        c.path_gpu_uploads,
        c.path_cpu_vertices,
        c.path_cpu_indices,
        c.path_mesh_bytes
    );
}

#[test]
fn mask_cache_pins_live_inputs_recolors_and_trims_without_breaking_pending_reads() {
    let Some(mut gpu) = renderer() else { return };
    let path = crossing();
    let mut list = DisplayList::new();
    for i in 0..18 {
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(i as f32, 1.)),
        });
        list.push(draw(path.clone(), FillRule::NonZero, Color::WHITE));
        list.push(draw(
            path.clone(),
            FillRule::NonZero,
            Color::rgba(60, 7, 97, 255),
        ));
        list.push(PaintCommand::PopTransform);
    }
    let image = scene(list, 1.);
    let pending = gpu.submit_layer_image(&image).unwrap();
    let c = gpu.counters();
    assert_eq!(c.tile_raster_dispatches, 16);
    assert_eq!(c.tile_raster_hits, 16);
    assert_eq!(c.path_tessellation_requests, 4);
    let entry = gpu
        .memory_usage()
        .into_iter()
        .find(|e| e.name == "Compute tile masks")
        .unwrap();
    assert_eq!(entry.count, 16);
    assert!(entry.bytes <= 4 << 20);
    gpu.trim_idle();
    assert!(
        !gpu.memory_usage()
            .iter()
            .any(|e| e.name == "Compute tile masks")
    );
    gpu.set_experimental_tile_raster(false);
    assert!(pending.read_rgba8().unwrap().rgba8 == gpu.capture_layer_image(&image).unwrap().rgba8);
}

#[test]
fn unsupported_geometry_and_alpha_stay_on_mesh() {
    let Some(mut gpu) = renderer() else { return };
    let path = crossing();
    let mut list = DisplayList::new();
    list.push(draw(
        path.clone(),
        FillRule::NonZero,
        Color::rgba(150, 120, 80, 127),
    ));
    list.push(PaintCommand::FillPath {
        path: path.clone(),
        brush: Brush::Solid(Color::WHITE),
        fill_rule: FillRule::NonZero,
    });
    for transform in [
        Transform::translation(Offset::new(0.25, 0.)),
        Transform::rotation(0.1),
    ] {
        list.push(PaintCommand::PushTransform { transform });
        list.push(draw(path.clone(), FillRule::NonZero, Color::WHITE));
        list.push(PaintCommand::PopTransform);
    }
    let image = scene(list, 1.);
    let pixels = gpu.capture_layer_image(&image).unwrap().rgba8;
    assert_eq!(gpu.counters().tile_raster_dispatches, 0);
    assert_eq!(gpu.counters().path_tessellation_requests, 4);
    gpu.set_experimental_tile_raster(false);
    assert!(pixels == gpu.capture_layer_image(&image).unwrap().rgba8);
}

#[test]
fn canvas_one_pixel_stripes_have_exact_half_open_edges() {
    let Some(mut gpu) = renderer() else { return };
    let mut path = Path::builder();
    for i in 0..32 {
        path.add_rect(rect((i * 2 + 3) as f32, 3., 1., 39.));
    }
    let mut canvas = Canvas::default();
    canvas.draw_path(
        Arc::new(path.build()),
        &Paint::new()
            .brush(Brush::Solid(Color::WHITE))
            .anti_alias(false),
        FillRule::NonZero,
    );
    let image = scene(canvas.finish(), 1.);
    let bytes = gpu.capture_layer_image(&image).unwrap().rgba8;
    let c = gpu.counters();
    assert_eq!(c.tile_raster_workgroups, 8 * 5);
    assert_eq!(c.path_gpu_uploads, 0);
    assert_eq!(c.path_fill_tessellations, 0);
    for (i, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let x = i % 79;
        let y = i / 79;
        let covered = (3..66).contains(&x) && x % 2 == 1 && (3..42).contains(&y);
        assert_eq!(
            *pixel,
            if covered { [255; 4] } else { [0; 4] },
            "at {x},{y}"
        );
    }
    gpu.set_experimental_tile_raster(false);
    assert!(bytes == gpu.capture_layer_image(&image).unwrap().rgba8);
    let c = gpu.counters();
    assert_eq!(c.path_fill_tessellations, 1);
    eprintln!(
        "stripes: mesh {} B vs {} B of tile records and {} B of masks, {} workgroups",
        c.path_mesh_bytes,
        c.tile_raster_upload_bytes,
        mask_bytes(&gpu),
        c.tile_raster_workgroups
    );
}

#[test]
fn window_stencil_and_changed_scissors_keep_coverage_in_order() {
    use incular_platform::PhysicalSize;
    use incular_rendering::ClipCoverage;
    let Some(mut gpu) = renderer() else { return };
    gpu.resize(PhysicalSize::new(79, 65));
    let mut shape = Path::builder();
    shape
        .move_to(Offset::new(1., 2.))
        .line_to(Offset::new(76., 4.))
        .line_to(Offset::new(34., 59.))
        .close();
    let stencil = Arc::new(shape.build());
    let path = crossing();
    let capture = |gpu: &mut WgpuRenderer, list: &DisplayList, enabled: bool| {
        gpu.set_experimental_tile_raster(enabled);
        gpu.request_capture();
        gpu.render(list, 1.).unwrap();
        gpu.take_capture().unwrap().unwrap().rgba8
    };
    for x in [3., 20., 41., 3.] {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClip {
            rect: rect(x, 2., 37., 46.),
        });
        list.push(PaintCommand::PushClipPath {
            path: stencil.clone(),
            coverage: ClipCoverage::HardEdge,
            fill_rule: FillRule::NonZero,
            isolation: None,
        });
        list.push(draw(
            path.clone(),
            FillRule::EvenOdd,
            Color::rgba(60, 22, 198, 255),
        ));
        list.push(PaintCommand::PopClip);
        list.push(PaintCommand::PopClip);
        let reference = capture(&mut gpu, &list, false);
        let candidate = capture(&mut gpu, &list, true);
        assert!(reference == candidate && candidate.iter().any(|v| *v != 0));
    }
    assert_eq!(gpu.counters().tile_raster_dispatches, 3);
    assert_eq!(gpu.counters().tile_raster_hits, 1);
}

#[test]
fn deterministic_overlapping_contours_match_both_mesh_rules() {
    let Some(mut gpu) = renderer() else { return };
    let mut state = 9247117u32;
    let mut next = |n: u32| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        ((state >> 8) % n) as f32
    };
    for i in 0..32 {
        let mut p = Path::builder();
        for _ in 0..48 {
            p.add_rect(rect(
                next(80) - 7.,
                next(60) - 4.,
                next(22) + 1.,
                next(27) + 1.,
            ));
        }
        let rule = if i % 2 == 0 {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        };
        parity(
            &mut gpu,
            &mixed(Arc::new(p.build()), rule, Transform::IDENTITY, 1.),
        );
    }
}

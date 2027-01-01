//! A pressure warning is stronger than idle trimming, but it must not
//! invalidate a submitted capture or change a reconstructible scene.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_platform::PhysicalSize;
use incular_rendering::{
    Brush, DisplayList, FillRule, GaussianBlur, GradientStops, ImageSampling, LayerTree,
    LinearGradient, PaintCommand, Path,
};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{FrameOutcome, WgpuRenderer};
use std::sync::Arc;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(256, 128));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for memory pressure: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn frame(renderer: &mut WgpuRenderer, list: &DisplayList) -> Vec<u8> {
    renderer.request_capture();
    assert!(matches!(
        renderer.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    renderer.take_capture().unwrap().unwrap().rgba8
}

fn text() -> DisplayList {
    let mut list = DisplayList::new();
    let label = TextEngine::new().layout("Atlas", &TextStyle::default(), None, TextAlign::Start);
    list.push(PaintCommand::GlyphRun {
        run: label.lines[0].runs[0].clone(),
        color: Color::WHITE,
    });
    list
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

#[test]
fn pressure_releases_shared_and_window_caches_but_preserves_in_flight_images() {
    let Some(mut gpu) = renderer() else { return };
    gpu.set_glyph_page_budget(3);
    let shared = gpu.shared_context();
    let image = ImageHandle::from_rgba8(512, 512, [10_u8, 80, 140, 255].repeat(512 * 512)).unwrap();
    let mut list = text();
    list.push(PaintCommand::Image {
        image: image.clone(),
        source: rect(0., 0., 512., 512.),
        destination: rect(120., 0., 128., 128.),
        sampling: ImageSampling::LinearMipmap,
        is_anti_alias: false,
        opacity: 1.,
    });
    let mut path = Path::builder();
    path.move_to(Offset::new(4., 34.))
        .line_to(Offset::new(110., 50.))
        .line_to(Offset::new(70., 115.))
        .line_to(Offset::new(54., 70.))
        .close();
    list.push(PaintCommand::FillPath {
        path: Arc::new(path.build()),
        brush: Brush::from(LinearGradient::new(
            Offset::ZERO,
            Offset::new(110., 0.),
            GradientStops::even(&[Color::WHITE, Color::BLACK]),
        )),
        fill_rule: FillRule::NonZero,
    });

    let mut tree = LayerTree::new();
    let bounds = rect(0., 0., 256., 128.);
    let picture = tree.create_picture(list, bounds);
    let blur = tree.create_blur(GaussianBlur::uniform(1.));
    tree.set_children(blur, vec![picture]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![blur]);
    tree.set_root(root);
    let list = tree.flatten();
    let expected = frame(&mut gpu, &list);
    assert!(expected.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let expected_capture = gpu.capture_layer_image(&scene).unwrap().rgba8;
    let pending = gpu.submit_layer_image(&scene).unwrap();
    gpu.trim_idle();
    let before = gpu.counters();
    assert!(before.local_image_entries > 0);
    assert!(before.local_gradient_entries > 0);
    assert!(before.local_glyph_page_bindings > 0);
    assert!(before.path_buffer_bytes > 0);
    assert!(before.offscreen_cached_bytes > 0);
    assert!(before.effect_cached_bytes > 0);
    let id = shared.image_resource_identity(image.id()).unwrap();
    let revision = shared.texture_eviction_revision();
    let bytes: u64 = shared
        .shared_memory_usage()
        .iter()
        .map(|entry| entry.bytes)
        .sum();
    assert!(bytes > 512 * 512 * 4);
    assert!(!shared.trim_memory_pressure([]), "a renderer was omitted");
    assert_eq!(shared.texture_eviction_revision(), revision);
    assert_eq!(shared.image_resource_identity(image.id()), Some(id));
    assert!(shared.trim_memory_pressure([&mut gpu]));
    let trimmed = gpu.counters();
    assert!(shared.shared_memory_usage().is_empty());
    assert!(shared.image_resource_identity(image.id()).is_none());
    assert_eq!(shared.diagnostics().shared_glyph_resources, 0);
    assert_eq!(trimmed.local_image_entries, 0);
    assert_eq!(trimmed.local_gradient_entries, 0);
    assert_eq!(trimmed.local_glyph_page_bindings, 0);
    assert_eq!(trimmed.path_buffer_bytes, 0);
    assert_eq!(trimmed.offscreen_cached_bytes, 0);
    assert_eq!(trimmed.effect_cached_bytes, 0);
    assert_eq!(trimmed.glyph_page_budget, 3);
    assert!(
        gpu.memory_usage()
            .iter()
            .all(|e| e.name != "Instance shadows (CPU)" && e.name != "Retained image mipmaps")
    );
    assert_eq!(gpu.owned_layer_image_count(), 1);
    let retired = shared.texture_eviction_revision();
    assert!(retired >= revision + 3);
    assert!(shared.trim_memory_pressure([&mut gpu]));
    assert_eq!(shared.texture_eviction_revision(), retired);
    eprintln!(
        "After idle trim: shared {bytes} B, mesh {} B, layers (including effects) {} B. After pressure: all three 0 B.",
        before.path_buffer_bytes, before.offscreen_cached_bytes
    );
    assert!(frame(&mut gpu, &list) == expected);
    assert_ne!(shared.image_resource_identity(image.id()).unwrap(), id);
    assert!(gpu.counters().glyphs_rasterized > before.glyphs_rasterized);
    for cap in [0, 4096, 1 << 20, 64 << 20] {
        assert!(shared.set_cache_budget(cap, [&mut gpu]));
        for _ in 0..2 {
            assert!(
                frame(&mut gpu, &list) == expected,
                "lost pixels under {cap} cap"
            );
            let usage = shared.cache_usage();
            assert!(
                usage.shared_bytes.iter().sum::<u64>() + usage.view_bytes <= usage.available,
                "{usage:?}"
            );
        }
        eprintln!("mixed scene {cap}: {:?}", shared.cache_usage());
    }
    assert!(pending.read_rgba8().unwrap().rgba8 == expected_capture);
    assert!(frame(&mut gpu, &list) == expected);
    drop(gpu);
    assert!(shared.trim_memory_pressure([]), "detached device");
    assert!(shared.shared_memory_usage().is_empty());
}

#[test]
fn pressure_preserves_the_slot_mirror_and_rebuilds_atlas_bindings() {
    let Some(mut gpu) = renderer() else { return };
    let shared = gpu.shared_context();
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(text(), rect(0., 0., 96., 32.));
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, vec![picture]);
    let root = tree.create_clip_rect(rect(0., 0., 256., 128.));
    tree.set_children(root, vec![scroll]);
    tree.set_root(root);
    let mut last = Vec::new();
    for y in [0., 2., 4., 8., 16.] {
        tree.update_transform(scroll, Transform::translation(Offset::new(0., y)));
        last = frame(&mut gpu, &tree.flatten());
    }
    let slots = gpu.counters().slot_table_frames;
    assert!(slots > 0);
    assert!(shared.trim_memory_pressure([&mut gpu]));
    assert!(frame(&mut gpu, &tree.flatten()) == last);
    assert_eq!(gpu.counters().slot_table_frames, slots);
    assert!(frame(&mut gpu, &tree.flatten()) == last);
    assert!(gpu.counters().slot_table_frames > slots);
}

#[test]
fn omitting_a_live_sibling_keeps_its_atlas_and_shared_placements_intact() {
    let Some(mut first) = renderer() else { return };
    let shared = first.shared_context();
    let mut sibling =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(shared.clone())).unwrap();
    sibling.resize(PhysicalSize::new(256, 128));
    let list = text();
    let expected = frame(&mut first, &list);
    assert!(frame(&mut sibling, &list) == expected);
    let bytes = shared.shared_memory_usage();
    assert!(!bytes.is_empty());
    let revision = shared.texture_eviction_revision();
    let old = sibling.counters();
    assert!(old.local_glyph_page_bindings > 0);
    assert!(!shared.trim_memory_pressure([&mut first]));
    assert_eq!(first.counters().local_glyph_page_bindings, 0);
    assert_eq!(
        sibling.counters().local_glyph_page_bindings,
        old.local_glyph_page_bindings
    );
    assert_eq!(shared.texture_eviction_revision(), revision);
    assert_eq!(shared.shared_memory_usage(), bytes);
    assert!(frame(&mut sibling, &list) == expected);
    assert_eq!(sibling.counters().glyphs_rasterized, old.glyphs_rasterized);
    assert!(shared.trim_memory_pressure([&mut first, &mut sibling]));
    assert!(shared.shared_memory_usage().is_empty());
    assert_eq!(sibling.counters().local_glyph_page_bindings, 0);
    assert!(frame(&mut sibling, &list) == expected);
    assert!(sibling.counters().glyphs_rasterized > old.glyphs_rasterized);
    let warm = sibling.counters();
    assert!(frame(&mut sibling, &list) == expected);
    assert_eq!(sibling.counters().glyphs_rasterized, warm.glyphs_rasterized);
    assert!(frame(&mut first, &list) == expected);
}

#[test]
fn pressure_resets_adaptive_image_growth_and_allows_relearning() {
    let Some(mut gpu) = renderer() else { return };
    let shared = gpu.shared_context();
    let mut list = DisplayList::new();
    // One more texture than the default 256-entry budget. A second pass
    // revisits the evicted texture, growing the budget to fit the set.
    for n in 0_u16..=256 {
        let [x, y] = n.to_le_bytes();
        list.push(PaintCommand::Image {
            image: ImageHandle::from_rgba8(1, 1, vec![x, y, 87, 255]).unwrap(),
            source: rect(0., 0., 1., 1.),
            destination: rect(f32::from(x), f32::from(y), 1., 1.),
            sampling: ImageSampling::Linear,
            is_anti_alias: false,
            opacity: 1.,
        });
    }
    let expected = frame(&mut gpu, &list);
    assert_eq!(shared.diagnostics().shared_image_resources, 256);
    assert!(frame(&mut gpu, &list) == expected);
    assert_eq!(shared.diagnostics().shared_image_resources, 257);
    assert!(shared.trim_memory_pressure([&mut gpu]));
    assert_eq!(shared.diagnostics().shared_image_resources, 0);
    assert!(frame(&mut gpu, &list) == expected);
    assert_eq!(shared.diagnostics().shared_image_resources, 256);
    assert!(frame(&mut gpu, &list) == expected);
    assert_eq!(shared.diagnostics().shared_image_resources, 257);
}

#[test]
fn one_device_grant_survives_two_views_pressure_and_recovery() {
    let Some(mut first) = renderer() else { return };
    let shared = first.shared_context();
    let mut second =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(shared.clone())).unwrap();
    second.resize(PhysicalSize::new(256, 128));
    const LIMIT: u64 = 16 << 20;
    let mut list = text();
    let image = ImageHandle::from_rgba8(256, 256, [50, 100, 150, 255].repeat(256 * 256)).unwrap();
    list.push(PaintCommand::Image {
        image: image.clone(),
        source: rect(0., 0., 256., 256.),
        destination: rect(120., 0., 100., 100.),
        sampling: ImageSampling::LinearMipmap,
        is_anti_alias: false,
        opacity: 1.,
    });
    let expected = frame(&mut first, &list);
    assert!(frame(&mut second, &list) == expected);
    let identity = shared.image_resource_identity(image.id());
    assert!(identity.is_some());
    assert!(!shared.set_cache_budget(0, [&mut first]));
    assert_eq!(shared.image_resource_identity(image.id()), identity);
    assert!(shared.set_cache_budget(LIMIT, [&mut first, &mut second]));
    let warm = shared.cache_usage();
    assert_eq!(warm.views, 2);
    let base_bytes = 256 * 256 * 4;
    let converted_mip_bytes: u64 = (0..=8).map(|level| (256_u64 >> level).pow(2) * 4).sum();
    assert_eq!(warm.shared_bytes[0], base_bytes + converted_mip_bytes);
    assert_eq!(first.counters().image_mip_chains_built, 1);
    assert_eq!(second.counters().image_mip_chains_built, 0);
    let before = first.counters().image_texture_uploads;
    for _ in 0..64 {
        assert!(frame(&mut first, &list) == expected);
    }
    let hot = first.view_cache_usage().0;
    let idle = second.view_cache_usage().0;
    assert!(hot > idle && hot <= 2 * idle + 1, "hot={hot} idle={idle}");
    assert!(hot + idle <= LIMIT / 2);
    eprintln!("hot={hot} idle={idle}");
    assert_eq!(before, first.counters().image_texture_uploads);
    assert_eq!(shared.image_resource_identity(image.id()), identity);
    assert!(frame(&mut second, &list) == expected);
    assert!(shared.trim_memory_pressure([&mut first, &mut second]));
    assert_eq!(shared.cache_usage().available, LIMIT / 4);
    assert_eq!(shared.cache_usage().view_bytes, 0);
    assert!(frame(&mut second, &list) == expected);
    let id = shared.image_resource_identity(image.id()).unwrap();
    let after_warning = second.counters().glyphs_rasterized;
    for _ in 0..127 {
        assert!(frame(&mut first, &list) == expected);
    }
    assert_eq!(shared.cache_usage().available, LIMIT / 2);
    assert_eq!(after_warning, first.counters().glyphs_rasterized);
    assert_eq!(shared.image_resource_identity(image.id()), Some(id));
    drop(second);
    assert_eq!(shared.cache_usage().views, 1);
    assert!(shared.set_cache_budget(0, [&mut first]));
    assert!(frame(&mut first, &list) == expected);
    let disabled = shared.cache_usage();
    assert_eq!(disabled.shared_bytes, [0; 4]);
    assert_eq!(disabled.view_bytes, 0);
    eprintln!("two views {warm:?} disabled {disabled:?}");
}

#[test]
fn bounded_staging_cleanup_waits_for_slack_but_large_spikes_do_not() {
    use incular_core::time::Instant;
    use incular_wgpu::PrefetchBudget;
    use std::sync::atomic::AtomicUsize;
    let Some(mut gpu) = renderer() else {
        return;
    };
    let generation = AtomicUsize::new(1);
    let spare = PrefetchBudget::until(Instant::now() + std::time::Duration::from_secs(60));
    let interrupted = spare.yield_on_change(&generation, 0);
    let retained = |gpu: &WgpuRenderer| -> u64 {
        gpu.memory_usage()
            .iter()
            .filter(|e| e.name == "Instance shadows (CPU)")
            .map(|e| e.bytes)
            .sum()
    };
    let scene = |count| {
        let mut list = DisplayList::new();
        for n in 0..count {
            list.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(
                    Offset::new((n % 256) as f32, ((n / 256) % 128) as f32),
                    Size::new(1., 1.),
                ),
                color: if n % 2 == 0 {
                    Color::BLACK
                } else {
                    Color::WHITE
                },
            });
        }
        list
    };
    let draw = |gpu: &mut WgpuRenderer, list: &DisplayList, budget| {
        gpu.request_capture();
        assert!(matches!(
            gpu.render_with_budget(list, 1., budget).unwrap(),
            FrameOutcome::Presented(_)
        ));
        gpu.take_capture().unwrap().unwrap().rgba8
    };
    let burst = scene(16384);
    let small = scene(1);
    let full = draw(&mut gpu, &burst, interrupted);
    let peak = retained(&gpu);
    let busy_pixels = draw(&mut gpu, &small, interrupted);
    assert_eq!(retained(&gpu), peak);
    assert_eq!(draw(&mut gpu, &small, spare), busy_pixels);
    let trimmed = retained(&gpu);
    assert!(trimmed < peak, "retained: {peak} -> {trimmed}");
    assert_eq!(draw(&mut gpu, &burst, interrupted), full);
    assert_eq!(draw(&mut gpu, &small, interrupted), busy_pixels);
    assert!(retained(&gpu) > trimmed);
    gpu.trim_idle();
    assert_eq!(retained(&gpu), trimmed);
    draw(&mut gpu, &scene(65536), interrupted);
    let spike = retained(&gpu);
    assert!(spike > 1024 * 1024);
    assert_eq!(draw(&mut gpu, &small, interrupted), busy_pixels);
    assert_eq!(retained(&gpu), trimmed);
    eprintln!(
        "instance shadow: busy {peak}, spare {trimmed}, forced {spike} -> {trimmed}; captures identical"
    );
}

#[test]
fn idle_reclaims_oversized_gpu_stream_and_restores_pixels_on_resume() {
    let Some(mut gpu) = renderer() else { return };
    let retained = |gpu: &WgpuRenderer| {
        gpu.memory_usage()
            .into_iter()
            .find(|entry| entry.name == "Instance buffers")
            .unwrap()
            .bytes
    };
    let mut burst = DisplayList::new();
    for n in 0..16_384 {
        burst.push(PaintCommand::Rect {
            rect: rect((n % 256) as f32, (n / 256) as f32, 1., 1.),
            color: if n % 2 == 0 {
                Color::BLACK
            } else {
                Color::WHITE
            },
        });
    }
    let mut small = DisplayList::new();
    small.push(PaintCommand::Rect {
        rect: rect(15., 17., 37., 29.),
        color: Color::WHITE,
    });
    let expected_burst = frame(&mut gpu, &burst);
    let high = retained(&gpu);
    assert!(high > 256 * 1024, "must cross the trim threshold");
    gpu.trim_idle();
    assert_eq!(retained(&gpu), high, "last frame still used the buffer");
    let expected_small = frame(&mut gpu, &small);
    assert_eq!(retained(&gpu), high, "busy rendering must not shrink");
    let released = gpu.trim_idle();
    let idle = retained(&gpu);
    assert!(idle <= 128 * 1024, "{high} -> {idle}");
    assert!(released as u64 >= high - idle);
    gpu.trim_idle();
    assert_eq!(retained(&gpu), idle, "second trim is a no-op for streams");
    assert_eq!(frame(&mut gpu, &small), expected_small);
    assert_eq!(retained(&gpu), idle);
    assert_eq!(frame(&mut gpu, &burst), expected_burst);
    assert_eq!(retained(&gpu), high);
    eprintln!("GPU instance streams: {high} active -> {idle} idle bytes");
}

/// A photo, text and a blurred group: shared textures, glyphs, layer textures.
fn photo_scene(seed: u8) -> DisplayList {
    let photo =
        ImageHandle::from_rgba8(1024, 1024, [seed, 90, 160, 255].repeat(1024 * 1024)).unwrap();
    let mut list = text();
    list.push(PaintCommand::Image {
        image: photo,
        source: rect(0., 0., 1024., 1024.),
        destination: rect(120., 0., 128., 128.),
        sampling: ImageSampling::Linear,
        is_anti_alias: false,
        opacity: 1.,
    });
    let bounds = rect(0., 0., 256., 128.);
    let mut tree = LayerTree::new();
    let sharp = tree.create_picture(list.clone(), bounds);
    let soft = tree.create_picture(list, bounds);
    let blur = tree.create_blur(GaussianBlur::uniform(4.));
    tree.set_children(blur, vec![soft]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![blur, sharp]);
    tree.set_root(root);
    tree.flatten()
}

#[test]
fn hidden_windows_release_their_caches_and_draw_the_same_picture_again() {
    let Some(mut front) = renderer() else { return };
    let shared = front.shared_context();
    let mut back = pollster::block_on(WgpuRenderer::new_headless_with_shared(shared.clone()))
        .expect("second window");
    back.resize(PhysicalSize::new(256, 128));
    let (front_scene, back_scene) = (photo_scene(10), photo_scene(200));
    let front_pixels = frame(&mut front, &front_scene);
    let back_pixels = frame(&mut back, &back_scene);
    assert_ne!(front_pixels, back_pixels);

    // The idle trim keeps what the last frame drew, for a window in view.
    back.trim_idle();
    let layers = |gpu: &WgpuRenderer| gpu.counters().offscreen_cached_bytes;
    let kept = layers(&back);
    assert!(kept > 0);

    // One window hidden: its own caches go, nothing the other draws from.
    let before = shared.cache_usage();
    assert!(!shared.trim_hidden([&mut back]));
    assert_eq!(layers(&back), 0);
    assert_eq!(shared.cache_usage().shared_bytes, before.shared_bytes);
    let uploads = front.counters().texture_upload_bytes;
    assert_eq!(frame(&mut front, &front_scene), front_pixels);
    assert_eq!(front.counters().texture_upload_bytes, uploads);

    // Both hidden: the device caches go too, and really leave the allocator.
    let reserved = || shared.allocator_report().map(|r| r.total_reserved_bytes);
    let reserved_before = reserved();
    assert!(shared.trim_hidden([&mut front, &mut back]));
    let after = shared.cache_usage();
    assert_eq!((after.shared_bytes, after.view_bytes), ([0; 4], 0));
    if let (Some(before), Some(after)) = (reserved_before, reserved()) {
        eprintln!("reserved {before} -> {after}");
        // The two photos alone, without waiting for another frame.
        assert!(before - after >= 2 * 4 * 1024 * 1024, "{before} -> {after}");
    }
    // Being hidden is not pressure: the budget stays.
    assert_eq!(after.available, before.available);

    assert_eq!(frame(&mut back, &back_scene), back_pixels);
    assert_eq!(frame(&mut front, &front_scene), front_pixels);
    assert!(shared.trim_memory_pressure([&mut front, &mut back]));
    assert!(shared.cache_usage().available < before.available);
}

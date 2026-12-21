#![cfg(not(target_arch = "wasm32"))]

use super::*;
use incular_rendering::LayerTree;
use incular_text::{TextAlign, TextEngine, TextStyle};

fn pair() -> Option<(WgpuRenderer, WgpuRenderer)> {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {error}");
            return None;
        }
        Err(error) => panic!("Required GPU: {error}"),
    };
    if gpu.indirect_glyphs.input_limit == 0 {
        assert!(
            std::env::var_os("INCULAR_WGPU_REQUIRE_INDIRECT").is_none(),
            "test requires native multi-draw indirect and first-instance support"
        );
        eprintln!("Device without native multi-draw indirect and first-instance");
        return None;
    }
    let mut direct =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(gpu.shared_context())).unwrap();
    direct.indirect_glyphs = IndirectGlyphs::default();
    for g in [&mut gpu, &mut direct] {
        g.resize(PhysicalSize::new(256, 96));
    }
    Some((gpu, direct))
}

fn letter() -> GlyphRun {
    let layout = TextEngine::new().layout(
        "M",
        &TextStyle {
            size: 12.,
            ..Default::default()
        },
        None,
        TextAlign::Start,
    );
    layout.lines[0].runs[0].as_ref().clone()
}

fn text(sample: &GlyphRun, n: usize, sparse: bool) -> Arc<GlyphRun> {
    // In-order pairs overlap; the last partial block has just one glyph.
    // Keep the first and last in view so CPU end-trimming cannot help.
    let glyphs = (0..n)
        .map(|i| {
            let mut glyph = sample.glyphs[0];
            let visible = !sparse || (i % 8 == 0 && i / LANES != 4) || i == n - 1;
            glyph.offset = Offset::new(
                if visible {
                    12. + (i / 8 % 17) as f32 * 11.
                } else {
                    400.
                },
                -((i / 136 % 4) as f32 * 15.),
            );
            glyph
        })
        .collect();
    Arc::new(GlyphRun {
        origin: Offset::new(0., 16.25),
        glyphs,
        ..sample.clone()
    })
}

fn capture(gpu: &mut WgpuRenderer, scene: &DisplayList) -> Vec<u8> {
    gpu.request_capture();
    assert!(matches!(
        gpu.render(scene, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    gpu.take_capture().unwrap().unwrap().rgba8
}

// Inspect the commands that the real compositor consumed. The renderer
// itself never maps, copies or waits for the visibility results.
fn counts(gpu: &WgpuRenderer, groups: usize) -> Vec<u32> {
    let scratch = gpu.indirect_glyphs.scratch.as_ref().unwrap();
    let size = (groups * ARGS) as u64;
    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: Usage::COPY_DST | Usage::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&scratch.commands, 0, &read, 0, size);
    let submission = gpu.queue.submit([encoder.finish()]);
    read.slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.unwrap());
    gpu.device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    let bytes = read.slice(..).get_mapped_range().unwrap();
    bytemuck::cast_slice::<_, [u32; 4]>(&bytes)
        .iter()
        .enumerate()
        .map(|(i, &[vertices, instances, base, first])| {
            assert_eq!((vertices, base, first), (6, 0, (i * LANES) as u32));
            assert!(instances <= LANES as u32);
            instances
        })
        .collect()
}

#[test]
fn gpu_commands_skip_interior_holes_and_preserve_painter_order() {
    let Some((mut gpu, mut direct)) = pair() else {
        return;
    };
    let sample = letter();
    let mut list = DisplayList::new();
    // An odd affine prefix ensures the compute input is not stride aligned.
    list.push(PaintCommand::PushTransform {
        transform: Transform::rotation(0.1),
    });
    list.push(PaintCommand::GlyphRun {
        run: text(&sample, 1, false),
        color: Color::WHITE,
    });
    list.push(PaintCommand::PopTransform);
    list.push(PaintCommand::PushClip {
        rect: Rect::from_origin_size(Offset::new(8., 0.), Size::new(212., 88.)),
    });
    let run = text(&sample, 4097, true);
    // Change ink in the middle of a workgroup. Multiple overlaps with
    // different alpha and color make unstable compaction observable.
    for (i, part) in run.glyphs.chunks(151).enumerate() {
        let run = Arc::new(GlyphRun {
            glyphs: Arc::from(part),
            ..run.as_ref().clone()
        });
        list.push(PaintCommand::GlyphRun {
            run,
            color: Color::rgba(31, i as u8 * 8, 120, 127),
        });
    }
    list.push(PaintCommand::PopClip);
    list.push(PaintCommand::PushClip {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(221., 90.)),
    });
    list.push(PaintCommand::ClearGlyphRun {
        run: text(&sample, 1025, true),
    });
    list.push(PaintCommand::PopClip);
    list.push(PaintCommand::GlyphRun {
        run: text(&sample, 2, false),
        color: Color::BLACK,
    });
    let expected = capture(&mut direct, &list);
    assert!(expected.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    assert!(capture(&mut gpu, &list) == expected);
    let cold = gpu.counters();
    assert_eq!(cold.glyph_compaction_dispatches, 1);
    assert_eq!(cold.glyph_indirect_commands, 42);
    let commands = counts(&gpu, 42);
    assert_eq!(
        (commands[4], commands[32], commands[37], commands[41]),
        (0, 1, 0, 1)
    );
    assert_eq!(commands.iter().sum::<u32>(), 497 + 113);
    assert_eq!(direct.counters().glyph_compaction_dispatches, 0);
    assert!(capture(&mut gpu, &list) == expected);
    let warm = gpu.counters();
    assert_eq!(warm.buffer_upload_bytes, cold.buffer_upload_bytes);
    assert_eq!(warm.glyph_compaction_dispatches, 2);
    let scratch = gpu.indirect_glyphs.bytes();
    assert!(scratch > 0);
    assert!(gpu.trim_idle() >= scratch as usize);
    assert_eq!(gpu.indirect_glyphs.bytes(), 0);
    assert!(capture(&mut gpu, &list) == expected);
}

#[test]
fn moving_retained_slot_changes_gpu_counts_with_no_new_instance_upload() {
    let Some((mut gpu, mut direct)) = pair() else {
        return;
    };
    let mut tree = LayerTree::new();
    let mut picture = DisplayList::new();
    let mut run = text(&letter(), 4097, true);
    // Keep the motion inside the compositor's half-clip overscan while
    // still crossing a frame where absolutely no ink is visible.
    for glyph in Arc::make_mut(&mut Arc::make_mut(&mut run).glyphs) {
        if glyph.offset.x < 220. {
            glyph.offset.x = 135. + glyph.offset.x * 0.35;
        }
    }
    picture.push(PaintCommand::GlyphRun {
        run,
        color: Color::WHITE,
    });
    let child = tree.create_picture(
        picture,
        Rect::from_origin_size(Offset::ZERO, Size::new(420., 96.)),
    );
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, vec![child]);
    let clip = tree.create_clip_rect(Rect::from_origin_size(
        Offset::new(1., 3.),
        Size::new(220., 82.),
    ));
    tree.set_children(clip, vec![scroll]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![clip]);
    tree.set_root(root);
    let mut totals = Vec::new();
    for (i, x) in [0., 1., 2., 52., 93., 3.].into_iter().enumerate() {
        tree.update_transform(
            scroll,
            Transform::translation(Offset::new(x, i as f32 * 0.375)),
        );
        let scene = tree.flatten();
        let before = gpu.counters();
        let actual = capture(&mut gpu, &scene);
        assert!(actual == capture(&mut direct, &scene), "position {x}");
        let after = gpu.counters();
        assert_eq!(
            after.glyph_compaction_dispatches - before.glyph_compaction_dispatches,
            1
        );
        totals.push(counts(&gpu, 33).iter().sum::<u32>());
        if i >= 3 {
            assert_eq!(after.slot_table_frames - before.slot_table_frames, 1);
            assert_eq!(after.buffer_upload_bytes, before.buffer_upload_bytes);
        }
    }
    eprintln!("GPU selected glyphs per 4097: {totals:?}");
    assert_eq!(totals[0], 497);
    assert!(totals[3] > 0 && totals[3] < totals[0]);
    assert_eq!(totals[4], 0);
    assert_eq!(totals[5], totals[0]);
}

#[test]
fn direct_fallback_for_dense_small_and_affine_runs() {
    let Some((mut gpu, mut direct)) = pair() else {
        return;
    };
    let sample = letter();
    for (n, sparse, transform) in [
        (1023, true, Transform::IDENTITY),
        (1024, false, Transform::IDENTITY),
        (4097, true, Transform::scale(1.1)),
    ] {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushTransform { transform });
        list.push(PaintCommand::GlyphRun {
            run: text(&sample, n, sparse),
            color: Color::WHITE,
        });
        list.push(PaintCommand::PopTransform);
        assert!(capture(&mut gpu, &list) == capture(&mut direct, &list));
    }
    assert_eq!(gpu.counters().glyph_indirect_commands, 0);
    assert_eq!(gpu.indirect_glyphs.bytes(), 0);
}

#[test]
fn limits_reject_undersized_compute_and_storage() {
    let limits = wgpu::Limits::default();
    assert!(capacity(&limits) > 0);
    assert_eq!(
        capacity(&wgpu::Limits {
            max_compute_workgroup_size_x: 64,
            ..limits.clone()
        }),
        0
    );
    assert_eq!(
        capacity(&wgpu::Limits {
            max_storage_buffer_binding_size: 1024,
            ..limits.clone()
        }),
        0
    );
    assert_eq!(
        capacity(&wgpu::Limits {
            max_storage_buffers_per_shader_stage: 3,
            ..limits
        }),
        0
    );
}

#[test]
fn admission_rejects_overflow_and_keeps_whole_batches_inside_the_budget() {
    let mut gpu = IndirectGlyphs::default();
    let mut instance = GpuGlyphInstance::zeroed();
    instance.rect = [400., 4., 10., 12.];
    let slots = SlotFrame::default();
    let clip = [0, 0, 128, 128];
    let mut glyphs = vec![instance; MIN_BATCH];
    // Unknown/overflow slots and the affine ordering barrier cannot read
    // a static translation from the first page.
    for slot in [1, 256, crate::render_plan::AFFINE_SLOT] {
        glyphs[0].set_slot(slot);
        gpu.plan(&slots, 0, &glyphs, clip);
        assert!(gpu.blocks.is_empty());
    }
    glyphs[0].set_slot(0);
    let total = MAX_BLOCKS * LANES / MIN_BATCH;
    let bytes = (STRIDE * MIN_BATCH) as u64;
    for i in 0..=total {
        gpu.plan(&slots, bytes * i as u64, &glyphs, clip);
    }
    assert_eq!(gpu.blocks.len(), MAX_BLOCKS);
    assert_eq!(
        gpu.blocks.last().unwrap().word as usize * 4,
        (MAX_BLOCKS - 1) * LANES * STRIDE
    );
}

#[test]
fn validation_stays_on_for_indirect_but_skips_direct_only_startup() {
    use wgpu::{Backends as B, InstanceFlags as F};
    let check = |candidates, enabled, explicit, initially_on| {
        let mut flags = F::DEBUG;
        flags.set(F::VALIDATION_INDIRECT_CALL, initially_on);
        let eligible = configure_validation(&mut flags, candidates, enabled, explicit);
        assert!(flags.contains(F::DEBUG));
        (eligible, flags.contains(F::VALIDATION_INDIRECT_CALL))
    };
    for backend in [B::VULKAN, B::DX12, B::VULKAN | B::GL] {
        assert_eq!(check(backend, true, false, true), (true, true));
        assert_eq!(check(backend, false, false, true), (false, false));
        assert_eq!(check(backend, true, true, false), (false, false));
    }
    for backend in [B::GL, B::BROWSER_WEBGPU, B::METAL] {
        assert_eq!(check(backend, true, false, true), (false, false));
        assert_eq!(check(backend, true, true, true), (false, true));
    }
}

#[test]
fn tiled_mask_between_indirect_runs_preserves_ink_and_dispatches_together() {
    let Some((mut gpu, mut direct)) = pair() else {
        return;
    };
    if !gpu.set_experimental_tile_raster(true) {
        assert!(std::env::var_os("INCULAR_REQUIRE_TILE_RASTER").is_none());
        return;
    }
    let run = text(&letter(), 1025, true);
    let mut stripes = Path::builder();
    for x in 0..32 {
        stripes.add_rect(Rect::from_origin_size(
            Offset::new((x * 3 + 10) as f32, 0.),
            Size::new(2., 64.),
        ));
    }
    let mut scene = DisplayList::new();
    scene.push(PaintCommand::GlyphRun {
        run: run.clone(),
        color: Color::WHITE,
    });
    scene.push(PaintCommand::HardEdgePath {
        path: Arc::new(stripes.build()),
        brush: Brush::Solid(Color::BLACK),
        fill_rule: FillRule::NonZero,
        stroke: None,
    });
    scene.push(PaintCommand::GlyphRun {
        run,
        color: Color::rgba(90, 180, 50, 127),
    });
    let expected = capture(&mut direct, &scene);
    assert!(capture(&mut gpu, &scene) == expected);
    let cold = gpu.counters();
    assert_eq!(cold.tile_raster_dispatches, 1);
    assert_eq!(cold.glyph_compaction_dispatches, 1);
    assert_eq!(cold.glyph_indirect_commands, 18);
    assert_eq!(cold.queue_submissions, 1);
    assert!(capture(&mut gpu, &scene) == expected);
    assert_eq!(gpu.counters().tile_raster_hits, 1);
}

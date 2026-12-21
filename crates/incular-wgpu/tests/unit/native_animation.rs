use super::*;
use incular_painting::{LayerTree, SlotTiming};

fn scene(fade: bool, timing: SlotTiming, origin: Offset, sibling: bool) -> DisplayList {
    let mut tree = LayerTree::new();
    let rect = Rect::from_origin_size(origin, Size::new(8., 8.));
    let mut source = DisplayList::new();
    source.push(PaintCommand::Rect {
        rect,
        color: Color::WHITE,
    });
    source.push(PaintCommand::Rect {
        rect,
        color: Color::BLACK,
    });
    let picture = tree.create_picture(source.clone(), rect);
    let layer = if fade {
        tree.create_opacity(0.25)
    } else {
        tree.create_transform(Transform::IDENTITY)
    };
    tree.set_children(layer, vec![picture]);
    if sibling {
        let outside = tree.create_picture(source, rect);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![layer, outside]);
        tree.set_root(root);
    } else {
        tree.set_root(layer);
    }
    let _ = tree.flatten();
    if fade {
        assert!(tree.animate_opacity(layer, 0.75, timing));
    } else {
        assert!(tree.animate_transform(
            layer,
            Transform::translation(Offset::new(12., 8.)),
            timing
        ));
    }
    tree.flatten()
}

#[test]
fn failed_detached_surface_retries_primary_but_device_errors_propagate() {
    assert!(
        detached_frame(Err(RendererError::SurfaceConfigurationUnsupported))
            .unwrap()
            .is_none()
    );
    assert!(
        detached_frame(Err(RendererError::SurfaceValidation))
            .unwrap()
            .is_none()
    );
    assert!(
        detached_frame(Ok(FrameOutcome::Skipped(
            FrameSkipReason::UnconfiguredSurface
        )))
        .unwrap()
        .is_none()
    );
    assert!(matches!(
        detached_frame(Err(RendererError::OutOfMemory)),
        Err(RendererError::OutOfMemory)
    ));
    assert!(matches!(
        detached_frame(Err(RendererError::UnbalancedClipStack)),
        Err(RendererError::UnbalancedClipStack)
    ));
}

#[test]
fn delayed_and_late_segments_match_original_slots_at_device_scale() {
    let now = Instant::now();
    let timing = SlotTiming::linear(now + Duration::from_secs(1), Duration::from_secs(2));
    for fade in [false, true] {
        let list = scene(fade, timing, Offset::new(4., 4.), false);
        let plan = Plan::new(&list, 2., PhysicalSize::new(64, 64), now).unwrap();
        assert!(plan.source.slot_table().is_none());
        assert!(
            !plan
                .source
                .commands()
                .iter()
                .any(|c| matches!(c, PaintCommand::PushOpacity { .. }))
        );
        let early = plan.segment(now).unwrap();
        assert_eq!(early.delay, 1.);
        assert_eq!(early.duration, 2.);
        let late = plan.segment(timing.start + Duration::from_secs(1)).unwrap();
        assert_eq!(late.delay, 0.);
        assert_eq!(late.duration, 1.);
        for i in 0..=16 {
            let elapsed = Duration::from_millis(i * 125);
            let entry = list
                .slot_table()
                .unwrap()
                .entry_at(1, timing.start + elapsed);
            let expected = [entry.offset.x * 2., entry.offset.y * 2., entry.opacity];
            let sample = |segment: &Segment, t: f32| -> [f32; 3] {
                std::array::from_fn(|j| segment.from[j] + (segment.to[j] - segment.from[j]) * t)
            };
            assert_eq!(sample(&early, i as f32 / 16.), expected);
            if i >= 8 {
                assert_eq!(sample(&late, (i - 8) as f32 / 8.), expected);
            }
        }
        assert!(plan.segment(timing.end()).is_none());
    }
}

#[test]
fn offscreen_source_non_root_slots_and_non_linear_curves_fall_back() {
    let now = Instant::now();
    let mut timing = SlotTiming::linear(now, Duration::from_secs(2));
    let size = PhysicalSize::new(64, 64);
    let origin = Offset::new(4., 4.);
    for fade in [false, true] {
        let list = scene(fade, timing, origin, false);
        assert!(Plan::new(&list, 1., size, now).is_some());
        assert!(Plan::new(&list, 1., size, timing.end()).is_none());
        assert!(Plan::new(&list, 1., PhysicalSize::new(4096, 4096), now).is_none());
        assert!(Plan::new(&scene(fade, timing, origin, true), 1., size, now).is_none());
        assert!(
            Plan::new(
                &scene(fade, timing, Offset::new(-4., 3.), false),
                1.,
                size,
                now
            )
            .is_none()
        );
    }
    timing.curve = SlotCurve::Cubic {
        x1: 0.2,
        y1: 0.,
        x2: 0.8,
        y2: 1.,
    };
    assert!(Plan::new(&scene(true, timing, origin, false), 1., size, now).is_none());
}

#[test]
fn clips_mutable_images_and_replaced_scenes_never_delegate() {
    let now = Instant::now();
    let timing = SlotTiming::linear(now, Duration::from_secs(2));
    let size = PhysicalSize::new(64, 64);
    let rect = Rect::from_origin_size(Offset::new(8., 8.), Size::new(8., 8.));
    let mut source = DisplayList::new();
    source.push(PaintCommand::Rect {
        rect,
        color: Color::WHITE,
    });
    let mut layers = LayerTree::new();
    let root = layers.create_transform(Transform::IDENTITY);
    let inner = layers.create_picture(source.clone(), rect);
    layers.set_children(root, vec![inner]);
    layers.set_root(root);
    let image = layers
        .record_offset_layer_for_image(root, rect, 1.)
        .unwrap();
    let mut mutable = DisplayList::new();
    mutable.push(PaintCommand::LayerImage {
        image: Arc::new(image),
        destination: rect,
    });
    let mut clipped = DisplayList::new();
    clipped.push(PaintCommand::PushClip { rect });
    clipped.extend_from(&source);
    clipped.push(PaintCommand::PopClip);
    for content in [mutable, clipped] {
        let mut tree = LayerTree::new();
        let picture = tree.create_picture(content, rect);
        let layer = tree.create_transform(Transform::IDENTITY);
        tree.set_children(layer, vec![picture]);
        tree.set_root(layer);
        let _ = tree.flatten();
        assert!(tree.animate_transform(layer, Transform::translation(Offset::new(2., 1.)), timing));
        let list = tree.flatten();
        assert!(list.slot_table().is_some());
        assert!(Plan::new(&list, 1., size, now).is_none());
    }
    let mut replaced = scene(false, timing, Offset::new(4., 4.), false);
    assert!(Plan::new(&replaced, 1., size, now).is_some());
    replaced.extend_from(&source);
    assert!(Plan::new(&replaced, 1., size, now).is_none());
}

#[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
#[test]
fn native_source_and_portable_slot_readback_agree_at_endpoints() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No native animation test adapter: {e}");
            return;
        }
        Err(e) => panic!("Required renderer unavailable: {e}"),
    };
    let size = PhysicalSize::new(64, 64);
    gpu.resize(size);
    let mut capture = |list: &DisplayList| {
        gpu.request_capture();
        gpu.render(list, 1.).unwrap();
        assert!(!gpu.native_animation_delegated());
        gpu.take_capture().unwrap().unwrap().rgba8
    };
    let now = Instant::now();
    for fade in [false, true] {
        for at_end in [false, true] {
            let start = now + Duration::from_secs(60);
            let timing = SlotTiming::linear(start, Duration::from_secs(1));
            let list = scene(fade, timing, Offset::new(4., 4.), false);
            let plan = Plan::new(&list, 1., size, start).unwrap();
            let segment = plan.segment(start).unwrap();
            let [dx, dy, alpha] = if at_end { segment.to } else { segment.from };
            let source = capture(&plan.source);
            // LayerTree drops elapsed animations on publication.
            // Build the independent at-rest recording for the oracle.
            let pixels = if at_end {
                let ended =
                    SlotTiming::linear(now - Duration::from_secs(2), Duration::from_secs(1));
                capture(&scene(fade, ended, Offset::new(4., 4.), false))
            } else {
                capture(&list)
            };
            let mut nonzero = 0;
            for y in 0_i32..64 {
                for x in 0_i32..64 {
                    let sx = x - dx as i32;
                    let sy = y - dy as i32;
                    let expected = if (0..64).contains(&sx) && (0..64).contains(&sy) {
                        (f32::from(source[(sy * 64 + sx) as usize * 4 + 3]) * alpha).round() as u8
                    } else {
                        0
                    };
                    nonzero += usize::from(expected != 0);
                    assert_eq!(
                        pixels[(y * 64 + x) as usize * 4 + 3],
                        expected,
                        "{x},{y} fade={fade} end={at_end}"
                    );
                }
            }
            assert_eq!(nonzero, 64);
        }
    }
}

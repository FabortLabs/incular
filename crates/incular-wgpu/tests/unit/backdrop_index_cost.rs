//! Production planner parity with the linear fallback and actual index
//! candidate lengths. Each scene has 10,000 rectangles with sparse or dense
//! panels and original painter ordering.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
use super::*;
use incular_core::time::Instant;

fn batches(panels: usize, dense: bool, merged: bool) -> Vec<DrawBatch> {
    let mut b = Vec::new();
    for i in 0..10_000 {
        let (x, y) = if dense {
            (40., 40.)
        } else {
            ((i % 100) as f32 * 20., (i / 100) as f32 * 20.)
        };
        let rect = Rect::from_origin_size(Offset::new(x, y), Size::new(16., 16.));
        let clip = ClipState::Rect(ClipRect::hard(rect));
        let instance = RectangleInstance {
            rect,
            color: Color::rgba((i % 255) as u8, 90, 128, 255),
        };
        if merged {
            append_rectangle(&mut b, ClipState::Unbounded, instance, 1.);
        } else {
            b.push(DrawBatch::Rectangles {
                clip,
                instances: crate::batch_vecs::rectangles(instance),
                bounds: BatchBounds::new([x, y, x + 16., y + 16.], 0),
            });
        }
    }
    for i in 0..panels {
        let (x, y) = if dense {
            (32, 32)
        } else {
            (((i * 7) % 99 * 20) as u32, ((i * 13) % 99 * 20) as u32)
        };
        let input = PixelRect {
            x,
            y,
            width: 32,
            height: 32,
        };
        b.push(DrawBatch::Backdrop {
            layer: incular_painting::LayerId::canvas_group(i as u32),
            sample: incular_painting::BackdropSample::Capture,
            op: BackdropOp::Blur(PlacedGaussian {
                blur: GaussianBlur::new(2., 2.),
                axes: None,
            }),
            region: BackdropRegion {
                output: input,
                input,
            },
            group: None,
        });
    }
    b
}

#[test]
#[ignore = "explicit planner work measurement; run with --include-ignored"]
fn ordered_backdrop_prefix_cost() {
    let Some(gpu) = (match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(g) => Some(g),
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {e}");
            None
        }
        Err(e) => panic!("GPU required: {e}"),
    }) else {
        return;
    };
    for (dense, merged) in [(false, false), (false, true), (true, false)] {
        for panels in [0, 1, 16, 64] {
            let b = batches(panels, dense, merged);
            let mut time = Vec::new();
            for _ in 0..3 {
                let linear_start = Instant::now();
                let expected =
                    gpu.plan_backdrops_inner(&b, 1., 2048, 2048, wgpu::Color::TRANSPARENT, false);
                let linear_us = linear_start.elapsed().as_micros();
                let t = Instant::now();
                let plans = gpu.plan_backdrops(&b, 1., 2048, 2048, wgpu::Color::TRANSPARENT);
                time.push(t.elapsed().as_micros());
                assert_eq!(plans.len(), panels);
                for (actual, old) in plans.iter().zip(&expected) {
                    assert_eq!(
                        (
                            actual.signature,
                            actual.reuse,
                            actual.capture,
                            actual.release
                        ),
                        (old.signature, old.reuse, old.capture, old.release)
                    );
                    match (&actual.footprint, &old.footprint) {
                        (Some(a), Some(b)) => {
                            assert_eq!(a.space, b.space);
                            assert_eq!(a.draws, b.draws);
                        }
                        (None, None) => {}
                        _ => panic!("different footprint eligibility"),
                    }
                }
                // Exercise the same index and query as the planner directly;
                // do not add counters to production code just for this test.
                if panels > 0 {
                    let last = b.len() - 1;
                    let source_index = SourceIndex::build(&b[..last], 1., 2048, 2048, panels);
                    if dense || panels == 1 {
                        assert!(source_index.is_none(), "dense/single-reader fallback");
                    } else {
                        let index = source_index.expect("sparse scene indexes");
                        let mut candidates = Vec::new();
                        let mut candidate_count = 0;
                        for (end, batch) in b.iter().enumerate() {
                            if let DrawBatch::Backdrop { region, .. } = batch {
                                assert!(index.candidates(region.input, end, &mut candidates));
                                candidate_count += candidates.len();
                            }
                        }
                        assert!(candidate_count < 10_000 * panels / 4);
                        eprintln!("planner candidates={candidate_count}");
                    }
                }
                eprintln!(
                    "planner dense={dense} merged={merged} panels={panels} time_us={} paired_linear_us={linear_us}",
                    time.last().unwrap()
                );
            }
        }
    }
}

#[test]
fn indexed_signatures_match_linear_real_capture_after_source_edits() {
    let Some(mut indexed) = (match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(g) => Some(g),
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {e}");
            None
        }
        Err(e) => panic!("GPU required: {e}"),
    }) else {
        return;
    };
    let mut linear = pollster::block_on(WgpuRenderer::new_headless_with_shared(
        indexed.shared_context(),
    ))
    .unwrap();
    indexed.resize(PhysicalSize::new(512, 512));
    linear.resize(PhysicalSize::new(512, 512));
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let keys: Vec<_> = (0..8)
        .map(|_| incular_painting::BackdropKey::new())
        .collect();
    let mut engine = incular_text::TextEngine::new();
    let run = engine
        .layout(
            "Backdrop",
            &incular_text::TextStyle::default(),
            None,
            incular_text::TextAlign::Start,
        )
        .lines[0]
        .runs[0]
        .clone();
    let scene = |epoch: usize, panels: std::ops::Range<usize>| {
        let mut list = DisplayList::new();
        for i in 0..400 {
            let x = (i % 20) as f32 * 14.;
            let y = (i / 20) as f32 * 14.;
            let x = if i == 21 && epoch > 0 { x + 4. } else { x };
            let color = if i == 21 && epoch > 0 {
                Color::rgba(15, 220, 90, 230)
            } else {
                Color::rgba((i * 17 % 255) as u8, 70, 90, 255)
            };
            list.push(PaintCommand::Rect {
                rect: rect(x, y, 12., 12.),
                color,
            });
        }
        list.push(PaintCommand::RRect {
            rrect: RRect::new(
                rect(24., 24., 18., 18.),
                incular_painting::CornerRadii::uniform(4.),
            ),
            brush: incular_painting::Brush::Solid(Color::rgba(190, 40, 15, 145)),
        });
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(18.5, 39.)),
        });
        list.push(PaintCommand::GlyphRun {
            run: run.clone(),
            color: Color::WHITE,
        });
        list.push(PaintCommand::PopTransform);
        for i in panels {
            let panel = rect(
                14. + (i % 4) as f32 * 67.,
                14. + (i / 4) as f32 * 67.,
                20.,
                18.,
            );
            list.push(PaintCommand::PushClip { rect: panel });
            list.push(PaintCommand::PushBackdropFilter {
                layer: incular_painting::LayerId::canvas_group(i as u32 + 1),
                effect: std::sync::Arc::new(GaussianBlur::uniform(2.).into()),
                blend_mode: BlendMode::SrcOver,
                enabled: true,
                stage: None,
                backdrop_key: Some(keys[i / 2]),
                generation: 0,
                bounds: panel,
            });
            list.push(PaintCommand::PopEffect);
            list.push(PaintCommand::PopClip);
        }
        list
    };
    fn capture(gpu: &mut WgpuRenderer, list: &DisplayList, scale: f64) -> crate::CapturedFrame {
        gpu.request_capture();
        assert!(matches!(
            gpu.render(list, scale).unwrap(),
            crate::FrameOutcome::Presented(_)
        ));
        gpu.take_capture().unwrap().unwrap()
    }
    for (epoch, scale) in [(0, 1.), (1, 1.), (1, 1.5), (0, 1.5)] {
        let a = capture(&mut indexed, &scene(epoch, 0..16), scale);
        // A two-reader frame always takes the ordinary linear path. These
        // panels are isolated by >40 logical pixels (well past the blur
        // extent); panels sharing a capture key stay in their original
        // pair. Assemble the independent full-frame oracle from the base
        // picture and each pair, including a conservative 2-pixel fringe.
        let mut expected = capture(&mut linear, &scene(epoch, 0..0), scale);
        for pair in 0..8 {
            let pixels = capture(&mut linear, &scene(epoch, pair * 2..pair * 2 + 2), scale);
            for i in pair * 2..pair * 2 + 2 {
                let x = 14. + (i % 4) as f64 * 67.;
                let y = 14. + (i / 4) as f64 * 67.;
                let left = ((x * scale).floor() as usize).saturating_sub(2);
                let top = ((y * scale).floor() as usize).saturating_sub(2);
                let right = (((x + 20.) * scale).ceil() as usize + 2).min(a.width as usize);
                let bottom = (((y + 18.) * scale).ceil() as usize + 2).min(a.height as usize);
                for row in top..bottom {
                    let start = (row * a.width as usize + left) * 4;
                    let end = (row * a.width as usize + right) * 4;
                    expected.rgba8[start..end].copy_from_slice(&pixels.rgba8[start..end]);
                }
            }
        }
        assert!(
            a.rgba8 == expected.rgba8,
            "indexed readback differs at epoch {epoch}, scale {scale}, first byte {:?}",
            a.rgba8
                .iter()
                .zip(&expected.rgba8)
                .position(|(a, b)| a != b)
        );
    }
}

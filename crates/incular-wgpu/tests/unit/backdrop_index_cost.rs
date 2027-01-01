//! Production planner: count actual footprint batch visits, independent of
//! GPU clock and shader cost. Each scene has 10,000 separate rectangle
//! batches, a sparse or dense set of backdrop panels and original ordering.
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
            let mut expected = None;
            for _ in 0..3 {
                SOURCE_INSPECTIONS.with(|count| count.set(0));
                RECT_INSPECTIONS.with(|count| count.set(0));
                GROUP_INSPECTIONS.with(|count| count.set(0));
                ACCEPTED_STAMPS.with(|count| count.set(0));
                let t = Instant::now();
                let plans = gpu.plan_backdrops(&b, 1., 2048, 2048, wgpu::Color::TRANSPARENT);
                time.push(t.elapsed().as_micros());
                let signatures: Vec<_> = plans
                    .iter()
                    .map(|p| (p.signature, p.reuse, p.capture, p.release))
                    .collect();
                if let Some(old) = &expected {
                    assert_eq!(&signatures, old);
                } else {
                    expected = Some(signatures);
                }
                assert_eq!(plans.len(), panels);
                eprintln!(
                    "planner dense={dense} merged={merged} panels={panels} batches={} rects={} groups={} stamps={} time_us={}",
                    SOURCE_INSPECTIONS.with(|c| c.get()),
                    RECT_INSPECTIONS.with(|c| c.get()),
                    GROUP_INSPECTIONS.with(|c| c.get()),
                    ACCEPTED_STAMPS.with(|c| c.get()),
                    time.last().unwrap()
                );
            }
        }
    }
}

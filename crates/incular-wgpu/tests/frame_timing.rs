//! A frame's CPU phases (`RenderStats::prepare_us`, `encode_us`,
//! `submit_us`) are disjoint: DevTools adds them into the frame's renderer
//! time, so no microsecond may count twice.
#![cfg(not(target_arch = "wasm32"))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{Brush, DisplayList, LayerTree, PaintCommand, RRect};
use incular_wgpu::{FrameOutcome, WgpuRenderer};

#[test]
fn frame_phases_add_up_to_at_most_the_frame() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for frame timing: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    gpu.resize(PhysicalSize::new(800, 600));
    for frame in 0..8_u8 {
        let mut list = DisplayList::new();
        for index in 0..400_u16 {
            let x = f32::from(index % 20) * 40.;
            let y = f32::from(index / 20) * 30.;
            list.push(PaintCommand::RRect {
                rrect: RRect::uniform(
                    Rect::from_origin_size(Offset::new(x, y), Size::new(36., 26.)),
                    6.,
                ),
                brush: Brush::Solid(Color::rgba(frame.wrapping_mul(30), 80, 160, 255)),
            });
        }
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
        let mut tree = LayerTree::new();
        let picture = tree.create_picture(list, bounds);
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree.flatten();
        let started = std::time::Instant::now();
        let FrameOutcome::Presented(stats) = gpu.render(&scene, 1.).unwrap() else {
            panic!("frame {frame} presents");
        };
        let wall = started.elapsed().as_micros();
        let phases = u128::from(stats.prepare_us)
            + u128::from(stats.encode_us)
            + u128::from(stats.submit_us);
        assert!(
            phases <= wall,
            "frame {frame}: prepare {} + encode {} + submit {} µs exceed the {wall} µs render",
            stats.prepare_us,
            stats.encode_us,
            stats.submit_us,
        );
    }
}

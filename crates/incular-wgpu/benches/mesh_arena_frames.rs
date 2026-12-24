//! Fixed-count capture benchmark: fresh path identities, one in eight
//! replaced, and warm identities. Bound residency even on the cold run.
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Brush, DisplayList, FillRule, LayerTree, PaintCommand, Path};
use incular_wgpu::WgpuRenderer;
use std::{sync::Arc, time::Instant};

fn icon(i: usize, phase: f32) -> Arc<Path> {
    let x = (i % 16 * 12) as f32;
    let y = (i / 16 * 12) as f32;
    let mut path = Path::builder();
    path.move_to(Offset::new(x + 1., y + 1.))
        .line_to(Offset::new(x + 11., y + 1.))
        .line_to(Offset::new(x + 11., y + 10.))
        .line_to(Offset::new(x + 6. + phase, y + 6.))
        .line_to(Offset::new(x + 1., y + 10.))
        .close();
    Arc::new(path.build())
}

fn main() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU for mesh arenas: {error}");
            return;
        }
        Err(error) => panic!("Required GPU: {error}"),
    };
    let mut icons: Vec<_> = (0..256).map(|i| icon(i, 0.)).collect();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(192., 192.));
    for (name, stride) in [("cold", 1), ("mixed", 8), ("warm", 0)] {
        let mut samples = Vec::new();
        let mut uploads = 0;
        let mut allocations = 0;
        let mut binds = 0;
        // Shapes no other case has drawn: the renderer still has the
        // meshes of those.
        let shift = stride as f32 * 0.000_5;
        for frame in 0..33 {
            let mut list = DisplayList::new();
            for (i, path) in icons.iter_mut().enumerate() {
                if stride > 0 && i % stride == 0 {
                    *path = icon(i, (frame + 1) as f32 * 0.01 + shift);
                }
                list.push(PaintCommand::FillPath {
                    path: path.clone(),
                    brush: Brush::Solid(Color::rgba(96, 64, 255, 255)),
                    fill_rule: FillRule::NonZero,
                });
            }
            let mut tree = LayerTree::new();
            let root = tree.create_transform(Transform::IDENTITY);
            let picture = tree.create_picture(list, bounds);
            tree.set_children(root, vec![picture]);
            tree.set_root(root);
            let scene = tree
                .record_offset_layer_for_image(root, bounds, 1.)
                .unwrap();
            let before = gpu.counters();
            let now = Instant::now();
            gpu.capture_layer_image(&scene).unwrap();
            if frame > 0 {
                samples.push(now.elapsed());
                let after = gpu.counters();
                uploads += after.path_gpu_uploads - before.path_gpu_uploads;
                allocations += after.path_buffer_allocations - before.path_buffer_allocations;
                binds += after.path_vertex_buffer_binds - before.path_vertex_buffer_binds
                    + after.path_index_buffer_binds
                    - before.path_index_buffer_binds;
            }
        }
        samples.sort_unstable();
        let expected = 256_usize.checked_div(stride).unwrap_or(0);
        assert_eq!(uploads, 32 * expected as u64);
        println!(
            "{name}: median {:?}, {expected} uploads/frame, {allocations} physical allocations and {binds} mesh binds over 32 frames",
            samples[16],
        );
    }
}

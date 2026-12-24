//! Read back alternating row colors while a reversed viewport has open ends.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomScrollView, Directionality, RepaintBoundary, ScrollController, Sliver,
    SliverChildBuilderDelegate, SliverFixedExtentList, Widget, internal::WidgetTree,
};

#[test]
fn reversed_open_ends_keep_every_row_in_its_pixel_band() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut gpu = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for reversed sliver readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };

    const WIDTH: usize = 100;
    const HEIGHT: usize = 200;
    const SIZE: Size = Size {
        width: WIDTH as f32,
        height: HEIGHT as f32,
    };
    const RGBA: [[[u8; 4]; 2]; 2] = [
        [[255, 0, 0, 255], [0, 255, 0, 255]],
        [[0, 0, 255, 255], [0, 255, 255, 255]],
    ];
    let scroll = ScrollController::new();
    let slivers = [8, 5].into_iter().enumerate().map(|(side, limit)| {
        let delegate = SliverChildBuilderDelegate::new(move |index| {
            (index < limit).then(|| {
                let [r, g, b, a] = RGBA[side][index % 2];
                Widget::box_(Size::new(40., HEIGHT as f32), Color::rgba(r, g, b, a))
            })
        });
        Box::new(SliverFixedExtentList::delegate(40., delegate)) as Box<dyn Sliver>
    });
    let viewport = CustomScrollView::new(slivers)
        .controller(scroll.clone())
        .scroll_direction(Axis::Horizontal)
        .center(1)
        .cache_extent(20.);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(RepaintBoundary::new(Directionality::new(TextDirection::Rtl, viewport)).into())
        .unwrap();

    for (index, offset) in [0., -315., 85., 0., -315.].into_iter().enumerate() {
        if index != 0 {
            assert!(scroll.jump_to(offset));
        }
        tree.layout(Constraints::tight(SIZE)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        tree.verify_invariants().unwrap();
        let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let frame = gpu.capture_layer_image(&scene).unwrap();
        assert_eq!(
            (frame.width as usize, frame.height as usize),
            (WIDTH, HEIGHT)
        );
        for (i, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % WIDTH, i / WIDTH);
            let logical = WIDTH as f32 - (x as f32 + 0.5) + offset;
            let side = usize::from(logical >= 0.);
            let index = (logical.abs() / 40.).floor() as usize;
            assert_eq!(*pixel, RGBA[side][index % 2], "offset {offset}: ({x}, {y})");
        }
    }
}

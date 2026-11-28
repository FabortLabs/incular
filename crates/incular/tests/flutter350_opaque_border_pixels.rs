#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Border, BorderRadius, BorderSide, BoxDecoration, Center, CircleBorder, ColoredBox,
    DecoratedBox, DecoratedShapeBox, RepaintBoundary, ShapeDecoration, SizedBox, Widget,
    internal::WidgetTree,
};

const BACKGROUND: Color = Color::from_argb32(0xffffab40);

fn widget(circle: bool, color: Color) -> Widget {
    let side = BorderSide::solid(color, 12.);
    let child = SizedBox::square(48.);
    let body: Widget = if circle {
        DecoratedShapeBox::new(
            ShapeDecoration::new(CircleBorder::new(side)).color(Color::BLACK),
            child,
        )
        .into()
    } else {
        DecoratedBox::new(child)
            .decoration(
                BoxDecoration::new()
                    .color(Color::BLACK)
                    .border(Border::all(side))
                    .border_radius(BorderRadius::circular(18.)),
            )
            .into()
    };
    RepaintBoundary::new(ColoredBox::new(BACKGROUND, Center::new(body))).into()
}

#[test]
fn rounded_opaque_borders_do_not_leak_black_underfill_into_the_outer_edge() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for border readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(widget(false, Color::WHITE)).unwrap();
    for circle in [false, true] {
        let colors = [Color::WHITE, Color::rgba(255, 255, 255, 254)];
        let [opaque, nearly] = colors.map(|color| {
            tree.update(boundary, widget(circle, color)).unwrap();
            tree.layout(Constraints::tight(Size::new(80., 80.)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let _ = tree.paint();
            let scene = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            let pixels = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((pixels.width, pixels.height), (80, 80));
            pixels.rgba8
        });
        let pixel = |data: &[u8], x: usize, y: usize| {
            let start = (y * 80 + x) * 4;
            <[u8; 4]>::try_from(&data[start..start + 4]).unwrap()
        };
        assert_eq!(pixel(&opaque, 16, 16), [255, 171, 64, 255]);
        assert_eq!(pixel(&opaque, 40, 17), [255; 4]);
        assert_eq!(pixel(&opaque, 40, 40), [0, 0, 0, 255]);
        assert_eq!(pixel(&nearly, 40, 40), [0, 0, 0, 255]);
        let (x, y) = if circle { (22, 23) } else { (21, 21) };
        let white_edge = pixel(&opaque, x, y);
        let dark_edge = pixel(&nearly, x, y);
        eprintln!("circle={circle} case=({x},{y}) opaque={white_edge:?} near={dark_edge:?}");
        assert_eq!(white_edge[0], 255, "only white and gold contribute");
        assert_eq!(white_edge[3], 255);
        assert_eq!(dark_edge[3], 255);
        assert!(
            u16::from(white_edge[1]) > u16::from(dark_edge[1]) + 10
                && u16::from(white_edge[2]) > u16::from(dark_edge[2]) + 5,
            "the nearly opaque border intentionally leaves the full background fill"
        );
    }
}

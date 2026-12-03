//! Actual WGPU readback of mounted directional DecoratedBox painter changes.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderDirectional, BorderRadiusDirectional, BorderSide, BoxDecoration, DecoratedBox,
    Directionality, Radius, RepaintBoundary, Widget, internal::WidgetTree,
};

#[test]
fn retained_directional_decorations_move_only_their_intended_paint() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    let size = Size::new(60., 40.);
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const CLEAR: [u8; 4] = [0; 4];
    let scene = |kind, direction| {
        let blue = BoxDecoration::new().color(Color::rgba(0, 0, 255, 255));
        let decoration = match kind {
            0 => blue,
            1 => blue.directional_border_radius(BorderRadiusDirectional {
                top_start: Radius::elliptical(16., 8.),
                ..BorderRadiusDirectional::ZERO
            }),
            2 => blue.directional_border(BorderDirectional {
                start: BorderSide::solid(Color::rgba(0, 255, 0, 255), 3.),
                ..BorderDirectional::default()
            }),
            _ => unreachable!(),
        };
        let child = Widget::from(DecoratedBox::empty().decoration(decoration)).with_key("box");
        Widget::from(RepaintBoundary::new(Directionality::new(direction, child)))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(0, TextDirection::Ltr)).unwrap();
    let mut mounted = None;
    for (kind, direction, expected) in [
        (0, TextDirection::Ltr, [BLUE; 6]),
        (1, TextDirection::Ltr, [CLEAR, BLUE, BLUE, BLUE, BLUE, BLUE]),
        (1, TextDirection::Rtl, [BLUE, CLEAR, BLUE, BLUE, BLUE, BLUE]),
        (
            2,
            TextDirection::Rtl,
            [BLUE, GREEN, BLUE, GREEN, BLUE, BLUE],
        ),
        (
            2,
            TextDirection::Ltr,
            [GREEN, BLUE, GREEN, BLUE, BLUE, BLUE],
        ),
        (0, TextDirection::Ltr, [BLUE; 6]),
    ] {
        tree.update(root, scene(kind, direction)).unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        let id = tree.element_with_key(&"box".into()).unwrap();
        let ids = (id, tree.render_id(id).unwrap());
        assert_eq!(*mounted.get_or_insert(ids), ids);
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let image = renderer
            .capture_layer_image(&tree.record_repaint_boundary_for_image(root, 1.).unwrap())
            .unwrap();
        assert_eq!((image.width, image.height), (60, 40));
        for ((x, y), color) in [(1, 1), (58, 1), (1, 20), (58, 20), (4, 20), (55, 20)]
            .into_iter()
            .zip(expected)
        {
            let start = (y * 60 + x) * 4;
            assert_eq!(
                image.rgba8[start..start + 4],
                color,
                "kind {kind}, {direction:?}, pixel ({x}, {y})"
            );
        }
    }
}

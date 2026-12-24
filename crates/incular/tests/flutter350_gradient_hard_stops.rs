//! Production WGPU samples at paired Flutter hard-stop coordinates.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, DisplayList, FillRule, GradientStop, GradientStops, LayerTree, LinearGradient,
    PaintCommand, Path, RRect, TileMode,
};
use incular_wgpu::WgpuRenderer;

const BLACK: Color = Color::from_argb32(0xbf000000);
const YELLOW: Color = Color::from_argb32(0xbfffff00);
const CYAN: Color = Color::from_argb32(0xbf00ffff);
const MAGENTA: Color = Color::from_argb32(0xbfff00ff);

fn brush<const N: usize>(
    start: f32,
    end: f32,
    transition: [(f32, Color); N],
    tile_mode: TileMode,
) -> Brush {
    let stops = GradientStops::new(
        transition
            .into_iter()
            .map(|(offset, color)| GradientStop { offset, color })
            .collect(),
    );
    let mut gradient = LinearGradient::new(Offset::new(start, 0.), Offset::new(end, 0.), stops);
    gradient.tile_mode = tile_mode;
    Brush::LinearGradient(Arc::new(gradient))
}

fn rect(top: f32) -> Rect {
    Rect::from_origin_size(Offset::new(0., top), Size::new(26., 8.))
}

fn color_bytes(color: Color) -> [u8; 4] {
    [color.red, color.green, color.blue, color.alpha]
}

#[test]
fn hard_gradient_edges_choose_the_right_hand_stop_without_smearing() {
    let mut list = DisplayList::new();
    let abrupt = brush(
        0.5,
        12.5,
        [(0.25, BLACK), (0.25, YELLOW), (0.75, YELLOW), (0.75, BLACK)],
        TileMode::Repeated,
    );
    list.push(PaintCommand::RRect {
        rrect: RRect::uniform(rect(0.), 0.),
        brush: abrupt.clone(),
    });
    list.push(PaintCommand::RRect {
        rrect: RRect::uniform(rect(8.), 2.),
        brush: abrupt.clone(),
    });
    let mut path = Path::builder();
    path.move_to(Offset::new(0., 16.))
        .line_to(Offset::new(26., 16.))
        .line_to(Offset::new(26., 24.))
        .line_to(Offset::new(0., 24.))
        .close();
    list.push(PaintCommand::FillPath {
        path: Arc::new(path.build()),
        brush: abrupt,
        fill_rule: FillRule::NonZero,
    });
    list.push(PaintCommand::RRect {
        rrect: RRect::uniform(rect(24.), 0.),
        brush: brush(
            -1999.5,
            2000.5,
            [
                (0., BLACK),
                (0.5, BLACK),
                (0.5, CYAN),
                (0.5005, CYAN),
                (0.5005, MAGENTA),
                (1., MAGENTA),
            ],
            TileMode::Clamp,
        ),
    });
    for (top, start, end, stops) in [
        (32., 3.5, 15.5, [(0., BLACK), (0., YELLOW), (1., YELLOW)]),
        (40., 3.5, 15.5, [(0., BLACK), (1., BLACK), (1., YELLOW)]),
        (
            48.,
            0.5,
            12.5,
            [(0.25, BLACK), (0.25, YELLOW), (0.75, YELLOW)],
        ),
    ] {
        list.push(PaintCommand::RRect {
            rrect: RRect::uniform(rect(top), 0.),
            brush: brush(start, end, stops, TileMode::Clamp),
        });
    }
    let area = Rect::from_origin_size(Offset::ZERO, Size::new(26., 56.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, area);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree.record_offset_layer_for_image(root, area, 1.).unwrap();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let shared = renderer.shared_context();
    let before = shared.diagnostics();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    let after = shared.diagnostics();
    assert_eq!(
        after.shared_gradient_resources - before.shared_gradient_resources,
        5
    );
    // The three shapes share one four-stop upload; the six-stop gradient
    // gets its own, plus three three-stop endpoint tables. Account
    // for actual two-row RGBA8 textures.
    assert_eq!(
        after.shared_gradient_texel_bytes - before.shared_gradient_texel_bytes,
        (5 + 7 + 3 * 4) * 2 * 4
    );
    let sample = |x: usize, y: usize| {
        let start = (y * frame.width as usize + x) * 4;
        <[u8; 4]>::try_from(&frame.rgba8[start..start + 4]).unwrap()
    };
    let samples = [2, 3, 4, 8, 9, 10, 14, 15, 16, 20, 21, 22];
    let expected = [
        BLACK, YELLOW, YELLOW, YELLOW, BLACK, BLACK, BLACK, YELLOW, YELLOW, YELLOW, BLACK, BLACK,
    ]
    .map(color_bytes);
    for row in [4, 12, 20] {
        assert_eq!(samples.map(|x| sample(x, row)), expected, "row {row}");
    }
    assert_eq!(
        [0, 1, 2, 3].map(|x| sample(x, 28)),
        [CYAN, CYAN, MAGENTA, MAGENTA].map(color_bytes)
    );
    for (y, xs) in [(36, [2, 3, 4]), (44, [14, 15, 16]), (52, [2, 3, 4])] {
        assert_eq!(
            xs.map(|x| sample(x, y)),
            [BLACK, YELLOW, YELLOW].map(color_bytes),
            "row {y}"
        );
    }
}

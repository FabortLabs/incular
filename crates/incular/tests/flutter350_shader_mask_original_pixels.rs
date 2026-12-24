//! Full mounted WGPU captures of the pinned ShaderMask position goldens.
#![cfg(all(any(target_os = "linux", target_os = "windows"), feature = "vulkan"))]

use std::{cell::RefCell, rc::Rc};

use incular_config::{Alignment, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{Brush, GradientStops, TileMode};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, BoxRadialGradient, Container, RepaintBoundary, ShaderCallback, ShaderMask,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const LOCAL: Size = Size {
    width: 100.,
    height: 100.,
};

#[test]
fn the_original_mirrored_shader_mask_follows_its_local_aligned_box() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let shader = ShaderCallback::new({
        let requests = requests.clone();
        let mut gradient = BoxRadialGradient::new(GradientStops::even(&[
            Color::from_argb32(0xffff0000),
            Color::from_argb32(0xff00ff00),
        ]))
        .radius(0.05);
        gradient.tile_mode = TileMode::Mirror;
        move |bounds| {
            requests.borrow_mut().push(bounds);
            Brush::from(gradient.create_shader(bounds, None).unwrap())
        }
    });
    let scene = |alignment| {
        let child = Container::new()
            .width(100.)
            .height(100.)
            .color(Color::WHITE);
        let mask = ShaderMask::new(shader.clone(), child);
        let boundary =
            incular_widgets::Widget::from(RepaintBoundary::new(Align::new(alignment, mask)))
                .with_key("shader screenshot boundary");
        Container::new()
            .width(400.)
            .height(400.)
            .color(Color::WHITE)
            .child(boundary)
            .into()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Alignment::BOTTOM_RIGHT)).unwrap();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let key = Key::from("shader screenshot boundary");
    let mut retained = None;
    let mut crops = Vec::new();
    for (name, alignment, (left, top)) in [
        ("bottom_right", Alignment::BOTTOM_RIGHT, (700, 500)),
        ("top_left", Alignment::TOP_LEFT, (0, 0)),
    ] {
        tree.update(root, scene(alignment)).unwrap();
        tree.layout(Constraints::tight(VIEW)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let boundary = tree.element_with_key(&key).unwrap();
        if let Some(previous) = retained {
            assert_eq!(boundary, previous);
        }
        retained = Some(boundary);
        let image = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&image).unwrap();
        assert_eq!((frame.width, frame.height), (800, 600));
        if let Some(directory) = std::env::var_os("INCULAR_SHADER_MASK_CAPTURE_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::write(directory.join(format!("incular_{name}.rgba")), &frame.rgba8).unwrap();
        }
        let mut crop = Vec::new();
        for (i, px) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 800, i / 800);
            if (left..left + 100).contains(&x) && (top..top + 100).contains(&y) {
                assert_eq!(px[3], 255, "({x}, {y})");
                crop.extend_from_slice(px);
            } else {
                assert_eq!(*px, [0, 0, 0, 0], "paint leaked at ({x}, {y})");
            }
        }
        assert_eq!(crop.len(), 100 * 100 * 4);
        crops.push(crop);
        tree.verify_invariants().unwrap();
    }
    assert_eq!(
        crops[0], crops[1],
        "integer placement must not change the shader"
    );
    for (x, y, expected) in [
        (0, 0, [254, 0, 0, 255]),
        (93, 17, [35, 219, 0, 255]),
        (50, 50, [219, 36, 0, 255]),
        (51, 50, [175, 81, 0, 255]),
        (50, 51, [174, 81, 0, 255]),
        (25, 25, [18, 237, 0, 255]),
    ] {
        let i = (y * 100 + x) * 4;
        let actual = &crops[0][i..i + 4];
        // A graphics card may round an exact half the other way.
        assert!(
            actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
            "local mask pixel ({x}, {y}): {actual:?} vs {expected:?}"
        );
    }
    assert_eq!(
        *requests.borrow(),
        [Rect::from_origin_size(Offset::ZERO, LOCAL)]
    );
}

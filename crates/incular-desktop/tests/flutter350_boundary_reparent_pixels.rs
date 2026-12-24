#![cfg(target_os = "linux")]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    GlobalKey, Padding, RepaintBoundary, Stack, Widget,
    internal::{ElementId, WidgetTree},
};

const VIEW: Size = Size {
    width: 120.,
    height: 120.,
};
const SIDE: u32 = 16;

fn capture(renderer: &mut WgpuRenderer, tree: &mut WidgetTree, frame: ElementId) -> Vec<u8> {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.try_paint().unwrap();
    let record = tree.record_repaint_boundary_for_image(frame, 1.).unwrap();
    let image = renderer.capture_layer_image(&record).unwrap();
    assert_eq!((image.width, image.height), (120, 120));
    image.rgba8
}

fn check(pixels: &[u8], origin: u32, expected: [u8; 4]) {
    for (index, actual) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = ((index % 120) as u32, (index / 120) as u32);
        let in_box = (origin..origin + SIDE).contains(&x) && (origin..origin + SIDE).contains(&y);
        assert_eq!(
            *actual,
            if in_box { expected } else { [0; 4] },
            "pixel ({x}, {y})"
        );
    }
}

#[test]
fn a_pending_boundary_refresh_survives_reparenting_without_stale_pixels() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for boundary reparenting: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };

    let key = GlobalKey::new();
    let scene = |padding, color| {
        let child = Widget::from(RepaintBoundary::new(Widget::box_(
            Size::new(SIDE as f32, SIDE as f32),
            color,
        )))
        .with_key(key);
        let child = if padding {
            Widget::from(Padding::new(EdgeInsets::all(50.), child))
        } else {
            child
        };
        RepaintBoundary::new(Stack::new([child])).into()
    };
    let mut tree = WidgetTree::new();
    let frame = tree
        .mount(scene(false, Color::rgba(20, 30, 220, 255)))
        .unwrap();
    check(
        &capture(&mut renderer, &mut tree, frame),
        0,
        [20, 30, 220, 255],
    );
    let inner = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(inner).unwrap();
    let layer = tree.render_compositing_layer(inner).unwrap();

    for (padding, rgba) in [(true, [220, 30, 40, 255]), (false, [30, 210, 60, 255])] {
        tree.mark_composited_layer_update(inner).unwrap();
        assert_eq!(
            tree.render_needs_composited_layer_update(render),
            Some(true)
        );
        tree.update(
            frame,
            scene(padding, Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3])),
        )
        .unwrap();
        check(
            &capture(&mut renderer, &mut tree, frame),
            if padding { 50 } else { 0 },
            rgba,
        );
        assert_eq!(tree.element_with_key(&key.into()), Some(inner));
        assert_eq!(tree.render_id(inner), Some(render));
        assert_eq!(tree.render_compositing_layer(inner), Some(layer));
        assert_eq!(
            tree.render_needs_composited_layer_update(render),
            Some(false)
        );
    }
}

#[test]
fn painting_a_boundary_with_no_explicit_composite_step_produces_the_same_pixels() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for implicit boundary preparation: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let color = Color::rgba(200, 180, 20, 255);
    let frame = tree
        .mount(
            RepaintBoundary::new(Stack::new([Widget::from(Padding::new(
                EdgeInsets::all(20.),
                Widget::box_(Size::new(SIDE as f32, SIDE as f32), color),
            ))]))
            .into(),
        )
        .unwrap();

    let implicit = capture(&mut renderer, &mut tree, frame);
    check(&implicit, 20, [200, 180, 20, 255]);
    let layer = tree.render_compositing_layer(frame).unwrap();
    let render = tree.render_id(frame).unwrap();
    tree.mark_composited_layer_update(frame).unwrap();
    tree.update_compositor(incular_core::time::Instant::now())
        .unwrap();
    let after = capture(&mut renderer, &mut tree, frame);
    assert_eq!(after, implicit);
    assert_eq!(tree.render_compositing_layer(frame), Some(layer));
    assert_eq!(
        tree.render_needs_composited_layer_update(render),
        Some(false)
    );
}

#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    AnimatedContainer, BoxDecoration, RepaintBoundary, Widget, internal::WidgetTree,
};

#[test]
fn a_childless_animated_container_fills_every_pixel_without_an_edge() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for AnimatedContainer fill: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let key = incular_widgets::internal::Key::from("animated fill");
    let frame = |color| {
        let animated = AnimatedContainer::new(Duration::from_millis(200))
            .decoration(BoxDecoration::new().color(color));
        RepaintBoundary::new(Widget::from(animated).with_key(key.clone())).into()
    };
    let green = Color::rgba(0, 255, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(frame(green)).unwrap();
    let base = Instant::now();
    let size = Size::new(800., 600.);
    let lay_out = |tree: &mut WidgetTree, millis| {
        tree.update_compositor(base + Duration::from_millis(millis))
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        tree.try_paint().unwrap();
    };
    let mut filled = |tree: &mut WidgetTree, expected: [u8; 4]| {
        let record = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&record).unwrap();
        assert_eq!((pixels.width, pixels.height), (800, 600));
        if let Some(pixel) = pixels
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .position(|color| *color != expected)
        {
            assert_eq!(
                &pixels.rgba8[pixel * 4..][..4],
                &expected,
                "wrong fill at ({}, {})",
                pixel % 800,
                pixel / 800,
            );
        }
    };

    lay_out(&mut tree, 0);
    let element = tree.element_with_key(&key).unwrap();
    let render = tree.render_id(element).unwrap();
    filled(&mut tree, [0, 255, 0, 255]);
    tree.update(boundary, frame(blue)).unwrap();
    lay_out(&mut tree, 0);
    lay_out(&mut tree, 0);
    filled(&mut tree, [0, 255, 0, 255]);
    for (millis, color) in [(100, [0, 128, 128, 255]), (1000, [0, 0, 255, 255])] {
        lay_out(&mut tree, millis);
        assert_eq!(tree.element_with_key(&key), Some(element));
        assert_eq!(tree.render_id(element), Some(render));
        assert_eq!(tree.render_size(render), Some(size));
        filled(&mut tree, color);
    }
    tree.verify_invariants().unwrap();
}

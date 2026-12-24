//! Actual wgpu captures of a visible boundary around a transparent sliver.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_animation::AnimationController;
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, CustomScrollView, Directionality, RepaintBoundary, SizedBox, Sliver,
    SliverFadeTransition, SliverOpacity, SliverToBoxAdapter, Stack, StackFit, TextDirection,
    Widget,
    internal::{Key, WidgetTree},
};
use std::time::Duration;

fn headless_gpu() -> Option<WgpuRenderer> {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    Some(match io.block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for sliver opacity readback: {error}");
            return None;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    })
}

fn compare(animated: bool) {
    let Some(mut gpu) = headless_gpu() else {
        return;
    };
    let alpha = AnimationController::new(Duration::from_secs(1));
    let key = Key::from("retained sliver leaf");
    let red = Color::rgba(255, 0, 0, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let build = |value, color| {
        let leaf = Widget::from(RepaintBoundary::new(Widget::box_(
            Size::new(800., 20.),
            color,
        )))
        .with_key(key.clone());
        let child = SliverToBoxAdapter::new(leaf);
        let sliver: Box<dyn Sliver> = if animated {
            Box::new(SliverFadeTransition::from_animation(alpha.clone(), child))
        } else {
            Box::new(SliverOpacity::new(value, child))
        };
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            Stack::new([
                Widget::from(ColoredBox::new(red, SizedBox::expand())),
                Widget::from(CustomScrollView::new([sliver])),
            ])
            .fit(StackFit::Expand),
        ))
        .into()
    };

    let mut tree = WidgetTree::new();
    let boundary = tree.mount(build(0., blue)).unwrap();
    let mut retained_leaf = None;
    let mut previous_color = blue;
    let now = Instant::now();
    for (phase, (value, color)) in [
        (0., blue),
        (0., green),
        (1., green),
        (0., green),
        (0., blue),
        (1., blue),
    ]
    .into_iter()
    .enumerate()
    {
        alpha.set_value(value);
        if phase > 0 && (!animated || color != previous_color) {
            tree.update(boundary, build(value, color)).unwrap();
        }
        let hidden_edit = value == 0. && (phase == 0 || color != previous_color);
        previous_color = color;
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(now).unwrap();
        let _ = tree.paint();
        let element = tree.element_with_key(&key).unwrap();
        assert_eq!(*retained_leaf.get_or_insert(element), element);
        if hidden_edit {
            assert!(
                tree.record_repaint_boundary_for_image(element, 1.)
                    .is_none(),
                "an inner boundary may not capture its own deferred paint"
            );
        } else if value == 1. {
            assert!(
                tree.record_repaint_boundary_for_image(element, 1.)
                    .is_some()
            );
        }
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap_or_else(|| panic!("animated={animated}: capture at phase {phase}"));
        let image = gpu.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        let ink = if color == green {
            [0, 255, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        for (i, pixel) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 800, i / 800);
            let expected = if value == 1. && y < 20 {
                ink
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(
                *pixel, expected,
                "animated={animated}, phase {phase}, ({x}, {y})"
            );
        }
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn static_zero_opacity_sliver_does_not_block_visible_boundary_capture() {
    compare(false);
}

#[test]
fn animated_zero_opacity_sliver_does_not_block_visible_boundary_capture() {
    compare(true);
}

#[test]
fn globally_keyed_dirty_boundary_paints_after_leaving_the_hidden_sliver() {
    use incular_config::Alignment;
    use incular_widgets::{Align, GlobalKey};

    let Some(mut gpu) = headless_gpu() else {
        return;
    };
    let key = GlobalKey::new();
    let leaf = Widget::from(RepaintBoundary::new(Widget::box_(
        Size::new(800., 20.),
        Color::rgba(0, 0, 255, 255),
    )))
    .with_key(key);
    let build = |moved| {
        let target: Widget = if moved {
            Align::new(Alignment::TOP_CENTER, leaf.clone()).into()
        } else {
            CustomScrollView::new([Box::new(SliverOpacity::new(
                0.,
                SliverToBoxAdapter::new(leaf.clone()),
            )) as Box<dyn Sliver>])
            .into()
        };
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            Stack::new([
                Widget::from(ColoredBox::new(
                    Color::rgba(255, 0, 0, 255),
                    SizedBox::expand(),
                )),
                target,
            ])
            .fit(StackFit::Expand),
        ))
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(build(false)).unwrap();
    let now = Instant::now();
    let mut retained = None;
    for moved in [false, true] {
        if moved {
            tree.update(root, build(true)).unwrap();
        }
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(now).unwrap();
        let _ = tree.paint();
        let child = tree.element_with_key(&key.into()).unwrap();
        assert_eq!(*retained.get_or_insert(child), child);
        assert_eq!(
            tree.record_repaint_boundary_for_image(child, 1.).is_some(),
            moved
        );
        let frame = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let image = gpu.capture_layer_image(&frame).unwrap();
        let sample = |y: usize| &image.rgba8[(y * 800 + 400) * 4..(y * 800 + 401) * 4];
        assert_eq!(
            sample(10),
            if moved {
                &[0, 0, 255, 255]
            } else {
                &[255, 0, 0, 255]
            }
        );
        assert_eq!(sample(20), &[255, 0, 0, 255]);
        tree.verify_invariants().unwrap();
    }
}

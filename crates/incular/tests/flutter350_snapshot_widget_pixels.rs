//! Mounted SnapshotWidget comparisons on real WGPU output.
#![cfg(all(
    any(feature = "vulkan", feature = "gl"),
    any(target_os = "linux", target_os = "windows")
))]

use std::sync::Arc;

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::{
    DisplayList, LayerId, LayerImageScene, LayerKind, LayerTree, PaintCommand,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    Center, MediaQuery, RepaintBoundary, SnapshotController, SnapshotWidget, Widget,
    internal::{ElementId, WidgetTree},
};

const WINDOW: Size = Size {
    width: 180.,
    height: 160.,
};
const YELLOW: Color = Color::from_argb32(0xffaabb11);
const RED: Color = Color::from_argb32(0xffaa0000);
const BLUE: Color = Color::from_argb32(0xff0000ff);

fn renderer() -> Option<WgpuRenderer> {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    match executor.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for snapshot widget: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn scene(
    controller: &SnapshotController,
    dpr: f64,
    size: Size,
    color: Color,
    autoresize: bool,
    inner_boundary: bool,
) -> Widget {
    let metrics = RuntimeEnvironment {
        scale_factor: dpr,
        ..Default::default()
    };
    let mut child = Widget::box_(size, color);
    if inner_boundary {
        child = RepaintBoundary::new(child).into();
    }
    let snapshot =
        SnapshotWidget::with_controller(controller.clone(), child).autoresize(autoresize);
    RepaintBoundary::new(MediaQuery::new(metrics, Center::new(snapshot))).into()
}

fn frame(tree: &mut WidgetTree) -> DisplayList {
    tree.layout(Constraints::tight(WINDOW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.paint()
}

fn capture(
    renderer: &mut WgpuRenderer,
    tree: &mut WidgetTree,
    boundary: ElementId,
) -> CapturedFrame {
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[at..at + 4].try_into().unwrap()
}

fn raster(list: &DisplayList) -> Option<Arc<LayerImageScene>> {
    let list = list.expanded();
    let mut images = list.commands().iter().filter_map(|command| match command {
        PaintCommand::LayerImage { image, .. } => Some(image.clone()),
        _ => None,
    });
    let image = images.next();
    assert!(
        images.next().is_none(),
        "snapshot should paint as one image"
    );
    image
}

fn expect_color(
    renderer: &mut WgpuRenderer,
    tree: &mut WidgetTree,
    root: ElementId,
    expected: [u8; 4],
) {
    let pixels = capture(renderer, tree, root);
    assert_eq!(pixel(&pixels, 90, 80), expected);
    assert_eq!(pixel(&pixels, 10, 10), [0; 4], "no paint outside the child");
}

#[test]
fn enabled_snapshot_freezes_yellow_until_clear_then_paints_live_when_disabled() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let controller = SnapshotController::with_allow_snapshotting(true);
    let size = Size::new(100., 100.);
    let make = |color| scene(&controller, 1., size, color, false, true);
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(YELLOW)).unwrap();
    let output = frame(&mut tree);
    let first = raster(&output).unwrap();
    assert!(
        output.expanded().commands().iter().all(|command| matches!(
            command,
            PaintCommand::PushTransform { .. }
                | PaintCommand::PopTransform
                | PaintCommand::LayerImage { .. }
        )),
        "the nested RepaintBoundary must not publish a second live draw"
    );
    assert_eq!(first.physical_size(), (100, 100));
    expect_color(&mut renderer, &mut tree, root, [170, 187, 17, 255]);

    tree.update(root, make(RED)).unwrap();
    assert!(Arc::ptr_eq(&first, &raster(&frame(&mut tree)).unwrap()));
    expect_color(&mut renderer, &mut tree, root, [170, 187, 17, 255]);

    controller.clear();
    let second = raster(&frame(&mut tree)).unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    expect_color(&mut renderer, &mut tree, root, [170, 0, 0, 255]);

    controller.set_allow_snapshotting(false);
    tree.update(root, make(BLUE)).unwrap();
    assert!(raster(&frame(&mut tree)).is_none());
    expect_color(&mut renderer, &mut tree, root, [0, 0, 255, 255]);
}

#[test]
fn snapshot_contributes_one_terminal_picture_when_enabled_and_disabled() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let controller = SnapshotController::with_allow_snapshotting(true);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(scene(
            &controller,
            1.,
            Size::new(100., 100.),
            YELLOW,
            false,
            false,
        ))
        .unwrap();

    fn visit(layers: &LayerTree, id: LayerId, shape: &mut Vec<&'static str>) {
        let (kind, children) = layers.layer(id).unwrap();
        shape.push(match kind {
            LayerKind::Picture { display_list, .. } if display_list.is_empty() => "empty",
            LayerKind::Picture { .. } => "picture",
            LayerKind::Transform { .. } => "transform",
            _ => "other",
        });
        for &child in children {
            visit(layers, child, shape);
        }
    }

    for enabled in [true, false] {
        controller.set_allow_snapshotting(enabled);
        let output = frame(&mut tree);
        assert_eq!(raster(&output).is_some(), enabled);
        let layers = tree.compositor_layers();
        let mut shape = Vec::new();
        visit(layers, layers.root().unwrap(), &mut shape);
        eprintln!("allow snapshotting {enabled}: {shape:?}");
        assert_eq!(shape.iter().filter(|&&layer| layer == "picture").count(), 1);
        assert_eq!(shape.last(), Some(&"picture"));
        expect_color(&mut renderer, &mut tree, root, [170, 187, 17, 255]);
    }
}

#[test]
fn changed_device_pixel_ratio_replaces_the_capture_and_empty_size_removes_it() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let controller = SnapshotController::with_allow_snapshotting(true);
    let size = Size::new(100., 100.);
    let mut tree = WidgetTree::new();
    let make = |dpr, size, color| scene(&controller, dpr, size, color, false, false);
    let root = tree.mount(make(1., Size::ZERO, YELLOW)).unwrap();
    assert!(
        raster(&frame(&mut tree)).is_none(),
        "zero size on first mount"
    );
    expect_color(&mut renderer, &mut tree, root, [0; 4]);
    tree.update(root, make(1., size, YELLOW)).unwrap();
    let first = raster(&frame(&mut tree)).unwrap();
    assert_eq!(first.physical_size(), (100, 100));

    tree.update(root, make(2., size, RED)).unwrap();
    let second = raster(&frame(&mut tree)).unwrap();
    assert_eq!(second.physical_size(), (200, 200));
    assert!(!Arc::ptr_eq(&first, &second));
    expect_color(&mut renderer, &mut tree, root, [170, 0, 0, 255]);

    tree.update(root, make(2., Size::ZERO, BLUE)).unwrap();
    assert!(raster(&frame(&mut tree)).is_none());
    expect_color(&mut renderer, &mut tree, root, [0; 4]);

    tree.update(root, make(2., size, BLUE)).unwrap();
    assert_eq!(
        raster(&frame(&mut tree)).unwrap().physical_size(),
        (200, 200)
    );
    expect_color(&mut renderer, &mut tree, root, [0, 0, 255, 255]);
}

#[test]
fn resize_only_recaptures_if_autoresize_is_enabled() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    for autoresize in [false, true] {
        let controller = SnapshotController::with_allow_snapshotting(true);
        let make = |size, color| scene(&controller, 1., size, color, autoresize, false);
        let mut tree = WidgetTree::new();
        let root = tree.mount(make(Size::new(70., 50.), YELLOW)).unwrap();
        let first = raster(&frame(&mut tree)).unwrap();
        tree.update(root, make(Size::new(100., 80.), RED)).unwrap();
        let second = raster(&frame(&mut tree)).unwrap();
        assert_eq!(Arc::ptr_eq(&first, &second), !autoresize);
        assert_eq!(
            second.logical_size(),
            if autoresize {
                Size::new(100., 80.)
            } else {
                Size::new(70., 50.)
            }
        );
        expect_color(
            &mut renderer,
            &mut tree,
            root,
            if autoresize {
                [170, 0, 0, 255]
            } else {
                [170, 187, 17, 255]
            },
        );
        let px = capture(&mut renderer, &mut tree, root);
        assert_eq!(
            pixel(&px, 40, 80),
            pixel(&px, 90, 80),
            "stretched destination reaches exact edge"
        );
        assert_eq!(pixel(&px, 39, 80), [0; 4]);
    }
}

#[test]
fn platform_surfaces_are_rejected_live_or_omitted_according_to_snapshot_mode() {
    use incular_config::TextDirection;
    use incular_widgets::{PlatformViewController, PlatformViewSurface, SizedBox, SnapshotMode};

    for mode in [
        SnapshotMode::Normal,
        SnapshotMode::Permissive,
        SnapshotMode::Forced,
    ] {
        let view = PlatformViewController::new("mounted test surface", vec![], TextDirection::Ltr);
        view.acknowledge_creation();
        let controller = SnapshotController::with_allow_snapshotting(true);
        let make = |has_surface| {
            let child: Widget = if has_surface {
                SizedBox::new()
                    .width(100.)
                    .height(100.)
                    .child(PlatformViewSurface::new(view.clone()))
                    .into()
            } else {
                Widget::box_(Size::new(100., 100.), RED)
            };
            let snapshot = SnapshotWidget::with_controller(controller.clone(), child).mode(mode);
            MediaQuery::new(RuntimeEnvironment::default(), Center::new(snapshot)).into()
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(make(true)).unwrap();
        let prepare = |tree: &mut WidgetTree| {
            tree.layout(Constraints::tight(WINDOW)).unwrap();
            tree.update_compositor(Instant::now()).unwrap();
        };
        prepare(&mut tree);
        match mode {
            SnapshotMode::Normal => {
                assert!(
                    tree.try_paint()
                        .unwrap_err()
                        .to_string()
                        .contains("SnapshotWidget used with a child that contains a PlatformView")
                );
                assert!(
                    tree.try_paint().is_err(),
                    "a retained bad subtree is still invalid"
                );
                tree.update(root, make(false)).unwrap();
                prepare(&mut tree);
                assert!(raster(&tree.try_paint().unwrap()).is_some());
            }
            SnapshotMode::Permissive => {
                assert!(raster(&tree.try_paint().unwrap()).is_none());
                assert!(tree.platform_view_placements()[0].visible_bounds.is_some());
                tree.update(root, make(false)).unwrap();
                prepare(&mut tree);
                assert!(
                    raster(&tree.try_paint().unwrap()).is_none(),
                    "permissive waits for clear"
                );
                controller.clear();
                prepare(&mut tree);
                assert!(raster(&tree.try_paint().unwrap()).is_some());
            }
            SnapshotMode::Forced => {
                assert!(raster(&tree.try_paint().unwrap()).is_some());
                let views = tree.platform_view_placements();
                assert_eq!(views.len(), 1);
                assert!(views[0].initial_layout.is_some());
                assert!(
                    views[0].visible_bounds.is_none(),
                    "frozen native surface must not overlay the raster"
                );
            }
        }
    }
}

#[test]
fn fractional_snapshot_bounds_preserve_the_exact_ten_pixel_frame() {
    use incular_config::EdgeInsets;
    use incular_widgets::{ColoredBox, Padding, SizedBox};
    let Some(mut renderer) = renderer() else {
        return;
    };
    let controller = SnapshotController::new();
    let blue = Padding::new(
        EdgeInsets::only(0., 0., 0.4, 0.4),
        ColoredBox::new(BLUE, SizedBox::expand()),
    );
    let snapshot = SnapshotWidget::with_controller(controller.clone(), blue);
    let black = ColoredBox::new(
        Color::BLACK,
        Padding::new(EdgeInsets::only(0., 0., 0.6, 0.6), snapshot),
    );
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(RepaintBoundary::new(MediaQuery::new(RuntimeEnvironment::default(), black)).into())
        .unwrap();
    let frame = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(10., 10.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.try_paint().unwrap()
    };
    assert!(raster(&frame(&mut tree)).is_none());
    let disabled = capture(&mut renderer, &mut tree, root);
    controller.set_allow_snapshotting(true);
    let active = raster(&frame(&mut tree)).unwrap();
    assert_eq!(active.physical_size(), (10, 10));
    assert_eq!(active.logical_size(), Size::new(9.4, 9.4));
    let enabled = capture(&mut renderer, &mut tree, root);
    assert_eq!(enabled.rgba8, disabled.rgba8);
    assert_eq!(pixel(&enabled, 8, 8), [0, 0, 255, 255]);
    assert_eq!(pixel(&enabled, 9, 8), [0, 0, 0, 255]);
}

#[test]
fn custom_painter_moves_the_real_cached_image_without_repainting_its_child() {
    use incular_core::{Offset, Rect, Transform};
    use incular_widgets::{SnapshotPainter, SnapshotPainterHandle};
    use std::{cell::Cell, rc::Rc};

    struct MoveImage(Rc<Cell<f32>>);
    impl MoveImage {
        fn moved(&self, content: &DisplayList) -> DisplayList {
            let mut list = DisplayList::new();
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(self.0.get(), 0.)),
            });
            list.extend_from(content);
            list.push(PaintCommand::PopTransform);
            list
        }
    }
    impl SnapshotPainter for MoveImage {
        fn paint(&self, _size: Size, child: &mut dyn FnMut() -> DisplayList) -> DisplayList {
            self.moved(&child())
        }

        fn paint_snapshot(&self, size: Size, image: &Arc<LayerImageScene>) -> DisplayList {
            let mut image_list = DisplayList::new();
            image_list.push(PaintCommand::LayerImage {
                image: image.clone(),
                destination: Rect::from_origin_size(Offset::ZERO, size),
            });
            self.moved(&image_list)
        }
    }
    let Some(mut renderer) = renderer() else {
        return;
    };
    let controller = SnapshotController::new();
    let offset = Rc::new(Cell::new(12.));
    let painter = SnapshotPainterHandle::new(MoveImage(offset.clone()));
    let snapshot =
        SnapshotWidget::with_controller(controller.clone(), Widget::box_(Size::new(30., 30.), RED))
            .painter(painter.clone());
    let scene = RepaintBoundary::new(MediaQuery::new(
        RuntimeEnvironment::default(),
        Center::new(snapshot),
    ));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene.into()).unwrap();
    frame(&mut tree);
    let live = capture(&mut renderer, &mut tree, root);
    assert_eq!(pixel(&live, 90, 80), [170, 0, 0, 255]);
    assert_eq!(pixel(&live, 80, 80), [0; 4]);

    controller.set_allow_snapshotting(true);
    let image = raster(&frame(&mut tree)).unwrap();
    assert_eq!(capture(&mut renderer, &mut tree, root).rgba8, live.rgba8);

    offset.set(-12.);
    painter.notify_listeners();
    assert!(Arc::ptr_eq(&image, &raster(&frame(&mut tree)).unwrap()));
    let moved = capture(&mut renderer, &mut tree, root);
    assert_eq!(pixel(&moved, 70, 80), [170, 0, 0, 255]);
    assert_eq!(pixel(&moved, 112, 80), [0; 4]);
}

#[test]
fn fractional_source_stays_sharp_at_two_dpr_after_a_nonzero_translation() {
    use incular_config::EdgeInsets;
    use incular_widgets::{ColoredBox, Padding, SizedBox};

    let Some(mut gpu) = renderer() else {
        return;
    };
    let controller = SnapshotController::new();
    let content = Padding::new(
        EdgeInsets::only(0., 0., 0.2, 0.2),
        ColoredBox::new(BLUE, SizedBox::expand()),
    );
    let snapshot = SnapshotWidget::with_controller(controller.clone(), content);
    let padded = Padding::new(EdgeInsets::only(1., 1., 0.8, 0.8), snapshot);
    let environment = RuntimeEnvironment {
        scale_factor: 2.,
        ..Default::default()
    };
    let scene = RepaintBoundary::new(MediaQuery::new(
        environment,
        ColoredBox::new(Color::BLACK, padded),
    ));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene.into()).unwrap();
    let frame = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(10., 10.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.try_paint().unwrap()
    };
    assert!(raster(&frame(&mut tree)).is_none());
    let live = tree.record_repaint_boundary_for_image(root, 2.).unwrap();
    let live = gpu.capture_layer_image(&live).unwrap();

    controller.set_allow_snapshotting(true);
    let snapshot = raster(&frame(&mut tree)).unwrap();
    assert_eq!(snapshot.logical_size(), Size::new(8.2, 8.2));
    assert_eq!(snapshot.physical_size(), (17, 17));
    let frozen = tree.record_repaint_boundary_for_image(root, 2.).unwrap();
    let frozen = gpu.capture_layer_image(&frozen).unwrap();
    assert_eq!((frozen.width, frozen.height), (20, 20));
    assert_eq!(frozen.rgba8, live.rgba8);
    for y in 0..20 {
        for x in 0..20 {
            let blue = (2..18).contains(&x) && (2..18).contains(&y);
            assert_eq!(
                pixel(&frozen, x, y),
                if blue {
                    [0, 0, 255, 255]
                } else {
                    [0, 0, 0, 255]
                }
            );
        }
    }
}

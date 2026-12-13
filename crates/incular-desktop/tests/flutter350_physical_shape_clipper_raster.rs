//! PhysicalShape's layout-sized path through the actual wgpu compositor.
#![cfg(target_os = "linux")]

use std::rc::Rc;

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::LayerTree;
use incular_runtime::Runtime;
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    BorderSide, BoxShape, CircleBorder, PhysicalModel, PhysicalShape, ShapeBorder,
    ShapeBorderClipper, SizedBox, Widget, internal::Key,
};

const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn capture(renderer: &mut WgpuRenderer, runtime: &mut Runtime, size: Size) -> CapturedFrame {
    let (list, _) = runtime.run_frame(Constraints::tight(size)).unwrap();
    let mut layers = LayerTree::new();
    let boundary = layers.create_transform(Transform::IDENTITY);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let content = layers.create_picture(list, bounds);
    layers.set_root(boundary);
    layers.set_children(boundary, vec![content]);
    renderer
        .capture_layer_image(
            &layers
                .record_offset_layer_for_image(boundary, bounds, 1.)
                .unwrap(),
        )
        .unwrap()
}

fn sample(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = (4 * (y * frame.width + x)) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

#[test]
fn a_shape_border_clipper_resizes_without_leaving_its_old_pixels() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for physical-shape readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for mode in [
        Clip::None,
        Clip::HardEdge,
        Clip::AntiAlias,
        Clip::AntiAliasWithSaveLayer,
    ] {
        let key = Key::from("physical-shape-pixel-child");
        let child = Widget::from(SizedBox::expand()).with_key(key.clone());
        let clipper = ShapeBorderClipper::new(Rc::new(CircleBorder::new(BorderSide::NONE)), None);
        let mut runtime = Runtime::new(
            PhysicalShape::new(clipper, BLUE, child)
                .clip_behavior(mode)
                .into(),
        )
        .unwrap();
        let element = runtime.tree().element_with_key(&key).unwrap();
        for (size, interior) in [
            (Size::new(100., 40.), (35, 20)),
            (Size::new(40., 100.), (20, 35)),
            (Size::new(100., 40.), (35, 20)),
        ] {
            let image = capture(&mut renderer, &mut runtime, size);
            assert_eq!(runtime.tree().element_with_key(&key), Some(element));
            assert_eq!(
                (image.width, image.height),
                (size.width as u32, size.height as u32)
            );
            assert_eq!(sample(&image, interior.0, interior.1), [0, 0, 255, 255]);
            assert_eq!(sample(&image, 20, 20), [0, 0, 0, 0]);

            let outline = CircleBorder::new(BorderSide::NONE)
                .outer_path(Rect::from_origin_size(Offset::ZERO, size));
            let mut control = Runtime::new(
                PhysicalShape::new(outline, BLUE, SizedBox::expand())
                    .clip_behavior(mode)
                    .into(),
            )
            .unwrap();
            assert_eq!(
                image.rgba8,
                capture(&mut renderer, &mut control, size).rgba8,
                "{mode:?}, {size:?}"
            );
        }
    }
}

#[test]
fn a_reclip_signal_moves_physical_pixels_and_hits_without_layout() {
    use incular_widgets::{ClipReclip, ClipShape, CustomClipper, HitTestBehavior, Listener};
    use std::cell::Cell;

    struct MovingOutline {
        x: Rc<Cell<f32>>,
        signal: ClipReclip,
    }

    impl CustomClipper for MovingOutline {
        fn get_clip(&self, size: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(self.x.get(), 0.),
                Size::new(20., size.height),
            ))
        }

        fn reclip(&self) -> Option<ClipReclip> {
            Some(self.signal.clone())
        }
    }

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for physical-shape readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let key = Key::from("physical-live-child");
    let child = Widget::from(Listener::new(SizedBox::expand()).behavior(HitTestBehavior::Opaque))
        .with_key(key.clone());
    let x = Rc::new(Cell::new(0.));
    let signal = ClipReclip::default();
    let mut runtime = Runtime::new(
        PhysicalShape::from_custom_clipper(
            MovingOutline {
                x: x.clone(),
                signal: signal.clone(),
            },
            BLUE,
            child,
        )
        .clip_behavior(Clip::HardEdge)
        .into(),
    )
    .unwrap();

    let size = Size::new(60., 40.);
    let a = Offset::new(10., 20.);
    let b = Offset::new(50., 20.);
    let left = capture(&mut renderer, &mut runtime, size);
    let child = runtime.tree().element_with_key(&key).unwrap();
    assert!(runtime.tree().hit_test(a).is_some());
    assert!(runtime.tree().hit_test(b).is_none());
    assert_eq!(sample(&left, 10, 20), [0, 0, 255, 255]);
    assert_eq!(sample(&left, 50, 20), [0, 0, 0, 0]);

    let layout_work = runtime.tree().diagnostics().layouts;
    x.set(40.);
    signal.notify();
    assert!(runtime.frame_requested());
    let right = capture(&mut renderer, &mut runtime, size);
    assert_eq!(runtime.tree().element_with_key(&key), Some(child));
    assert_eq!(runtime.tree().diagnostics().layouts, layout_work);
    assert!(runtime.tree().hit_test(a).is_none());
    assert!(runtime.tree().hit_test(b).is_some());
    assert_eq!(sample(&right, 10, 20), [0, 0, 0, 0]);
    assert_eq!(sample(&right, 50, 20), [0, 0, 255, 255]);
}

#[test]
fn a_live_reclip_moves_both_physical_shadow_masks() {
    use incular_widgets::{ClipReclip, ClipShape, CustomClipper};
    use std::cell::Cell;

    const SIZE: Size = Size {
        width: 72.,
        height: 52.,
    };
    const ELEVATION: f32 = 4.;
    let make_rect = |x| Rect::from_origin_size(Offset::new(x, 12.), Size::new(20., 24.));
    struct MovingCard {
        x: Rc<Cell<f32>>,
        signal: ClipReclip,
    }
    impl CustomClipper for MovingCard {
        fn get_clip(&self, _: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(self.x.get(), 12.),
                Size::new(20., 24.),
            ))
        }
        fn reclip(&self) -> Option<ClipReclip> {
            Some(self.signal.clone())
        }
    }
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for physical shadow readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let x = Rc::new(Cell::new(8.));
    let signal = ClipReclip::default();
    let mut moving = Runtime::new(
        PhysicalShape::from_custom_clipper(
            MovingCard {
                x: x.clone(),
                signal: signal.clone(),
            },
            BLUE,
            SizedBox::expand(),
        )
        .elevation(ELEVATION)
        .clip_behavior(Clip::AntiAliasWithSaveLayer)
        .into(),
    )
    .unwrap();
    for (left, shadow_x, old_x) in [(8., 18, 52), (42., 52, 18), (8., 18, 52)] {
        let before = moving.tree().diagnostics().layouts;
        let changes = x.replace(left) != left;
        if changes {
            signal.notify();
            assert!(moving.frame_requested());
        }
        let live = capture(&mut renderer, &mut moving, SIZE);
        if changes {
            assert_eq!(moving.tree().diagnostics().layouts, before);
        }
        assert_eq!(sample(&live, shadow_x, 24), [0, 0, 255, 255]);
        let underside = sample(&live, shadow_x, 38);
        assert_ne!(underside, [0, 0, 0, 0], "no shadow at the current outline");
        assert_eq!(sample(&live, old_x, 38), [0, 0, 0, 0]);
        assert_eq!(sample(&live, old_x, 24), [0, 0, 0, 0]);

        // Rebuilding with an absolute outline exercises the ordinary
        // shadow plan independently of live clipper invalidation.
        let mut outline = incular_rendering::Path::builder();
        outline.rounded_rect(make_rect(left), incular_rendering::CornerRadii::ZERO);
        let mut fixed = Runtime::new(
            PhysicalShape::new(outline.build(), BLUE, SizedBox::expand())
                .elevation(ELEVATION)
                .clip_behavior(Clip::AntiAliasWithSaveLayer)
                .into(),
        )
        .unwrap();
        assert_eq!(live.rgba8, capture(&mut renderer, &mut fixed, SIZE).rgba8);
    }
}

#[test]
fn a_childless_physical_shape_keeps_its_tight_size_without_painting_or_hitting() {
    let clipper = ShapeBorderClipper::new(Rc::new(CircleBorder::new(BorderSide::NONE)), None);
    let scene = |with_child| -> Widget {
        let shape = PhysicalShape::builder()
            .clipper(clipper.clone())
            .color(BLUE)
            .elevation(4.);
        let shape = if with_child {
            shape.child(SizedBox::expand()).build()
        } else {
            shape.build()
        };
        shape.into()
    };
    check_childless_physical_surface(scene);
}

#[test]
fn a_childless_physical_model_keeps_its_tight_size_without_painting_or_hitting() {
    check_childless_physical_surface(|with_child| {
        let model = PhysicalModel::builder()
            .color(BLUE)
            .shape(BoxShape::Circle)
            .elevation(4.);
        if with_child {
            model.child(SizedBox::expand()).build().into()
        } else {
            model.build().into()
        }
    });
}

fn check_childless_physical_surface(scene: impl Fn(bool) -> Widget) {
    const SIZE: Size = Size {
        width: 60.,
        height: 40.,
    };
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for childless physical surface readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut resource_id = None;
    for with_child in [false, true, false] {
        runtime.schedule_update(root, scene(with_child)).unwrap();
        let image = capture(&mut renderer, &mut runtime, SIZE);
        assert_eq!(runtime.tree().element_layout_size(root), Some(SIZE));
        let render = runtime.tree().render_id(root).unwrap();
        if let Some(original) = resource_id {
            assert_eq!(
                render, original,
                "child ownership must not remount the surface"
            );
        } else {
            resource_id = Some(render);
        }
        if with_child {
            assert_eq!(sample(&image, 30, 20), [0, 0, 255, 255]);
        } else {
            assert_eq!(sample(&image, 30, 20), [0, 0, 0, 0]);
            assert!(
                image.rgba8.iter().all(|value| *value == 0),
                "childless paint leaked"
            );
            assert!(runtime.tree().hit_test(Offset::new(30., 20.)).is_none());
        }
    }
}

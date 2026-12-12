//! WGPU readback of the mounted physical elevation golden cases.
#![cfg(all(debug_assertions, not(target_arch = "wasm32")))]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BeveledRectangleBorder, BorderRadius, BorderSide, Center, ColoredBox, Padding, PhysicalModel,
    PhysicalShape, RepaintBoundary, ShapeBorder, SizedBox, Widget, internal::Key,
};

const YELLOW: Color = Color::rgba(255, 245, 157, 255);
const BLUE: Color = Color::rgba(13, 71, 161, 255);
const GREEN: Color = Color::rgba(27, 94, 32, 255);
const WIDTH: u32 = 400;

macro_rules! golden {
    ($suffix:literal) => {
        &include_bytes!(concat!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/physical-shadow/shadow.",
            $suffix, ".png"
        ))[..]
    };
}
macro_rules! shape_golden {
    ($elevation:literal) => {
        &include_bytes!(concat!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/physical-shadow/",
            "shadow.PhysicalShape.",
            stringify!($elevation),
            ".png"
        ))[..]
    };
}

fn scene(body: impl Into<Widget>) -> Runtime {
    let key = Key::from("physical boundary");
    let boundary = Widget::from(RepaintBoundary::new(body)).with_key(key);
    let mut runtime = Runtime::new(Center::new(boundary).into()).unwrap();
    runtime.set_environment(incular_config::RuntimeEnvironment {
        scale_factor: 3.,
        ..Default::default()
    });
    runtime
}

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for physical shadow readback: {error}");
            None
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    }
}

fn paint(runtime: &mut Runtime, renderer: &mut WgpuRenderer) -> (Vec<u8>, Vec<f32>, usize) {
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let scene = paint.expanded();
    let strokes = scene
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokePath { stroke, .. } => Some(stroke.width),
            _ => None,
        })
        .collect();
    let blur_count = scene
        .commands()
        .iter()
        .filter(|op| matches!(op, PaintCommand::PushDropShadow { .. }))
        .count();
    let key = Key::from("physical boundary");
    let id = runtime.tree().element_with_key(&key).unwrap();
    let rec = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(id, 1.)
        .unwrap();
    let captured = renderer.capture_layer_image(&rec).unwrap();
    assert_eq!((captured.width, captured.height), (WIDTH, WIDTH));
    (captured.rgba8, strokes, blur_count)
}

fn compare(name: &str, actual: &[u8], golden: &[u8]) -> (usize, u8, u64) {
    let expected = image::load_from_memory(golden).unwrap().into_rgba8();
    assert_eq!(expected.dimensions(), (WIDTH, WIDTH));
    if let Some(dir) = std::env::var_os("INCULAR_PHYSICAL_SHADOW_CAPTURE_DIR") {
        image::save_buffer(
            std::path::Path::new(&dir).join(format!("native-{name}.png")),
            actual,
            WIDTH,
            WIDTH,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    let mut changed = 0;
    let mut peak = 0;
    let mut sum = 0_u64;
    for (left, right) in actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_raw().as_chunks::<4>().0)
    {
        changed += usize::from(left != right);
        for (l, r) in left.iter().zip(right) {
            let delta = l.abs_diff(*r);
            peak = peak.max(delta);
            sum += u64::from(delta);
        }
    }
    eprintln!("{name}: {changed} different pixels, max channel {peak}, summed error {sum}");
    (changed, peak, sum)
}

fn pixel(image: &[u8], x: usize, y: usize) -> &[u8] {
    let offset = (y * WIDTH as usize + x) * 4;
    &image[offset..offset + 4]
}

#[test]
fn a_physical_model_uses_a_hard_elevation_stroke_only_in_debug_mode() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let child = Widget::from(SizedBox::square(100.)).with_key("physical child");
    let model = PhysicalModel::new(BLUE, child).elevation(9.);
    let mut rt = scene(Padding::new(
        EdgeInsets::all(150.),
        ColoredBox::new(YELLOW, model),
    ));
    rt.set_debug_disable_physical_shadows(true);
    assert!(rt.debug_disable_physical_shadows());
    let (disabled, strokes, blurs) = paint(&mut rt, &mut renderer);
    assert_eq!((strokes, blurs), (vec![18.], 0));
    let key = Key::from("physical child");
    let id = rt.tree().element_with_key(&key).unwrap();
    let bounds = rt.tree().element_bounds(id);
    assert_eq!(pixel(&disabled, 200, 200), [13, 71, 161, 255]);

    rt.set_debug_disable_physical_shadows(false);
    let (enabled, strokes, blurs) = paint(&mut rt, &mut renderer);
    assert_eq!((strokes, blurs), (vec![], 2));
    assert_eq!(rt.tree().element_with_key(&key), Some(id));
    assert_eq!(rt.tree().element_bounds(id), bounds);
    assert_eq!(pixel(&enabled, 200, 200), [13, 71, 161, 255]);

    rt.set_debug_disable_physical_shadows(true);
    let (restored, _, _) = paint(&mut rt, &mut renderer);
    assert!(restored == disabled);
    assert_eq!(
        compare(
            "PhysicalModel.disabled",
            &disabled,
            golden!("PhysicalModel.disabled")
        ),
        (0, 0, 0)
    );
    let (_, peak, sum) = compare(
        "PhysicalModel.enabled",
        &enabled,
        golden!("PhysicalModel.enabled"),
    );
    assert!(
        peak <= 12 && sum <= 55_000,
        "physical model shadow differs more than the measured directional baseline"
    );
}

#[test]
fn every_physical_shape_elevation_keeps_its_fill_and_casts_its_own_path() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let shape = BeveledRectangleBorder::new(BorderSide::NONE, BorderRadius::circular(20.));
    let path = std::sync::Arc::new(
        shape.outer_path(Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.))),
    );
    for (elevation, golden) in [
        (0_u8, shape_golden!(0)),
        (1, shape_golden!(1)),
        (2, shape_golden!(2)),
        (3, shape_golden!(3)),
        (4, shape_golden!(4)),
        (6, shape_golden!(6)),
        (8, shape_golden!(8)),
        (9, shape_golden!(9)),
        (12, shape_golden!(12)),
        (16, shape_golden!(16)),
        (24, shape_golden!(24)),
    ] {
        let physical = PhysicalShape::new(path.clone(), GREEN, SizedBox::square(100.))
            .elevation(f32::from(elevation));
        let mut rt = scene(ColoredBox::new(
            YELLOW,
            Padding::new(EdgeInsets::all(150.), physical),
        ));
        let (enabled, strokes, blurs) = paint(&mut rt, &mut renderer);
        assert_eq!((strokes, blurs), (vec![], 2 * usize::from(elevation > 0)));
        assert_eq!(pixel(&enabled, 200, 200), [27, 94, 32, 255]);
        assert_eq!(pixel(&enabled, 0, 0), [255, 245, 157, 255]);
        let name = format!("PhysicalShape.{elevation}");
        let (_, peak, sum) = compare(&name, &enabled, golden);
        if elevation == 0 {
            assert!(peak <= 1 && sum <= 100, "zero-elevation fill must match");
        } else {
            assert!(
                peak <= 20 && sum <= 210_000,
                "the shadow drifted at {elevation}"
            );
        }
        if elevation > 0 {
            rt.set_debug_disable_physical_shadows(true);
            let (hard, strokes, blurs) = paint(&mut rt, &mut renderer);
            assert_eq!((strokes, blurs), (vec![2. * f32::from(elevation)], 0));
            assert_eq!(pixel(&hard, 200, 200), [27, 94, 32, 255]);
            assert!(hard != enabled);
        }
    }
}

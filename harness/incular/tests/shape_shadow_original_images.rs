//! WGPU readback for every expansion of the original beveled ShapeDecoration golden.
#![cfg(not(target_arch = "wasm32"))]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BeveledRectangleBorder, BorderRadius, BorderSide, BoxShadow, Center, DecoratedShapeBox,
    Padding, RepaintBoundary, ShapeDecoration, SizedBox, Widget, internal::Key,
};

macro_rules! original {
    ($elevation:literal) => {
        include_bytes!(concat!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/shape-shadow/",
            "shadow.ShapeDecoration.",
            stringify!($elevation),
            ".png"
        ))
    };
}

type ShadowRecipe = [(f32, f32, f32); 3];
type Fixture = (u8, Option<ShadowRecipe>, &'static [u8]);

const CASES: [Fixture; 11] = [
    (0, None, original!(0)),
    (
        1,
        Some([(2., 1., -1.), (1., 1., 0.), (1., 3., 0.)]),
        original!(1),
    ),
    (
        2,
        Some([(3., 1., -2.), (2., 2., 0.), (1., 5., 0.)]),
        original!(2),
    ),
    (
        3,
        Some([(3., 3., -2.), (3., 4., 0.), (1., 8., 0.)]),
        original!(3),
    ),
    (
        4,
        Some([(2., 4., -1.), (4., 5., 0.), (1., 10., 0.)]),
        original!(4),
    ),
    (
        6,
        Some([(3., 5., -1.), (6., 10., 0.), (1., 18., 0.)]),
        original!(6),
    ),
    (
        8,
        Some([(5., 5., -3.), (8., 10., 1.), (3., 14., 2.)]),
        original!(8),
    ),
    (
        9,
        Some([(5., 6., -3.), (9., 12., 1.), (3., 16., 2.)]),
        original!(9),
    ),
    (
        12,
        Some([(7., 8., -4.), (12., 17., 2.), (5., 22., 4.)]),
        original!(12),
    ),
    (
        16,
        Some([(8., 10., -5.), (16., 24., 2.), (6., 30., 5.)]),
        original!(16),
    ),
    (
        24,
        Some([(11., 15., -7.), (24., 38., 3.), (9., 46., 8.)]),
        original!(24),
    ),
];

#[test]
fn beveled_shape_shadows_stay_within_the_reference_alpha_error_at_every_elevation() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for ShapeDecoration readback: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    for (elevation, recipe, golden) in CASES {
        let shadows = recipe.into_iter().flat_map(|items| {
            items
                .into_iter()
                .zip([51, 36, 31])
                .map(|((dy, blur, spread), alpha)| {
                    BoxShadow::new(
                        Color::rgba(0, 0, 0, alpha),
                        Offset::new(0., dy),
                        blur,
                        spread,
                    )
                })
        });
        let decoration = ShapeDecoration::new(BeveledRectangleBorder::new(
            BorderSide::NONE,
            BorderRadius::circular(20.),
        ))
        .shadows(shadows);
        let shape = DecoratedShapeBox::new(decoration, SizedBox::square(100.));
        let key = Key::from("shape shadow boundary");
        let boundary = Widget::from(RepaintBoundary::new(Padding::new(
            EdgeInsets::all(150.),
            shape,
        )))
        .with_key(key.clone());
        let mut runtime = Runtime::new(Center::new(boundary).into()).unwrap();
        let (paint, _) = runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let blur_count = paint
            .commands()
            .iter()
            .filter(|command| matches!(command, PaintCommand::PushBlur { .. }))
            .count();
        assert_eq!(blur_count, if recipe.is_some() { 3 } else { 0 });
        let boundary = runtime.tree().element_with_key(&key).unwrap();
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let actual = renderer.capture_layer_image(&scene).unwrap();
        let expected = image::load_from_memory(golden).unwrap().into_rgba8();
        assert_eq!((actual.width, actual.height), (400, 400));
        assert_eq!((actual.width, actual.height), expected.dimensions());
        assert!(
            actual
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3] == [0, 0, 0])
        );
        if let Some(dir) = std::env::var_os("INCULAR_SHAPE_SHADOW_CAPTURE_DIR") {
            image::save_buffer(
                std::path::Path::new(&dir).join(format!("native-{elevation}.png")),
                &actual.rgba8,
                actual.width,
                actual.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let mut changed = 0;
        let mut coverage = 0;
        let mut peak = 0;
        let mut sum = 0_u64;
        for (native, flutter) in actual
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_raw().as_chunks::<4>().0)
        {
            let delta = native[3].abs_diff(flutter[3]);
            changed += usize::from(native != flutter);
            coverage += usize::from((native[3] == 0) != (flutter[3] == 0));
            peak = peak.max(delta);
            sum += u64::from(delta);
        }
        if elevation == 0 {
            assert_eq!(changed, 0);
        }
        assert!(
            peak <= 4 && coverage <= 3400 && sum <= 28_000,
            "elevation {elevation}: {changed} changed pixels, {coverage} support changes, max alpha error {peak}, summed error {sum}",
        );
    }
}

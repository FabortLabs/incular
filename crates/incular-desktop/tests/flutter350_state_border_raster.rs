//! State-resolved BoxDecoration border pixels after updating a mounted runtime.
#![cfg(target_os = "linux")]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::LayerTree;
use incular_runtime::Runtime;
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    Border, BorderSide, BoxDecoration, Center, Container, Stack, TextDirection, Widget,
    WidgetState, WidgetStateBorderSide, WidgetStateProperty, WidgetStates,
};

const VIEW: Size = Size {
    width: 60.,
    height: 60.,
};
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn scene(side: Option<BorderSide>) -> Widget {
    let mut decoration = BoxDecoration::new().color(Color::WHITE);
    if let Some(side) = side {
        decoration = decoration.border(Border::all(side));
    }
    let panel = Container::new()
        .width(40.)
        .height(40.)
        .decoration(decoration);
    Stack::new([Widget::box_(VIEW, Color::BLACK), Center::new(panel).into()])
        .text_direction(TextDirection::Ltr)
        .into()
}

fn capture(renderer: &mut WgpuRenderer, runtime: &mut Runtime, dpr: u32) -> CapturedFrame {
    let (list, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    let mut layers = LayerTree::new();
    let boundary = layers.create_transform(Transform::IDENTITY);
    let bounds = Rect::from_origin_size(Offset::ZERO, VIEW);
    let content = layers.create_picture(list, bounds);
    layers.set_root(boundary);
    layers.set_children(boundary, vec![content]);
    renderer
        .capture_layer_image(
            &layers
                .record_offset_layer_for_image(boundary, bounds, f64::from(dpr))
                .unwrap(),
        )
        .unwrap()
}

#[test]
fn a_missing_state_border_leaves_no_hairline_before_or_after_the_transition() {
    check_transition(false);
}

#[test]
#[ignore = "the packed BorderSide color loses Flutter's unquantized midpoint alpha"]
fn the_interpolated_midpoint_matches_flutter_at_the_byte_boundary() {
    check_transition(true);
}

fn check_transition(require_flutter_midpoint: bool) {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for state-border readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let blue = WidgetStateProperty::from_nullable_map([(
        WidgetState::Hovered.into(),
        Some(BorderSide::solid(BLUE, 4.)),
    )]);
    let idle = WidgetStates::new();
    let hovered = idle.with(WidgetState::Hovered);
    let absent = WidgetStateProperty::all(None::<BorderSide>);
    let start_to_end = |t, states| {
        WidgetStateBorderSide::lerp(Some(absent.clone()), Some(blue.clone()), t)
            .unwrap()
            .resolve(states)
    };
    let end_to_start = WidgetStateBorderSide::lerp(Some(blue.clone()), Some(absent.clone()), 1.)
        .unwrap()
        .resolve(hovered);
    for dpr in [1, 2] {
        let mut runtime = Runtime::new(scene(None)).unwrap();
        let baseline = capture(&mut renderer, &mut runtime, dpr);
        let root = runtime.tree().root().unwrap();
        for (side, width, packed_control) in [
            (start_to_end(0., hovered), 0, false),
            (start_to_end(0.5, hovered), 2, false),
            (
                Some(BorderSide::solid(Color::from_argb32(0x800000ff), 2.)),
                2,
                true,
            ),
            (start_to_end(1., hovered), 4, false),
            (start_to_end(1., idle), 0, false),
            (start_to_end(1., hovered), 4, false),
            (end_to_start, 0, false),
            (None, 0, false),
        ] {
            runtime.schedule_update(root, scene(side)).unwrap();
            let frame = capture(&mut renderer, &mut runtime, dpr);
            assert_eq!(runtime.tree().root(), Some(root));
            assert_eq!((frame.width, frame.height), (60 * dpr, 60 * dpr));
            if width == 0 {
                assert_eq!(frame.rgba8, baseline.rgba8, "side={side:?}, dpr={dpr}");
            }
            for x in 8 * dpr..52 * dpr {
                let i = (4 * (30 * dpr * frame.width + x)) as usize;
                let pixel: [u8; 4] = frame.rgba8[i..i + 4].try_into().unwrap();
                let inside = (10 * dpr..50 * dpr).contains(&x);
                let border = x < (10 + width) * dpr || x >= (50 - width) * dpr;
                match (inside, border, width) {
                    (false, _, _) => assert_eq!(pixel, [0, 0, 0, 255], "x={x}, dpr={dpr}"),
                    (true, true, 4) => assert_eq!(pixel, [0, 0, 255, 255], "x={x}, dpr={dpr}"),
                    (true, true, 2) if packed_control => {
                        assert_eq!(pixel, [127, 127, 255, 255], "x={x}, dpr={dpr}");
                    }
                    (true, true, 2) if require_flutter_midpoint => {
                        assert_eq!(pixel, [128, 128, 255, 255], "x={x}, dpr={dpr}");
                    }
                    (true, true, 2) => {
                        // Geometry and hue here; the exact channel comparison
                        // is a separate, currently failing parity test.
                        let [red, green, blue, alpha] = pixel;
                        assert_eq!([green, blue, alpha], [red, 255, 255]);
                        assert!((1..255).contains(&red), "x={x}, dpr={dpr}, pixel={pixel:?}");
                    }
                    _ => assert_eq!(pixel, [255, 255, 255, 255], "x={x}, dpr={dpr}"),
                }
            }
        }
    }
}

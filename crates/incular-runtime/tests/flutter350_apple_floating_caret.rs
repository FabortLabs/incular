use std::time::Duration;

use incular_config::{Alignment, Constraints, EdgeInsets, TargetPlatform, TextDirection};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_platform::{
    FloatingCursorDragState as Drag, FlutterFloatingCursorPoint, PhysicalSize, WindowMetrics,
};
use incular_rendering::{Brush, PaintCommand, RRect};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection, TextStyle, register_application_font_as};
use incular_widgets::{Align, EditableText, Padding};

const CURSOR: Color = Color::rgba(33, 150, 243, 255);
const FLOATING: Color = Color::rgba(33, 150, 243, 191);
const BACKGROUND: Color = Color::rgba(153, 153, 153, 255);

#[test]
fn the_apple_floating_caret_matches_fractional_padding_and_the_background_shape() {
    const FAMILY: &str = "FlutterTest Apple floating caret";
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    let view = Constraints::tight(Size::new(800., 600.));
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let controller =
            TextEditingController::with_text("hello world this is fun and cool and awesome!");
        controller.set_selection(TextSelection::collapsed(29));
        let field = EditableText::new(controller)
            .autofocus(true)
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(FAMILY).font_size(16.))
            .cursor_color(CURSOR)
            .cursor_radius(2.)
            .background_cursor_color(BACKGROUND);
        let mut runtime = Runtime::new(
            Align::new(
                Alignment::TOP_LEFT,
                Padding::new(EdgeInsets::only(0., 0.25, 0., 0.), field),
            )
            .into(),
        )
        .unwrap();
        runtime.set_text_target_platform(platform);
        runtime.update_window_metrics(WindowMetrics::new(PhysicalSize::new(2400, 1800), 3.));
        runtime.set_debug_deterministic_cursor(true);
        let time = Instant::now();
        runtime.run_frame_at(view, time).unwrap();
        assert!(runtime.focused_element().is_some());
        for (step, (state, offset, expected)) in [
            (
                Drag::Start,
                Offset::new(20., 20.),
                [(FLOATING, [464.5, -0.9166667, 3., 20.], 1.)].as_slice(),
            ),
            (
                Drag::Update,
                Offset::new(-250., 20.),
                [(FLOATING, [194.5, -0.9166667, 3., 20.], 1.)].as_slice(),
            ),
            (
                Drag::Update,
                Offset::new(800., 0.),
                [
                    (BACKGROUND, [720., -0.9166667, 2., 18.], 2.),
                    (FLOATING, [800.5, -5., 3., 20.], 1.),
                ]
                .as_slice(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let at = time + Duration::from_millis((step + 1) as u64);
            assert!(
                runtime.update_floating_cursor_at(FlutterFloatingCursorPoint { state, offset }, at)
            );
            let (frame, _) = runtime.run_frame_at(view, at).unwrap();
            let actual: Vec<_> = frame
                .commands()
                .iter()
                .filter_map(|command| match command {
                    PaintCommand::RRect {
                        rrect,
                        brush: Brush::Solid(color),
                    } if matches!(*color, FLOATING | BACKGROUND) => Some((*color, *rrect)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                actual.len(),
                expected.len(),
                "{platform:?} step {step}: {actual:?}"
            );
            for ((color, actual), (expected_color, [x, y, width, height], radius)) in
                actual.into_iter().zip(expected.iter().copied())
            {
                assert_eq!(color, expected_color);
                let wanted_rect =
                    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height));
                assert_eq!(actual.radii, RRect::uniform(wanted_rect, radius).radii);
                assert!(
                    (actual.rect.origin.x - x).abs() < 0.0001
                        && (actual.rect.origin.y - y).abs() < 0.0001
                        && (actual.rect.size.width - width).abs() < 0.0001
                        && (actual.rect.size.height - height).abs() < 0.0001,
                    "{platform:?} step {step} {color:?}: actual {:?} != expected {wanted_rect:?}",
                    actual.rect
                );
            }
        }
    }
}

#[test]
fn a_retained_apple_caret_resnaps_when_the_view_pixel_ratio_changes() {
    const FAMILY: &str = "FlutterTest view pixel ratio caret";
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    let controller = TextEditingController::with_text("ABC");
    controller.set_selection(TextSelection::collapsed(1));
    let editor = EditableText::new(controller)
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_family(FAMILY).font_size(16.))
        .cursor_color(CURSOR);
    let root = Align::new(
        Alignment::TOP_LEFT,
        Padding::new(EdgeInsets::only(0., 0.25, 0., 0.), editor),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_debug_deterministic_cursor(true);
    let view = Constraints::tight(Size::new(800., 600.));
    let time = Instant::now();
    let mut previous_focus = None;
    for (width, height, dpr, expected_y) in [
        (2400, 1800, 3., -11. / 12.),
        (1600, 1200, 2., -1.25),
        (2400, 1800, 3., -11. / 12.),
    ] {
        assert!(
            runtime
                .update_window_metrics(WindowMetrics::new(PhysicalSize::new(width, height), dpr,))
        );
        let (frame, _) = runtime.run_frame_at(view, time).unwrap();
        let focused = runtime.focused_element().unwrap();
        assert_eq!(*previous_focus.get_or_insert(focused), focused);
        let painted = frame
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::Rect {
                    rect,
                    color: CURSOR,
                } => Some(*rect),
                _ => None,
            })
            .unwrap();
        let reported = runtime
            .tree()
            .editable_local_caret_rect(focused, 1, incular_text::TextAffinity::Downstream)
            .unwrap();
        assert_eq!(painted, reported);
        assert!(
            (painted.origin.y - expected_y).abs() < 1e-4,
            "DPR {dpr}: {painted:?}"
        );
        assert_eq!(painted.size.height, 18.);
    }
}

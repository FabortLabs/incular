use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, Rect, Size};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{
    TextAffinity, TextAlign, TextEditingController, TextSelection, TextStyle,
    register_application_font_as,
};
use incular_widgets::EditableText;

const CARET: Color = Color::rgba(255, 0, 0, 255);

fn painted_caret(frame: &DisplayList) -> Vec<Rect> {
    frame
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color: CARET } => Some(*rect),
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(CARET),
            } => Some(rrect.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn every_affinity_and_platform_reports_the_caret_it_actually_paints() {
    const FAMILY: &str = "FlutterTest cursor rectangle affinities";
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    let source = format!("test{}\n2nd line\n\n", " ".repeat(50));
    let viewport = Constraints::tight(Size::new(800., 600.));
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let controller = TextEditingController::with_text(source.clone());
        controller.set_selection(TextSelection::collapsed(0));
        let edit = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .autofocus(true)
            .style(TextStyle::new().font_family(FAMILY).font_size(20.))
            .text_align(TextAlign::Center)
            .cursor_color(CARET)
            .max_lines(None);
        let mut runtime = Runtime::new(edit.into()).unwrap();
        runtime.set_debug_deterministic_cursor(true);
        runtime.set_text_target_platform(platform);
        runtime.run_frame(viewport).unwrap();
        let field = runtime.focused_element().unwrap();
        for offset in 0..=source.len() {
            for affinity in [TextAffinity::Upstream, TextAffinity::Downstream] {
                controller.set_selection_with_affinity(TextSelection::collapsed(offset), affinity);
                let (frame, _) = runtime.run_frame(viewport).unwrap();
                let reported = runtime
                    .tree()
                    .editable_local_caret_rect(field, offset, affinity)
                    .unwrap();
                assert_eq!(
                    painted_caret(&frame),
                    [reported],
                    "{platform:?} offset {offset} {affinity:?}",
                );
            }
        }
    }
}

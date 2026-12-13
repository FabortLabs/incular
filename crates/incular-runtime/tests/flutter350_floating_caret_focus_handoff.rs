use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_platform::{
    FloatingCursorDragState as Drag, FlutterFloatingCursorPoint, TextInputCommand,
};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection, TextStyle, register_application_font_as};
use incular_widgets::{Column, EditableText, FocusNode, Widget};

const OLD: Color = Color::rgba(34, 68, 238, 255);
const FLOATING: Color = Color::rgba(34, 68, 238, 191);
const NEW: Color = Color::rgba(238, 68, 34, 255);

fn painted_floating(list: &DisplayList) -> bool {
    list.commands().iter().any(|command| {
        matches!(
            command,
            PaintCommand::RRect {
                brush: Brush::Solid(FLOATING),
                ..
            }
        )
    })
}

#[test]
fn a_stale_floating_reset_never_reclaims_a_newly_focused_editors_connection() {
    const FONT: &str = "FlutterTest floating cursor focus handoff";
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    register_application_font_as(FONT, std::fs::read(font).unwrap());
    let view = Constraints::tight(Size::new(800., 600.));
    for preserve_range in [false, true] {
        let original = TextEditingController::with_text("ABCDEFGHIJ");
        let next = TextEditingController::with_text("Second editor");
        let original_focus = FocusNode::new();
        let next_focus = FocusNode::new();
        let causes = Rc::new(RefCell::new(Vec::new()));
        let calls = causes.clone();
        let style = TextStyle::new().font_family(FONT).font_size(14.);
        original.set_selection(TextSelection::collapsed(0));
        let first = EditableText::new(original.clone())
            .focus_node(original_focus.clone())
            .autofocus(true)
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .cursor_color(OLD)
            .on_selection_changed(move |_, cause| calls.borrow_mut().push(cause));
        let second = EditableText::new(next.clone())
            .focus_node(next_focus.clone())
            .text_direction(TextDirection::Ltr)
            .style(style)
            .cursor_color(NEW);
        let mut runtime =
            Runtime::new(Column::new([Widget::from(first), Widget::from(second)]).into()).unwrap();
        runtime.set_debug_deterministic_cursor(true);
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
        let now = Instant::now();
        runtime.run_frame_at(view, now).unwrap();
        assert!(original_focus.has_primary_focus());
        let client = |commands: Vec<_>| {
            commands
                .into_iter()
                .find_map(|command| match command {
                    TextInputCommand::SetClient { configuration, .. } => Some(configuration.client),
                    _ => None,
                })
                .expect("focused editor gets a host client")
        };
        let old = client(runtime.take_text_input_commands());
        for (state, offset) in [
            (Drag::Start, Offset::ZERO),
            (Drag::Update, Offset::new(55., 0.)),
        ] {
            assert!(
                runtime
                    .update_floating_cursor_at(FlutterFloatingCursorPoint { state, offset }, now)
            );
        }
        assert!(painted_floating(
            &runtime.run_frame_at(view, now).unwrap().0
        ));
        let original_selection = if preserve_range {
            TextSelection { base: 0, extent: 2 }
        } else {
            TextSelection::collapsed(0)
        };
        original.set_selection(original_selection);
        causes.borrow_mut().clear();
        assert!(runtime.update_floating_cursor_at(
            FlutterFloatingCursorPoint {
                state: Drag::End,
                offset: Offset::ZERO
            },
            now,
        ));
        let _ = runtime
            .run_frame_at(view, now + Duration::from_millis(60))
            .unwrap();
        runtime.take_text_input_commands();
        next_focus.request_focus();
        let (frame, _) = runtime
            .run_frame_at(view, now + Duration::from_millis(60))
            .unwrap();
        assert!(next_focus.has_primary_focus());
        assert!(!painted_floating(&frame));
        let switched = runtime.take_text_input_commands();
        assert!(
            !switched.is_empty(),
            "focus transfer emitted no host commands after {old:?}"
        );
        let new = client(switched);
        assert_ne!(old, new);
        let (frame, _) = runtime
            .run_frame_at(view, now + Duration::from_millis(126))
            .unwrap();
        assert!(next_focus.has_primary_focus());
        assert!(!original_focus.has_focus());
        assert_eq!(original.selection(), original_selection);
        assert_eq!(next.selection(), TextSelection::collapsed(13));
        assert!(causes.borrow().is_empty());
        assert!(!painted_floating(&frame));
        let late = runtime.take_text_input_commands();
        assert!(
            !late.iter().any(|command| matches!(
                command,
                TextInputCommand::Clear { .. }
                    | TextInputCommand::SetClient { .. }
                    | TextInputCommand::Show { .. }
            )),
            "stale reset retargeted the platform keyboard: {late:?}"
        );
    }
}

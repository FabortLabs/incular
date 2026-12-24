//! What an embedder needs to let a pencil write in a field.

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_platform::{
    FlutterMountedScribbleTargets, HandwritingEvent, PlatformEvent, TextInputClientId,
    TextInputState,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_widgets::{Column, EditableText, FocusNode, Padding, internal::TextEditingController};

fn limits() -> Constraints {
    Constraints::tight(Size::new(400., 300.))
}

fn everywhere() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(400., 300.))
}

#[test]
fn a_pencil_focuses_a_field_and_writes_in_it() {
    let text = TextEditingController::with_text("one two");
    let [first, second] = [FocusNode::new(), FocusNode::new()];
    let field = |text: &TextEditingController, focus: &FocusNode| {
        EditableText::new(text.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(200., 40.))
    };
    let mut runtime = Runtime::new(
        Padding::all(
            10.,
            Column::new([
                field(&TextEditingController::new(), &first),
                field(&text, &second),
            ]),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    runtime.run_frame(limits()).unwrap();
    assert!(runtime.text_input_geometry().is_none(), "nothing has focus");

    let targets = runtime.scribble_targets_in_rect(everywhere());
    let [_, (target, bounds)] = &targets[..] else {
        panic!("{targets:?}");
    };
    assert_eq!(bounds.size, Size::new(200., 40.));
    let position = bounds.origin + Offset::new(2., 5.);
    assert!(runtime.handle_handwriting(HandwritingEvent::Focus {
        target: target.clone(),
        position,
    }));
    runtime.run_frame(limits()).unwrap();
    assert!(second.has_focus());
    assert_eq!(text.selection().range().start, 0);

    let geometry = runtime.text_input_geometry().unwrap();
    assert_eq!(
        (geometry.origin, geometry.size),
        (bounds.origin, bounds.size)
    );
    let characters = geometry.characters.unwrap();
    let positions: Vec<_> = characters.iter().map(|each| each.position).collect();
    assert_eq!(positions, [0, 1, 2, 3, 4, 5, 6]);

    let client = geometry.client;
    assert!(runtime.handle_handwriting(HandwritingEvent::Writing(true)));
    runtime.handle_platform_event(PlatformEvent::TextEditingStateForClient {
        client,
        state: TextInputState {
            text: "one two".into(),
            selection_start: 4,
            selection_end: 7,
            composing: None,
        },
    });
    let selected = text.selection().range();
    assert_eq!((selected.start, selected.end), (4, 7));
    assert!(runtime.handle_handwriting(HandwritingEvent::Placeholder {
        client,
        shown: true
    }));
    assert!(
        !runtime.handle_handwriting(HandwritingEvent::Placeholder {
            client: TextInputClientId::new(99),
            shown: false
        }),
        "another connection"
    );
    assert!(!runtime.handle_handwriting(HandwritingEvent::Focus {
        target: "gone".into(),
        position,
    }));
}

//! Real editable handle input, independent of the read-only region route.
use std::time::Duration;

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_text::{TextAffinity, TextEditingController, TextSelection, TextStyle};
use incular_widgets::{Center, EditableText, FocusNode, SizedBox, internal::ElementId};

fn frame_editor(runtime: &mut Runtime, now: Instant, millis: u64) {
    runtime
        .run_frame_at(
            Constraints::tight(Size::new(800., 600.)),
            now + Duration::from_millis(millis),
        )
        .unwrap();
}

fn mount_editor(
    platform: TargetPlatform,
    height: f32,
) -> (
    Runtime,
    TextEditingController,
    FocusNode,
    Instant,
    ElementId,
) {
    let controller = TextEditingController::with_text("How are you?");
    controller.set_selection(TextSelection::new(4, 7));
    let focus = FocusNode::new();
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_family("monospace").font_size(96.))
        .selection_handles_builder(|_, _| SizedBox::shrink().into());
    let mut runtime =
        Runtime::new(Center::new(SizedBox::new().width(720.).height(height).child(editor)).into())
            .unwrap();
    runtime.set_text_target_platform(platform);
    let now = Instant::now();
    frame_editor(&mut runtime, now, 0);
    focus.request_focus();
    frame_editor(&mut runtime, now, 1);
    let field = runtime.focused_element().expect("editor focus");
    let geometry = runtime
        .tree()
        .text_field_selection_handle_geometry(field)
        .unwrap();
    runtime
        .tree()
        .text_field_selection_handles(field)
        .unwrap()
        .show(geometry);
    frame_editor(&mut runtime, now, 2);
    (runtime, controller, focus, now, field)
}

#[test]
fn two_touch_contacts_control_only_their_own_editable_handles() {
    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let (mut runtime, controller, focus, now, field) = mount_editor(platform, 180.);
        let frame = |runtime: &mut Runtime, millis| frame_editor(runtime, now, millis);
        let bounds = runtime
            .tree()
            .text_field_selection_handles(field)
            .unwrap()
            .handles()
            .unwrap();
        let start = bounds.start.anchor;
        let end = bounds.end.unwrap().anchor;
        let at_char = |offset| {
            runtime
                .tree()
                .text_field_offset_rect(field, offset, TextAffinity::Downstream)
                .unwrap()
                .origin
                .x
        };
        let start_move = Offset::new(at_char(3) - at_char(4), 0.);
        let end_move = Offset::new((at_char(9) - at_char(7)) * 0.5, 0.);
        let send = |runtime: &mut Runtime, id, phase, position, ms| {
            runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: id,
                    device: 2,
                    kind: PointerDeviceKind::Touch,
                    phase,
                    position,
                    buttons: if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                    sample: PointerSampleMetadata::default(),
                },
                now + Duration::from_millis(ms),
            );
        };
        let selected = || (controller.selection().start(), controller.selection().end());
        assert_eq!(selected(), (4, 7), "{platform:?}");
        send(&mut runtime, 11, PointerPhase::Down, start, 10);
        frame(&mut runtime, 12);
        send(&mut runtime, 11, PointerPhase::Move, start + start_move, 16);
        assert_eq!(selected(), (3, 7), "{platform:?}");
        send(&mut runtime, 12, PointerPhase::Down, end, 20);
        frame(&mut runtime, 24);
        send(&mut runtime, 12, PointerPhase::Move, end + end_move, 28);
        let parallel = platform == TargetPlatform::Android;
        assert_eq!(
            selected(),
            (3, if parallel { 8 } else { 7 }),
            "{platform:?}"
        );
        send(&mut runtime, 11, PointerPhase::Up, start + start_move, 32);
        frame(&mut runtime, 36);
        send(
            &mut runtime,
            12,
            PointerPhase::Move,
            end + end_move + end_move,
            40,
        );
        assert_eq!(selected(), (3, 9), "{platform:?}");
        send(
            &mut runtime,
            12,
            PointerPhase::Up,
            end + end_move + end_move,
            44,
        );
        assert!(focus.has_primary_focus());
    }
}

#[test]
fn editable_handle_grips_accept_unknown_but_not_inverted_stylus() {
    use incular_widgets::internal::TextSelectionHandleEndpoint;
    for kind in [
        PointerDeviceKind::Unknown,
        PointerDeviceKind::InvertedStylus,
    ] {
        let (mut runtime, controller, _, now, field) = mount_editor(TargetPlatform::Android, 116.);
        let state = runtime.tree().text_field_selection_handles(field).unwrap();
        let geometry = state.handles().unwrap();
        let rect = runtime.tree().element_bounds(field).unwrap();
        let start = Offset::new(
            geometry.start.anchor.x,
            (rect.origin.y + rect.size.height + 1.).max(geometry.start.anchor.y + 5.),
        );
        assert_eq!(
            state.hit_test_endpoint(start),
            Some(TextSelectionHandleEndpoint::Start)
        );
        let at_char = |offset| {
            runtime
                .tree()
                .text_field_offset_rect(field, offset, TextAffinity::Downstream)
                .unwrap()
                .origin
                .x
        };
        let target = start + Offset::new(at_char(3) - at_char(4), 0.);
        for (phase, position, ms) in [
            (PointerPhase::Down, start, 10),
            (PointerPhase::Move, target, 16),
            (PointerPhase::Up, target, 20),
        ] {
            runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 2,
                    kind,
                    phase,
                    position,
                    buttons: if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                    sample: PointerSampleMetadata::default(),
                },
                now + Duration::from_millis(ms),
            );
        }
        frame_editor(&mut runtime, now, 22);
        let expected_start = if kind == PointerDeviceKind::Unknown {
            3
        } else {
            4
        };
        assert_eq!(
            controller.selection(),
            TextSelection::new(expected_start, 7),
            "{kind:?}"
        );
    }
}

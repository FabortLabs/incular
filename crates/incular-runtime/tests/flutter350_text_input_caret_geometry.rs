//! Retained editor to native IME geometry, using the pinned Ahem advances.
use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_platform::{TextInputClientId, TextInputCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection, TextStyle, register_application_font_as};
use incular_widgets::{EditableText, FocusNode};

fn runtime(controller: &TextEditingController) -> Option<Runtime> {
    const FAMILY: &str = "Pinned IME caret Ahem";
    let ahem = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")?;
    register_application_font_as(FAMILY, std::fs::read(ahem).expect("read pinned Ahem"));
    let mut result = Runtime::new(
        EditableText::new(controller.clone())
            .autofocus(true)
            .focus_node(FocusNode::new())
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(FAMILY).font_size(14.))
            .into(),
    )
    .unwrap();
    result.set_text_shortcut_platform(TextShortcutPlatform::Android);
    Some(result)
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight_for(Some(1600.), None))
        .unwrap();
}

fn geometry(command: &TextInputCommand) -> Option<(TextInputClientId, Rect)> {
    match command {
        TextInputCommand::SetClient {
            configuration,
            caret_rect,
            ..
        } => Some((configuration.client, *caret_rect)),
        TextInputCommand::SetCaretRect { client, rect } => Some((*client, *rect)),
        _ => None,
    }
}

#[test]
fn forward_and_reverse_selections_anchor_the_native_ime_at_the_same_start() {
    let controller = TextEditingController::with_text("a".repeat(100));
    controller.set_selection(TextSelection::new(10, 30));
    let Some(mut runtime) = runtime(&controller) else {
        return;
    };
    frame(&mut runtime);
    let initial = runtime.take_text_input_commands();
    let (client, caret) = initial.iter().filter_map(geometry).next_back().unwrap();
    assert_eq!(caret.origin, Offset::new(140., 0.));
    let root = runtime.focused_element().unwrap();
    let visual = runtime
        .tree()
        .text_field_input_geometry(root)
        .unwrap()
        .caret_rect;
    assert_eq!(
        visual.origin,
        Offset::new(420., 0.),
        "visual caret follows the extent"
    );

    controller.set_selection(TextSelection::new(30, 10));
    frame(&mut runtime);
    let reversed = runtime.take_text_input_commands();
    assert!(reversed.iter().any(|command| matches!(command,
        TextInputCommand::Update { client: id, state }
        if *id == client && state.selection_start == 30 && state.selection_end == 10
    )));
    assert!(
        reversed
            .iter()
            .filter_map(geometry)
            .all(|(id, rect)| id == client && rect == caret),
        "reversing a selection must not move the host anchor: {reversed:?}"
    );

    controller.set_selection(TextSelection::new(30, 12));
    frame(&mut runtime);
    let moved = runtime.take_text_input_commands();
    let next = moved.iter().filter_map(geometry).next_back().unwrap();
    assert_eq!(next.0, client);
    assert_eq!(next.1.origin, Offset::new(168., 0.));
}

#[test]
fn native_ime_caret_has_the_actual_cursor_size_and_only_updates_when_needed() {
    let controller = TextEditingController::with_text("a".repeat(50));
    let Some(mut runtime) = runtime(&controller) else {
        return;
    };
    frame(&mut runtime);
    let commands = runtime.take_text_input_commands();
    let (client, caret) = commands.iter().filter_map(geometry).next_back().unwrap();
    assert_eq!(
        caret,
        Rect::from_origin_size(Offset::new(700., 0.), Size::new(2., 14.))
    );

    frame(&mut runtime);
    assert!(
        !runtime
            .take_text_input_commands()
            .iter()
            .any(|command| geometry(command).is_some())
    );

    controller.set_selection(TextSelection::collapsed(0));
    frame(&mut runtime);
    let moved = runtime.take_text_input_commands();
    assert_eq!(
        moved.iter().filter_map(geometry).next_back(),
        Some((
            client,
            Rect::from_origin_size(Offset::ZERO, Size::new(2., 14.))
        )),
    );
}

#[test]
fn native_ime_updates_the_projected_caret_without_reattaching_the_editor() {
    use incular_config::Alignment;
    use incular_core::Matrix4;
    use incular_widgets::{Align, SizedBox, Transform, Widget};

    const FAMILY: &str = "Pinned projective IME Ahem";
    let Some(ahem) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(ahem).expect("read pinned Ahem"));
    let focus = FocusNode::new();
    let controller = TextEditingController::with_text("a".repeat(10));
    controller.set_selection(TextSelection::collapsed(10));
    let child = Widget::from(
        EditableText::new(controller)
            .autofocus(true)
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(FAMILY).font_size(14.)),
    );
    let scene = |strength| {
        let mut matrix = *Matrix4::IDENTITY.columns();
        matrix[7] = strength;
        let transformed = Transform::from_matrix4(
            Matrix4::from_columns(matrix),
            SizedBox::new().width(400.).child(child.clone()),
        )
        .unwrap();
        Widget::from(Align::new(Alignment::TOP_LEFT, transformed))
    };
    let mut runtime = Runtime::new(scene(0.01)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let view = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(view).unwrap();
    let root = runtime.tree().root().unwrap();
    let owner = runtime.focused_element().unwrap();
    assert!(focus.has_primary_focus());
    let initial = runtime.take_text_input_commands();
    let (client, original) = initial.iter().filter_map(geometry).next_back().unwrap();
    let check = |rect: Rect, divisor: f32| {
        let [left, top, right, bottom] = [
            rect.origin.x,
            rect.origin.y,
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ];
        for (actual, expected) in
            [left, top, right, bottom]
                .into_iter()
                .zip([140. / divisor, 0., 142., 14. / divisor])
        {
            assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
        }
    };
    check(original, 1.14);

    runtime.schedule_update(root, scene(0.02)).unwrap();
    runtime.run_frame(view).unwrap();
    assert_eq!(runtime.focused_element(), Some(owner));
    assert!(focus.has_primary_focus());
    let after = runtime.take_text_input_commands();
    let [
        TextInputCommand::SetCaretRect {
            client: current,
            rect,
        },
    ] = after.as_slice()
    else {
        panic!("expected one caret-only update, got {after:?}");
    };
    assert_eq!(*current, client);
    check(*rect, 1.28);
}

#[test]
fn a_projected_glyph_touch_focuses_the_editor_at_the_correct_byte() {
    use incular_config::Alignment;
    use incular_core::{
        Matrix4, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, time::Instant,
    };
    use incular_widgets::{Align, RawPointerEvent, SizedBox, Transform};

    const FAMILY: &str = "Pinned perspective touch Ahem";
    let Some(ahem) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(ahem).expect("read pinned Ahem"));
    let focus = FocusNode::new();
    let controller = TextEditingController::with_text("a".repeat(10));
    controller.set_selection(TextSelection::collapsed(0));
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_family(FAMILY).font_size(14.));
    let mut matrix = *Matrix4::IDENTITY.columns();
    matrix[7] = 0.01;
    let editor = Transform::from_matrix4(
        Matrix4::from_columns(matrix),
        SizedBox::new().width(400.).child(editor),
    )
    .unwrap();
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, editor).into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let view = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(view, start).unwrap();
    assert!(!focus.has_primary_focus());
    let painted = Offset::new(75., 12. / 1.12);
    assert!(runtime.tree().text_field_at(painted).is_some());
    for (step, phase) in [PointerPhase::Down, PointerPhase::Up]
        .into_iter()
        .enumerate()
    {
        let _ = runtime.handle_raw_pointer_event(
            RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                painted,
                phase,
                start + std::time::Duration::from_millis(1 + step as u64),
            )
            .with_button(Some(PRIMARY_POINTER_BUTTON)),
        );
    }
    runtime
        .run_frame_at(view, start + std::time::Duration::from_millis(16))
        .unwrap();
    assert!(focus.has_primary_focus());
    assert_eq!(controller.selection(), TextSelection::collapsed(6));
}

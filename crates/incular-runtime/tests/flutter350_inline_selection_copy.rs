//! Flutter 3.50.0 SelectableRegion copy across a WidgetSpan on one line.
use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::{MemoryClipboard, TransferFormat, TransferReadRequest};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{RichText, TextSpan, TextStyle, WidgetSpan, WidgetSpanAlignment};
use incular_widgets::{
    Align, Directionality, RichParagraph, SelectionAreaController, Text, Widget,
};

#[test]
fn copy_select_all_interleaves_inline_widget_text_in_the_paragraph() {
    let marker = 43;
    let style = TextStyle::new().font_size(10.);
    let span = TextSpan::empty()
        .child(TextSpan::new("Hello my name is ").style(style.clone()))
        .child(WidgetSpan::new(marker).alignment(WidgetSpanAlignment::Middle))
        .child(TextSpan::new(".").style(style.clone()));
    let paragraph = Widget::from(
        RichParagraph::new(RichText::new(span)).child(
            marker,
            Text::new("Dash")
                .text_direction(TextDirection::Ltr)
                .style(style),
        ),
    )
    .with_key(77_u64);
    let controller = SelectionAreaController::new();
    let content = Directionality::new(TextDirection::Ltr, Align::new(Alignment::CENTER, paragraph));
    let mut runtime = Runtime::new(Widget::selection_area(controller.clone(), content.into()))
        .expect("retained region");
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime.set_clipboard(Box::<MemoryClipboard>::default());
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .expect("lay out the inline Text");

    let target = runtime.tree().element_with_key(&77_u64.into()).unwrap();
    let box_ = runtime.tree().element_bounds(target).unwrap();
    let position = box_.origin + Offset::new(0.5, box_.size.height * 0.5);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    assert_eq!(runtime.focused_element(), Some(target));
    for key in [Code::KeyA, Code::KeyC] {
        let mut event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), key);
        event.modifiers = Modifiers::CONTROL;
        let _ = runtime.handle_input(InputEvent::Key(event));
    }

    let clipboard = runtime
        .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
        .expect("copy wrote plain text");
    const EXPECTED: &str = "Hello my name is Dash.";
    assert_eq!(
        clipboard.plain_text_value().unwrap().as_deref(),
        Some(EXPECTED)
    );
    assert_eq!(controller.selected_text(), EXPECTED);
    assert_eq!(
        controller.selection().range,
        Some(incular_widgets::SelectedContentRange::new(
            0,
            EXPECTED.len()
        )),
    );
}

struct ParagraphScene {
    runtime: Runtime,
    controller: SelectionAreaController,
    now: incular_core::time::Instant,
}

impl ParagraphScene {
    fn new(platform: TextShortcutPlatform, content: impl Into<Widget>) -> Self {
        let controller = SelectionAreaController::new();
        let mut runtime = Runtime::new(Widget::selection_area(
            controller.clone(),
            Directionality::new(TextDirection::Ltr, content).into(),
        ))
        .unwrap();
        runtime.set_text_shortcut_platform(platform);
        runtime.set_clipboard(Box::<MemoryClipboard>::default());
        let mut scene = Self {
            runtime,
            controller,
            now: incular_core::time::Instant::now(),
        };
        scene.frame();
        scene
    }

    fn frame(&mut self) {
        self.now += std::time::Duration::from_millis(16);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.now)
            .unwrap();
    }

    fn offset_of(&self, key: &str, byte: usize) -> Offset {
        let tree = self.runtime.tree();
        let element = tree.element_with_key(&key.into()).unwrap();
        let rect = tree.element_bounds(element).unwrap();
        let layout = tree.text_layout(tree.render_id(element).unwrap()).unwrap();
        let (line, end) = if byte == 0 {
            (&layout.lines[0], 1)
        } else {
            (
                layout
                    .lines
                    .iter()
                    .find(|line| line.start < byte && byte <= line.end)
                    .unwrap(),
                byte,
            )
        };
        let [(left, right)] = line.selection_spans(line.start, end)[..] else {
            panic!("fixture must shape the supplied range on one left-to-right line");
        };
        let x = if byte == 0 { left } else { right };
        let point = rect.origin + Offset::new(x, line.top + line.height / 2.);
        assert_eq!(tree.selectable_text_position_at(element, point), Some(byte));
        point
    }

    fn finish_click(&mut self, point: Offset) {
        self.mouse(PointerPhase::Down, point);
        self.frame();
        self.mouse(PointerPhase::Up, point);
        self.frame();
    }

    fn selection_of(&self, key: &str) -> incular_text::TextSelection {
        let tree = self.runtime.tree();
        let id = tree.element_with_key(&key.into()).unwrap();
        tree.selectable_text_editing_value(id).unwrap().1
    }

    fn mouse(&mut self, phase: PointerPhase, position: Offset) {
        self.pointer(incular_core::PointerDeviceKind::Mouse, phase, position);
    }

    fn pointer(
        &mut self,
        kind: incular_core::PointerDeviceKind,
        phase: PointerPhase,
        position: Offset,
    ) {
        self.now += std::time::Duration::from_millis(6);
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind,
                buttons: u32::from(phase != PointerPhase::Up),
                button: match phase {
                    PointerPhase::Down | PointerPhase::Up => Some(1),
                    _ => None,
                },
                sample: Default::default(),
                phase,
                position,
            },
            self.now,
        );
    }
}

#[test]
fn double_click_selection_survives_desktop_application_focus_loss() {
    use incular_platform::{PlatformEvent, PlatformLifecycle};
    use incular_text::TextSelection;
    use incular_widgets::SelectedContentRange;

    for platform in [
        TextShortcutPlatform::Linux,
        TextShortcutPlatform::MacOs,
        TextShortcutPlatform::Windows,
    ] {
        let text = Widget::from(Text::new("How are you")).with_key("main");
        let mut scene = ParagraphScene::new(platform, Align::new(Alignment::CENTER, text));
        let lifecycle = |scene: &mut ParagraphScene, state| {
            let _ = scene
                .runtime
                .handle_platform_event(PlatformEvent::Lifecycle(state));
            scene.frame();
        };
        lifecycle(&mut scene, PlatformLifecycle::Active);
        let point = scene.offset_of("main", 2);
        let id = scene
            .runtime
            .tree()
            .element_with_key(&"main".into())
            .unwrap();
        scene.mouse(PointerPhase::Down, point);
        scene.frame();
        scene.mouse(PointerPhase::Up, point);
        scene.frame();
        scene.mouse(PointerPhase::Down, point);
        scene.frame();
        let selected = TextSelection::new(0, 3);
        let check = |scene: &ParagraphScene| {
            assert_eq!(
                scene
                    .runtime
                    .tree()
                    .selectable_text_editing_value(id)
                    .unwrap()
                    .1,
                selected,
                "{platform:?}"
            );
            assert_eq!(scene.controller.selected_text(), "How", "{platform:?}");
            assert_eq!(
                scene.controller.selection().range,
                Some(SelectedContentRange::new(0, 3))
            );
        };
        check(&scene);
        scene.mouse(PointerPhase::Up, point);
        scene.frame();
        check(&scene);
        assert_eq!(scene.runtime.focused_element(), Some(id));
        lifecycle(&mut scene, PlatformLifecycle::Inactive);
        assert_eq!(scene.runtime.focused_element(), None);
        check(&scene);
        lifecycle(&mut scene, PlatformLifecycle::Active);
        assert_eq!(scene.runtime.focused_element(), Some(id));
        check(&scene);
    }
}

#[test]
fn native_mouse_drag_copy_preserves_partial_endpoints_across_three_paragraphs() {
    use incular_widgets::Column;

    use incular_config::TargetPlatform;
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Windows,
        TargetPlatform::Linux,
    ] {
        let text = |label, key: &'static str| Widget::from(Text::new(label)).with_key(key);
        let mut scene = ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Column::new([
                text("How are you?", "first"),
                text("Good, and you?", "middle"),
                text("Fine, thank you.", "last"),
            ]),
        );
        scene.runtime.set_text_target_platform(platform);
        let from = scene.offset_of("first", 2);
        let to = scene.offset_of("last", 6);
        scene.mouse(PointerPhase::Down, from);
        scene.frame();
        scene.mouse(PointerPhase::Move, to);
        scene.mouse(PointerPhase::Up, to);

        let mut copy =
            KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), Code::KeyC);
        copy.modifiers = Modifiers::CONTROL;
        let _ = scene
            .runtime
            .handle_input_at(InputEvent::Key(copy), scene.now);
        let transfer = scene
            .runtime
            .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
            .expect("ctrl+C sent the selection to the clipboard");
        let expected = "w are you?Good, and you?Fine, ";
        assert_eq!(
            transfer.plain_text_value().unwrap().as_deref(),
            Some(expected),
            "{platform:?}"
        );
        assert_eq!(scene.controller.selected_text(), expected);
    }
}

#[test]
fn a_double_click_drags_by_words_on_one_paragraph_and_resets_after_movement() {
    use incular_text::TextSelection;

    let label = Widget::from(Text::new("How are you")).with_key("line");
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Align::new(Alignment::CENTER, label),
    );
    let point = scene.offset_of("line", 2);
    scene.finish_click(point);
    scene.mouse(PointerPhase::Down, point);
    assert_eq!(scene.selection_of("line"), TextSelection::new(0, 3));
    for (at, extent) in [(3, 4), (4, 7), (7, 8), (8, 11), (1, 3)] {
        let position = scene.offset_of("line", at);
        scene.mouse(PointerPhase::Move, position);
        assert_eq!(
            scene.selection_of("line"),
            TextSelection::new(0, extent),
            "at {at}"
        );
    }
    scene.mouse(PointerPhase::Up, scene.offset_of("line", 1));
    let center = scene.offset_of("line", 5);
    scene.finish_click(center);
    assert_eq!(scene.selection_of("line"), TextSelection::collapsed(5));
    scene.now += std::time::Duration::from_millis(300);
    scene.finish_click(center);
    scene.mouse(PointerPhase::Down, center);
    assert_eq!(scene.selection_of("line"), TextSelection::new(4, 7));
    let outside = center + Offset::new(0., 200.);
    scene.mouse(PointerPhase::Move, outside);
    assert_eq!(scene.selection_of("line"), TextSelection::new(4, 11));
    scene.mouse(PointerPhase::Up, outside);
}

#[test]
fn triple_click_drag_uses_logical_paragraphs_not_visual_wrap_boundaries() {
    use incular_text::TextSelection;

    const TEXT: &str = concat!(
        "Hello world this is some long piece of text ",
        "that will represent a long paragraph, when triple clicking this block ",
        "of text all of it will be selected.\n",
        "This will be the start of a new line. When triple clicking this block ",
        "of text all of it should be selected."
    );
    let label = Widget::from(Text::new(TEXT)).with_key("main");
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Align::new(Alignment::CENTER, label),
    );
    let point = scene.offset_of("main", 2);
    scene.finish_click(point);
    scene.finish_click(point);
    scene.mouse(PointerPhase::Down, point);
    assert_eq!(scene.selection_of("main"), TextSelection::new(0, 150));
    for (at, extent) in [(155, 257), (170, 257), (1, 150)] {
        let pos = scene.offset_of("main", at);
        scene.mouse(PointerPhase::Move, pos);
        assert_eq!(
            scene.selection_of("main"),
            TextSelection::new(0, extent),
            "at {at}"
        );
    }
    scene.mouse(PointerPhase::Up, scene.offset_of("main", 1));
    scene.now += std::time::Duration::from_millis(300);
    let next = scene.offset_of("main", 151);
    scene.finish_click(next);
    assert_eq!(scene.selection_of("main"), TextSelection::collapsed(151));
    scene.now += std::time::Duration::from_millis(300);
    scene.finish_click(next);
    scene.finish_click(next);
    scene.mouse(PointerPhase::Down, next);
    assert_eq!(scene.selection_of("main"), TextSelection::new(150, 257));
    let outside = scene.offset_of("main", 5) + Offset::new(0., -200.);
    scene.mouse(PointerPhase::Move, outside);
    assert_eq!(scene.selection_of("main"), TextSelection::new(257, 0));
    scene.mouse(PointerPhase::Up, outside);
}

#[test]
fn double_click_drag_moves_by_whole_words_across_labels_and_clears_retired_ranges() {
    let text = |label, key: &'static str| Widget::from(Text::new(label)).with_key(key);
    let new = || {
        ParagraphScene::new(
            TextShortcutPlatform::Linux,
            incular_widgets::Column::new([
                text("How are you?", "first"),
                text("Good, and you?", "middle"),
                text("Fine, thank you.", "last"),
            ]),
        )
    };
    // Grow across three widgets, then shrink to the first widget again.
    let mut scene = new();
    let from = scene.offset_of("first", 2);
    scene.finish_click(from);
    scene.mouse(PointerPhase::Down, from);
    assert_eq!(scene.controller.selected_text(), "How");
    for (key, at, expected) in [
        ("first", 4, "How are"),
        ("middle", 5, "How are you?Good, "),
        ("last", 6, "How are you?Good, and you?Fine, thank"),
        ("middle", 5, "How are you?Good, "),
        ("first", 4, "How are"),
    ] {
        let point = scene.offset_of(key, at);
        scene.mouse(PointerPhase::Move, point);
        assert_eq!(scene.controller.selected_text(), expected);
    }
    scene.mouse(PointerPhase::Up, scene.offset_of("first", 4));

    let mut scene = new();
    let from = scene.offset_of("last", 10);
    scene.finish_click(from);
    scene.mouse(PointerPhase::Down, from);
    assert_eq!(scene.controller.selected_text(), "thank");
    for (key, at, expected) in [
        ("last", 4, ", thank"),
        ("middle", 5, " and you?Fine, thank"),
        ("first", 6, "are you?Good, and you?Fine, thank"),
    ] {
        let point = scene.offset_of(key, at);
        scene.mouse(PointerPhase::Move, point);
        assert_eq!(scene.controller.selected_text(), expected);
    }
    let range = scene.controller.selection().range.unwrap();
    assert!(
        range.start_offset > range.end_offset,
        "the anchor must stay at the trailing edge"
    );
    scene.mouse(PointerPhase::Up, scene.offset_of("first", 6));
}

fn region_keyboard_shortcut(runtime: &mut Runtime, key: Code, modifiers: Modifiers) {
    let logical = KeyboardKey::Named(NamedKey::Unidentified);
    let mut down = KeyboardEvent::key_down(logical.clone(), key);
    down.modifiers = modifiers;
    let _ = runtime.handle_input(InputEvent::Key(down));
    let mut up = KeyboardEvent::key_up(logical, key);
    up.modifiers = modifiers;
    let _ = runtime.handle_input(InputEvent::Key(up));
}

#[test]
fn focus_scopes_route_select_all_to_the_editor_or_to_the_region_without_leaking() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;
    use incular_widgets::{
        Column, EditableText, FocusNode, SelectableRegion, TextEditingController,
    };

    for (platform, modifier) in [
        (TargetPlatform::Android, Modifiers::CONTROL),
        (TargetPlatform::Fuchsia, Modifiers::CONTROL),
        (TargetPlatform::Linux, Modifiers::CONTROL),
        (TargetPlatform::Windows, Modifiers::CONTROL),
        (TargetPlatform::Ios, Modifiers::META),
        (TargetPlatform::MacOs, Modifiers::META),
    ] {
        let region_focus = FocusNode::new();
        let editor_focus = FocusNode::new();
        let selection = SelectionAreaController::new();
        let editing = TextEditingController::with_text("I am fine, thank you.");
        let region = SelectableRegion::new(Column::new([
            Widget::from(Text::new("How are you?")),
            Text::new("Good, and you?").into(),
            EditableText::new(editing.clone())
                .focus_node(editor_focus.clone())
                .into(),
        ]))
        .focus_node(region_focus.clone())
        .controller(selection.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, region).into()).unwrap();
        runtime.set_text_target_platform(platform);
        runtime.set_clipboard(Box::<MemoryClipboard>::default());
        let bounds = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(bounds).unwrap();

        editor_focus.request_focus();
        runtime.run_frame(bounds).unwrap();
        assert!(editor_focus.has_primary_focus(), "{platform:?}");
        region_keyboard_shortcut(&mut runtime, Code::KeyA, modifier);
        assert_eq!(
            editing.selection(),
            TextSelection::new(0, 21),
            "{platform:?}"
        );
        assert!(selection.selected_content().is_none(), "{platform:?}");

        region_focus.request_focus();
        runtime.run_frame(bounds).unwrap();
        assert!(region_focus.has_primary_focus(), "{platform:?}");
        assert!(!editor_focus.has_focus(), "{platform:?}");
        editing.clear_selection();
        region_keyboard_shortcut(&mut runtime, Code::KeyA, modifier);
        assert_eq!(editing.selection_if_set(), None, "{platform:?}");
        assert_eq!(
            selection.selected_text(),
            "How are you?Good, and you?",
            "{platform:?}"
        );

        // The region still receives keyboard copy when it, rather than a
        // particular paragraph, owns the keyboard's focus.
        region_keyboard_shortcut(&mut runtime, Code::KeyC, modifier);
        let clipboard = runtime
            .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
            .unwrap();
        assert_eq!(
            clipboard.plain_text_value().unwrap().as_deref(),
            Some("How are you?Good, and you?")
        );
    }
}

#[test]
fn focused_region_selects_all_paragraphs_without_a_pointer_press() {
    use incular_config::TargetPlatform;
    use incular_widgets::{Column, FocusNode, SelectableRegion, SelectedContentRange};
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Linux,
        TargetPlatform::Windows,
    ] {
        let focus = FocusNode::new();
        let selection = SelectionAreaController::new();
        let region = SelectableRegion::new(Column::new([
            Text::new("How are you?"),
            Text::new("Good, and you?"),
            Text::new("Fine, thank you."),
        ]))
        .focus_node(focus.clone())
        .controller(selection.clone());
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, region).into()).unwrap();
        runtime.set_text_target_platform(platform);
        let bounds = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame(bounds).unwrap();
        focus.request_focus();
        runtime.run_frame(bounds).unwrap();
        assert!(focus.has_primary_focus());
        assert!(selection.selected_content().is_none());
        region_keyboard_shortcut(&mut runtime, Code::KeyA, Modifiers::CONTROL);
        assert_eq!(
            selection.selected_text(),
            "How are you?Good, and you?Fine, thank you."
        );
        assert_eq!(
            selection.selection().range,
            Some(SelectedContentRange::new(0, 42))
        );
    }
}

#[test]
fn desktop_shift_click_moves_only_the_extent_across_labels_and_without_an_anchor() {
    use incular_text::TextSelection;
    use incular_widgets::{Column, SelectedContentRange, SelectionStatus};

    let child = |label, key: &'static str| Widget::from(Text::new(label)).with_key(key);
    for platform in [
        TextShortcutPlatform::Linux,
        TextShortcutPlatform::MacOs,
        TextShortcutPlatform::Windows,
    ] {
        let new = || {
            ParagraphScene::new(
                platform,
                Column::new([
                    child("How are you?", "first"),
                    child("Good, and you?", "middle"),
                    child("Fine, thank you.", "last"),
                ]),
            )
        };
        let shift = |scene: &mut ParagraphScene, down| {
            let logical = KeyboardKey::Named(NamedKey::Shift);
            let key = if down {
                KeyboardEvent::key_down(logical, Code::ShiftLeft)
            } else {
                KeyboardEvent::key_up(logical, Code::ShiftLeft)
            };
            let _ = scene
                .runtime
                .handle_input_at(InputEvent::Key(key), scene.now);
        };

        let mut scene = new();
        let initial = scene.offset_of("first", 9);
        scene.finish_click(initial);
        assert_eq!(scene.selection_of("first"), TextSelection::collapsed(9));
        shift(&mut scene, true);
        for (key, at, extent, expected) in [
            ("middle", 5, 17, "ou?Good,"),
            ("last", 13, 39, "ou?Good, and you?Fine, thank y"),
            ("first", 4, 4, "are y"),
            ("first", 0, 0, "How are y"),
        ] {
            // Distinct clicks after the preceding gesture has settled,
            // not a consecutive mouse multi-click series.
            scene.now += std::time::Duration::from_millis(310);
            let point = scene.offset_of(key, at);
            scene.finish_click(point);
            assert_eq!(
                scene.controller.selection().range,
                Some(SelectedContentRange::new(9, extent)),
                "{platform:?} at {key}:{at}"
            );
            assert_eq!(
                scene.controller.selected_text(),
                expected,
                "{platform:?} at {key}:{at}"
            );
        }
        shift(&mut scene, false);

        let mut uninitialized = new();
        let initial = uninitialized.offset_of("first", 9);
        shift(&mut uninitialized, true);
        uninitialized.finish_click(initial);
        assert_eq!(
            uninitialized.selection_of("first"),
            TextSelection::collapsed(9)
        );
        let details = uninitialized.controller.selection();
        assert_eq!(details.range, Some(SelectedContentRange::new(9, 9)));
        assert_eq!(details.status, SelectionStatus::Collapsed);
        assert!(uninitialized.controller.selected_content().is_none());
        shift(&mut uninitialized, false);
    }
}

#[test]
fn a_new_single_click_clears_every_other_paragraphs_selection() {
    use incular_text::TextSelection;
    use incular_widgets::{Column, SelectedContentRange, SelectionStatus};
    let text = |label, key: &'static str| Widget::from(Text::new(label)).with_key(key);
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Column::new([
            text("How are you?", "first"),
            text("Good, and you?", "middle"),
            text("Fine, thank you.", "last"),
        ]),
    );
    for (key, byte, absolute) in [("first", 2, 2), ("middle", 5, 17), ("last", 13, 39)] {
        scene.now += std::time::Duration::from_millis(310);
        let point = scene.offset_of(key, byte);
        scene.finish_click(point);
        for id in ["first", "middle", "last"] {
            assert_eq!(
                scene.selection_of(id),
                TextSelection::collapsed(if id == key { byte } else { 0 })
            );
        }
        let details = scene.controller.selection();
        assert_eq!(
            details.range,
            Some(SelectedContentRange::new(absolute, absolute))
        );
        assert_eq!(details.status, SelectionStatus::Collapsed);
        assert!(scene.controller.selected_content().is_none());
    }
}

#[test]
fn physical_mouse_drag_selects_characters_in_one_paragraph_on_all_target_platforms() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Fuchsia,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let label = Widget::from(Text::new("How are you")).with_key("line");
        let mut scene = ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Align::new(Alignment::CENTER, label),
        );
        scene.runtime.set_text_target_platform(platform);
        let start = scene.offset_of("line", 2);
        scene.mouse(PointerPhase::Down, start);
        for offset in [4, 6, 1] {
            let point = scene.offset_of("line", offset);
            scene.mouse(PointerPhase::Move, point);
            assert_eq!(
                scene.selection_of("line"),
                TextSelection::new(2, offset),
                "{platform:?}"
            );
        }
        scene.mouse(PointerPhase::Up, scene.offset_of("line", 1));
        let fresh = scene.offset_of("line", 5);
        scene.mouse(PointerPhase::Down, fresh);
        if matches!(
            platform,
            TargetPlatform::Linux | TargetPlatform::MacOs | TargetPlatform::Windows
        ) {
            assert_eq!(scene.selection_of("line"), TextSelection::collapsed(5));
        } else {
            scene.mouse(PointerPhase::Move, scene.offset_of("line", 6));
            assert_eq!(scene.selection_of("line"), TextSelection::new(5, 6));
        }
        scene.mouse(PointerPhase::Move, fresh + Offset::new(0., 200.));
        assert_eq!(
            scene.selection_of("line"),
            TextSelection::new(5, 11),
            "{platform:?}"
        );
        scene.mouse(PointerPhase::Up, fresh + Offset::new(0., 200.));
    }
}

#[test]
fn character_drag_crosses_three_labels_and_skips_disabled_text() {
    use incular_widgets::{Column, SelectedContentRange, SelectionContainer};

    let text = |label, key: &'static str| Widget::from(Text::new(label)).with_key(key);
    let new = |disabled| {
        let middle = text("Good, and you?", "middle");
        let middle = if disabled {
            SelectionContainer::disabled(middle).into()
        } else {
            middle
        };
        ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Column::new([
                text("How are you?", "first"),
                middle,
                text("Fine, thank you.", "last"),
            ]),
        )
    };
    for disabled in [false, true] {
        let mut scene = new(disabled);
        let middle = if disabled {
            "w are you?"
        } else {
            "w are you?Good,"
        };
        let last = if disabled {
            "w are you?Fine, "
        } else {
            "w are you?Good, and you?Fine, "
        };
        assert_eq!(
            scene.controller.registered_child_count(),
            if disabled { 2 } else { 3 }
        );
        let middle_id = scene
            .runtime
            .tree()
            .element_with_key(&"middle".into())
            .unwrap();
        assert_eq!(
            scene.runtime.tree().is_selectable_text(middle_id),
            !disabled
        );
        let start = scene.offset_of("first", 2);
        scene.mouse(PointerPhase::Down, start);
        for (label, byte, expected) in
            [("first", 4, "w "), ("middle", 5, middle), ("last", 6, last)]
        {
            let point = scene.offset_of(label, byte);
            scene.mouse(PointerPhase::Move, point);
            assert_eq!(
                scene.controller.selected_text(),
                expected,
                "disabled={disabled} at {label}"
            );
        }
        scene.mouse(PointerPhase::Up, scene.offset_of("last", 6));
    }

    let mut scene = new(false);
    let start = scene.offset_of("last", 10);
    scene.mouse(PointerPhase::Down, start);
    for (label, byte, extent, expected) in [
        ("last", 4, 30, ", than"),
        ("middle", 5, 17, " and you?Fine, than"),
        ("first", 6, 6, "e you?Good, and you?Fine, than"),
    ] {
        let point = scene.offset_of(label, byte);
        scene.mouse(PointerPhase::Move, point);
        assert_eq!(scene.controller.selected_text(), expected, "at {label}");
        assert_eq!(
            scene.controller.selection().range,
            Some(SelectedContentRange::new(36, extent))
        );
    }
    scene.mouse(PointerPhase::Up, scene.offset_of("first", 6));
}

#[test]
fn triple_click_drag_crosses_widgets_and_retains_direction_on_return_to_origin() {
    use incular_widgets::{Column, SelectedContentRange};

    const FIRST: &str = "How are you?\nThis is the first text widget.";
    const MIDDLE: &str = "Good, and you?\nThis is the second text widget.";
    const LAST: &str = "Fine, thank you.\nThis is the third text widget.";
    let combined = [FIRST, MIDDLE, LAST].concat();
    let text = |label, key: &'static str| Widget::from(Text::new(label)).with_key(key);
    let new = || {
        ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Column::new([
                text(FIRST, "first"),
                text(MIDDLE, "middle"),
                text(LAST, "last"),
            ]),
        )
    };
    let check = |scene: &ParagraphScene, anchor: usize, extent: usize| {
        assert_eq!(
            scene.controller.selection().range,
            Some(SelectedContentRange::new(anchor, extent))
        );
        assert_eq!(
            scene.controller.selected_text(),
            combined[anchor.min(extent)..anchor.max(extent)]
        );
    };
    type Move = (&'static str, usize, usize, usize);
    let cases: [&[Move]; 3] = [
        &[
            ("first", 2, 0, 13),
            ("first", 14, 0, 43),
            ("middle", 5, 0, 58),
            ("middle", 16, 0, 89),
            ("last", 6, 0, 106),
            ("last", 18, 0, 136),
        ],
        &[
            ("middle", 2, 43, 58),
            ("first", 14, 58, 13),
            ("first", 5, 58, 0),
            ("middle", 2, 58, 43),
            ("last", 6, 43, 106),
            ("last", 18, 43, 136),
            ("middle", 5, 43, 58),
        ],
        &[
            ("last", 18, 106, 136),
            ("last", 4, 136, 89),
            ("middle", 5, 136, 43),
            ("first", 6, 136, 0),
        ],
    ];
    for case in cases {
        let mut scene = new();
        let (key, offset, anchor, extent) = case[0];
        let start = scene.offset_of(key, offset);
        scene.finish_click(start);
        scene.finish_click(start);
        scene.mouse(PointerPhase::Down, start);
        check(&scene, anchor, extent);
        let mut previous = start;
        for &(key, byte, anchor, extent) in &case[1..] {
            previous = scene.offset_of(key, byte);
            scene.mouse(PointerPhase::Move, previous);
            check(&scene, anchor, extent);
        }
        scene.mouse(PointerPhase::Up, previous);
        let (_, _, anchor, extent) = case.last().unwrap();
        check(&scene, *anchor, *extent);
    }
}

#[test]
fn triple_click_within_a_widget_span_selects_its_nested_paragraphs() {
    use incular_config::MainAxisSize;
    use incular_widgets::{Column, SelectedContentRange};

    let children = Column::new(
        [
            ("a", "Text widget A."),
            ("b", "Text widget B."),
            ("c", "Text widget C."),
            ("d", "Text widget D."),
            ("e", "Text widget E."),
        ]
        .map(|(key, text)| Widget::from(Text::new(text)).with_key(key)),
    )
    .main_axis_size(MainAxisSize::Min);
    let rich = RichParagraph::new(RichText::new(TextSpan::empty().child(WidgetSpan::new(1))))
        .child(1, children);
    let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, rich);
    let start = scene.offset_of("c", 2);
    scene.finish_click(start);
    scene.finish_click(start);
    scene.mouse(PointerPhase::Down, start);
    assert_eq!(scene.controller.selected_text(), "Text widget C.");
    assert_eq!(
        scene.controller.selection().range,
        Some(SelectedContentRange::new(28, 42))
    );
    scene.mouse(PointerPhase::Move, scene.offset_of("c", 7));
    assert_eq!(scene.controller.selected_text(), "Text widget C.");
    let end = scene.offset_of("e", 5);
    scene.mouse(PointerPhase::Move, end);
    assert_eq!(
        scene.controller.selected_text(),
        "Text widget C.Text widget D.Text widget E."
    );
    assert_eq!(
        scene.controller.selection().range,
        Some(SelectedContentRange::new(28, 70))
    );
    scene.mouse(PointerPhase::Up, end);
    assert_eq!(
        scene.controller.selected_text(),
        "Text widget C.Text widget D.Text widget E."
    );
}

#[test]
fn triple_click_drag_backwards_across_mixed_inline_paragraphs() {
    use incular_text::TextSelection;
    use incular_widgets::ListView;

    let paragraph = |key: &'static str, labels: [(&'static str, &'static str); 3]| {
        let mut root = TextSpan::new("");
        for index in 0..3 {
            if index > 0 {
                root = root.child(TextSpan::new("\n"));
            }
            root = root.child(WidgetSpan::new(index as u64 + 1));
        }
        let mut rich = RichParagraph::new(RichText::new(root));
        for (index, (key, label)) in labels.into_iter().enumerate() {
            rich = rich.child(
                index as u64 + 1,
                Widget::from(Text::new(label)).with_key(key),
            );
        }
        Widget::from(rich).with_key(key)
    };
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        ListView::new([
            paragraph(
                "rich1",
                [("a", "Text A."), ("b", "Text B."), ("c", "Text C.")],
            ),
            paragraph(
                "rich2",
                [("d", "Text D."), ("e", "Text E."), ("f", "Text F.")],
            ),
        ]),
    );
    let selected = |scene: &ParagraphScene, label: &str| {
        let tree = scene.runtime.tree();
        tree.retained_paragraph_selections(tree.element_with_key(&label.into()).unwrap())
    };
    let start = scene.offset_of("e", 2);
    scene.finish_click(start);
    scene.finish_click(start);
    scene.mouse(PointerPhase::Down, start);
    scene.frame();
    assert_eq!(scene.controller.selected_text(), "Text E.");
    assert_eq!(selected(&scene, "e"), [TextSelection::new(0, 7)]);
    let end = scene.offset_of("b", 3);
    scene.mouse(PointerPhase::Move, end);
    scene.frame();
    scene.mouse(PointerPhase::Up, end);
    scene.frame();
    assert_eq!(
        scene.controller.selected_text(),
        "Text B.\nText C.Text D.\nText E."
    );
    let range = scene.controller.selection().range.unwrap();
    assert_eq!((range.start_offset, range.end_offset), (38, 8));
    for label in ["b", "c", "d", "e"] {
        assert_eq!(
            selected(&scene, label),
            [TextSelection::new(7, 0)],
            "{label}"
        );
    }
    for label in ["a", "f"] {
        assert!(selected(&scene, label).is_empty());
    }
    // Flutter reports UTF-16; these are the corresponding UTF-8
    // byte offsets around the selected newline in each outer paragraph.
    assert_eq!(selected(&scene, "rich1"), [TextSelection::new(8, 7)]);
    assert_eq!(selected(&scene, "rich2"), [TextSelection::new(4, 3)]);
    assert_eq!(scene.controller.registered_child_count(), 10);
}

#[test]
fn whole_rich_paragraph_selection_includes_inline_members_at_both_edges() {
    use incular_text::TextSelection;

    let span = TextSpan::new("")
        .child(WidgetSpan::new(1))
        .child(TextSpan::new("猫"))
        .child(WidgetSpan::new(2));
    let paragraph = RichParagraph::new(RichText::new(span))
        .child(1, Text::new("left"))
        .child(2, Text::new("right"));
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Widget::from(paragraph).with_key("mixed"),
    );
    let id = scene
        .runtime
        .tree()
        .element_with_key(&"mixed".into())
        .unwrap();

    // Whole-paragraph commands use source offsets, even when both source
    // endpoints fall on placeholders rather than a literal member.
    assert!(
        scene
            .runtime
            .tree_mut()
            .selectable_text_select(id, TextSelection::new(0, 9))
    );
    assert_eq!(scene.controller.selected_text(), "left猫right");

    // A byte in the middle of a UTF-8 scalar clamps to a valid boundary.
    assert!(
        scene
            .runtime
            .tree_mut()
            .selectable_text_select(id, TextSelection::new(4, 6))
    );
    assert_eq!(scene.controller.selected_text(), "猫");
}

#[test]
fn mouse_drag_keeps_logical_ranges_across_ltr_rtl_and_ltr_paragraphs() {
    use incular_text::TextSelection;
    use incular_widgets::Column;

    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Column::new([
            Widget::from(Text::new("How are you?")).with_key("first"),
            Widget::from(Text::new("جيد وانت؟").text_direction(TextDirection::Rtl)).with_key("rtl"),
            Widget::from(Text::new("Fine, thank you.")).with_key("last"),
        ]),
    );
    let tree = scene.runtime.tree();
    let rtl = tree.element_with_key(&"rtl".into()).unwrap();
    let bounds = tree.element_bounds(rtl).unwrap();
    let layout = tree.text_layout(tree.render_id(rtl).unwrap()).unwrap();
    let line = &layout.lines[0];
    let rtl_end = "جيد و".len();
    let [(left, _)] = line.selection_spans(0, rtl_end)[..] else {
        panic!("Arabic sample should shape as a single right-to-left run");
    };
    let middle = bounds.origin + Offset::new(left, line.top + line.height / 2.);
    assert_eq!(tree.selectable_text_position_at(rtl, middle), Some(rtl_end));

    let selected = |scene: &ParagraphScene, label: &str| {
        let tree = scene.runtime.tree();
        tree.retained_paragraph_selections(tree.element_with_key(&label.into()).unwrap())
    };
    let start = scene.offset_of("first", 2);
    scene.mouse(PointerPhase::Down, start);
    let first_end = scene.offset_of("first", 4);
    scene.mouse(PointerPhase::Move, first_end);
    scene.frame();
    assert_eq!(selected(&scene, "first"), [TextSelection::new(2, 4)]);

    scene.mouse(PointerPhase::Move, middle);
    scene.frame();
    assert_eq!(selected(&scene, "first"), [TextSelection::new(2, 12)]);
    assert_eq!(selected(&scene, "rtl"), [TextSelection::new(0, rtl_end)]);
    assert_eq!(scene.controller.selected_text(), "w are you?جيد و");
    assert_eq!(scene.controller.selection().range.unwrap().end_offset, 17);

    let last_end = scene.offset_of("last", 6) + Offset::new(0., 1.);
    scene.mouse(PointerPhase::Move, last_end);
    scene.mouse(PointerPhase::Up, last_end);
    scene.frame();
    assert_eq!(selected(&scene, "first"), [TextSelection::new(2, 12)]);
    assert_eq!(
        selected(&scene, "rtl"),
        [TextSelection::new(0, "جيد وانت؟".len())]
    );
    assert_eq!(selected(&scene, "last"), [TextSelection::new(0, 6)]);
    assert_eq!(
        scene.controller.selected_text(),
        "w are you?جيد وانت؟Fine, "
    );
    assert_eq!(scene.controller.selection().range.unwrap().end_offset, 27);
}

#[test]
fn copy_skips_a_nonselectable_widget_between_two_literal_fragments() {
    use incular_config::TargetPlatform;
    use incular_widgets::Placeholder;

    for (platform, modifier) in [
        (TargetPlatform::Android, Modifiers::CONTROL),
        (TargetPlatform::Windows, Modifiers::CONTROL),
        (TargetPlatform::Linux, Modifiers::CONTROL),
        (TargetPlatform::Fuchsia, Modifiers::CONTROL),
        (TargetPlatform::Ios, Modifiers::META),
        (TargetPlatform::MacOs, Modifiers::META),
    ] {
        let span = TextSpan::new("How are you?")
            .child(WidgetSpan::new(1))
            .child(TextSpan::new("Fine, thank you."));
        let rich = RichParagraph::new(RichText::new(span)).child(1, Placeholder::new());
        let mut scene = ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Align::new(Alignment::CENTER, Widget::from(rich).with_key("outer")),
        );
        scene.runtime.set_text_target_platform(platform);
        let from = scene.offset_of("outer", 2);
        let literal_start = "How are you?".len() + '\u{fffc}'.len_utf8();
        let endpoint = literal_start + "Fine".len();
        let tree = scene.runtime.tree();
        let outer = tree.element_with_key(&"outer".into()).unwrap();
        let bounds = tree.element_bounds(outer).unwrap();
        let layout = tree.text_layout(tree.render_id(outer).unwrap()).unwrap();
        let line = layout
            .lines
            .iter()
            .find(|line| line.start <= literal_start && endpoint <= line.end)
            .unwrap();
        let [(_, right)] = line.selection_spans(literal_start, endpoint)[..] else {
            panic!("the tail should have one shaped selection rectangle");
        };
        let to = bounds.origin + Offset::new(right, line.top + line.height / 2.);
        assert_eq!(tree.selectable_text_position_at(outer, to), Some(endpoint));

        scene.mouse(PointerPhase::Down, from);
        scene.frame();
        scene.mouse(PointerPhase::Move, to);
        scene.mouse(PointerPhase::Up, to);
        scene.frame();
        region_keyboard_shortcut(&mut scene.runtime, Code::KeyC, modifier);
        let data = scene
            .runtime
            .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
            .expect("copy should write the selected regions");
        assert_eq!(
            data.plain_text_value().unwrap().as_deref(),
            Some("w are you?Fine"),
            "{platform:?}"
        );
        assert_eq!(scene.controller.registered_child_count(), 2);
    }
}

#[test]
fn region_scope_reports_a_mouse_drag_until_release_on_all_platforms() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;
    use incular_widgets::{
        Builder, SelectableRegionSelectionStatus as Status,
        SelectableRegionSelectionStatusScope as Scope,
    };
    use std::{cell::RefCell, rc::Rc};

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let observed = Rc::new(RefCell::new(None));
        let content = Builder::new({
            let observed = observed.clone();
            move |context| {
                *observed.borrow_mut() = Scope::maybe_of(context);
                Widget::from(Text::new("How are you").style(TextStyle::new().font_size(32.)))
                    .with_key("text")
            }
        });
        let mut scene = ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Align::new(Alignment::CENTER, content),
        );
        scene.runtime.set_text_target_platform(platform);
        let status = observed
            .borrow()
            .clone()
            .expect("the inherited region scope");
        assert_eq!(status.value(), Status::Finalized);
        let events = Rc::new(RefCell::new(Vec::new()));
        let _subscription = status.add_listener({
            let status = status.clone();
            let events = events.clone();
            move || events.borrow_mut().push(status.value())
        });
        let from = scene.offset_of("text", 2);
        let to = scene.offset_of("text", 4);
        let toward = scene.offset_of("text", 5);
        scene.mouse(PointerPhase::Down, from);
        scene.frame();
        scene.mouse(PointerPhase::Move, to);
        scene.frame();
        assert_eq!(
            events.borrow().last(),
            Some(&Status::Changing),
            "{platform:?}"
        );
        assert_eq!(scene.selection_of("text"), TextSelection::new(2, 4));
        // The notifier delivers repeated updates even though it stays changing.
        let updates = events.borrow().len();
        scene.mouse(PointerPhase::Move, toward);
        scene.frame();
        assert!(events.borrow().len() > updates);
        assert_eq!(events.borrow().last(), Some(&Status::Changing));
        scene.mouse(PointerPhase::Up, toward);
        scene.frame();
        assert_eq!(
            events.borrow().last(),
            Some(&Status::Finalized),
            "{platform:?}"
        );
        assert_eq!(scene.selection_of("text"), TextSelection::new(2, 5));
    }
}

#[test]
fn quick_mobile_touch_drag_never_starts_or_finalizes_a_selection() {
    use incular_config::TargetPlatform;
    use incular_core::PointerDeviceKind::Touch;
    use incular_widgets::SelectableRegionSelectionStatus as Status;
    use std::{cell::RefCell, rc::Rc};

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::Fuchsia,
    ] {
        let content = Widget::from(Text::new("How are you").style(TextStyle::new().font_size(32.)))
            .with_key("text");
        let mut scene = ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Align::new(Alignment::CENTER, content),
        );
        scene.runtime.set_text_target_platform(platform);
        let notifier = scene.controller.selection_status_notifier();
        let events = Rc::new(RefCell::new(Vec::new()));
        let _subscription = notifier.add_listener({
            let notifier = notifier.clone();
            let events = events.clone();
            move || events.borrow_mut().push(notifier.value())
        });
        let from = scene.offset_of("text", 2);
        let to = scene.offset_of("text", 4);
        assert!(
            (to.x - from.x).abs() > 18.,
            "exercise a drag beyond touch slop"
        );
        scene.pointer(Touch, PointerPhase::Down, from);
        scene.frame();
        scene.pointer(Touch, PointerPhase::Move, to);
        scene.frame();
        scene.pointer(Touch, PointerPhase::Up, to);
        scene.frame();
        assert!(events.borrow().is_empty(), "{platform:?}");
        assert_eq!(notifier.value(), Status::Finalized);
        assert_eq!(scene.controller.selection().range, None, "{platform:?}");
    }
}

#[test]
fn long_touch_drag_extends_across_paragraphs_by_whole_words() {
    use incular_core::PointerDeviceKind::Touch;
    use incular_text::TextSelection;
    use incular_widgets::{Column, SelectableRegionSelectionStatus as Status};
    use std::time::Duration;

    let selected = |scene: &ParagraphScene, key: &str| {
        let tree = scene.runtime.tree();
        tree.retained_paragraph_selections(tree.element_with_key(&key.into()).unwrap())
    };
    for platform in [
        TextShortcutPlatform::Linux,
        TextShortcutPlatform::Android,
        TextShortcutPlatform::Ios,
    ] {
        let label = |key: &'static str, text| Widget::from(Text::new(text)).with_key(key);
        let mut scene = ParagraphScene::new(
            platform,
            Column::new([
                label("first", "How are you?"),
                label("second", "Good, and you?"),
                label("third", "Fine, thank you."),
            ]),
        );
        let status = scene.controller.selection_status_notifier();
        let start = scene.offset_of("first", 6);
        let end = scene.offset_of("second", 7);
        scene.pointer(Touch, PointerPhase::Down, start);
        scene.now += Duration::from_millis(484);
        scene.frame();
        assert_eq!(
            selected(&scene, "first"),
            [TextSelection::new(4, 7)],
            "{platform:?}"
        );
        assert_eq!(scene.controller.selected_text(), "are", "{platform:?}");
        assert_eq!(status.value(), Status::Changing, "{platform:?}");

        scene.pointer(Touch, PointerPhase::Move, end);
        scene.frame();
        assert_eq!(
            selected(&scene, "first"),
            [TextSelection::new(4, 12)],
            "{platform:?}"
        );
        assert_eq!(
            selected(&scene, "second"),
            [TextSelection::new(0, 9)],
            "{platform:?}"
        );
        assert!(selected(&scene, "third").is_empty(), "{platform:?}");
        assert_eq!(status.value(), Status::Changing, "{platform:?}");

        scene.pointer(Touch, PointerPhase::Up, end);
        scene.frame();
        assert_eq!(
            selected(&scene, "first"),
            [TextSelection::new(4, 12)],
            "{platform:?}"
        );
        assert_eq!(
            selected(&scene, "second"),
            [TextSelection::new(0, 9)],
            "{platform:?}"
        );
        assert_eq!(status.value(), Status::Finalized, "{platform:?}");
        assert_eq!(
            scene.controller.selected_text(),
            "are you?Good, and",
            "{platform:?}"
        );
    }
}

fn secondary_mouse_click(scene: &mut ParagraphScene, point: Offset) {
    use incular_core::{PointerDeviceKind, SECONDARY_POINTER_BUTTON};

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        scene.now += std::time::Duration::from_millis(6);
        let _ = scene.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Mouse,
                button: Some(SECONDARY_POINTER_BUTTON),
                buttons: if phase == PointerPhase::Down {
                    SECONDARY_POINTER_BUTTON
                } else {
                    0
                },
                sample: Default::default(),
                phase,
                position: point,
            },
            scene.now,
        );
        scene.frame();
    }
}

fn paragraph_selections(scene: &ParagraphScene, key: &str) -> Vec<incular_text::TextSelection> {
    let tree = scene.runtime.tree();
    tree.retained_paragraph_selections(tree.element_with_key(&key.into()).unwrap())
}

#[test]
fn macos_secondary_select_word_targets_the_inline_paragraph() {
    use incular_text::TextSelection;

    let span = TextSpan::empty()
        .child(TextSpan::new("How are\n you?"))
        .child(WidgetSpan::new(1))
        .child(TextSpan::new("Fine, thank you."));
    let rich = RichParagraph::new(RichText::new(span)).child(
        1,
        Widget::from(Text::new("Good, and you?")).with_key("inner"),
    );
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::MacOs,
        Align::new(Alignment::CENTER, Widget::from(rich).with_key("outer")),
    );
    let tree = scene.runtime.tree();
    let inner = tree.element_with_key(&"inner".into()).unwrap();
    let rect = tree.element_bounds(inner).unwrap();
    let point = rect.origin + Offset::new(rect.size.width * 0.5, rect.size.height * 0.5);
    secondary_mouse_click(&mut scene, point);
    assert!(paragraph_selections(&scene, "outer").is_empty());
    assert_eq!(
        paragraph_selections(&scene, "inner"),
        [TextSelection::new(6, 9)]
    );
    assert_eq!(scene.controller.selected_text(), "and");
}

#[test]
fn macos_secondary_select_word_handles_inert_and_selectable_inline_children() {
    use incular_text::TextSelection;
    use incular_widgets::{Placeholder, SizedBox};

    const PREFIX: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.";
    for (child, inert_hit) in [
        (
            Widget::from(Text::new("Some text in a WidgetSpan. ")).with_key("inner"),
            false,
        ),
        (Widget::from(SizedBox::shrink()).with_key("inner"), false),
        (
            Widget::from(Placeholder::new().fallback_width(32.).fallback_height(32.))
                .with_key("inner"),
            true,
        ),
    ] {
        let span = TextSpan::empty()
            .child(TextSpan::new(PREFIX))
            .child(WidgetSpan::new(1))
            .child(TextSpan::new("Hello, world."));
        let rich = RichParagraph::new(RichText::new(span)).child(1, child);
        let mut scene = ParagraphScene::new(
            TextShortcutPlatform::MacOs,
            Align::new(Alignment::CENTER, Widget::from(rich).with_key("outer")),
        );
        if inert_hit {
            let tree = scene.runtime.tree();
            let inner = tree.element_with_key(&"inner".into()).unwrap();
            let rect = tree.element_bounds(inner).unwrap();
            let point = rect.origin + Offset::new(rect.size.width * 0.5, rect.size.height * 0.5);
            secondary_mouse_click(&mut scene, point);
        }
        // A UTF-8 object replacement character is three bytes, but the
        // upstream UTF-16 endpoint advances by one code unit for the span.
        let hello = PREFIX.len() + '\u{fffc}'.len_utf8();
        let point = scene.offset_of("outer", hello + 1);
        secondary_mouse_click(&mut scene, point);
        assert_eq!(
            paragraph_selections(&scene, "outer"),
            [TextSelection::new(hello, hello + 5)]
        );
        assert_eq!(scene.controller.selected_text(), "Hello");
    }
}

#[test]
fn apple_secondary_click_preserves_an_active_cross_paragraph_selection() {
    use incular_text::TextSelection;
    use incular_widgets::{Column, ContextMenuButtonType as Button, SelectableRegion, SizedBox};
    use std::{cell::RefCell, rc::Rc};

    for platform in [TextShortcutPlatform::Ios, TextShortcutPlatform::MacOs] {
        let menu_items = Rc::new(RefCell::new(Vec::new()));
        let label = |key: &'static str, text| Widget::from(Text::new(text)).with_key(key);
        let region = SelectableRegion::new(Column::new([
            label("first", "How are you?"),
            label("second", "Good, and you?"),
            label("third", "Fine, thank you."),
        ]))
        .context_menu_builder({
            let menu_items = Rc::clone(&menu_items);
            move |_, menu| {
                *menu_items.borrow_mut() = menu
                    .button_items
                    .iter()
                    .map(|item| item.button_type())
                    .collect();
                SizedBox::shrink().into()
            }
        });
        let mut scene = ParagraphScene::new(platform, region);
        let start = scene.offset_of("first", 2);
        // A point inside "Fine," rather than a shape's line-end boundary.
        let end = scene.offset_of("third", 5);
        scene.mouse(PointerPhase::Down, start);
        scene.mouse(PointerPhase::Move, end);
        scene.mouse(PointerPhase::Up, end);
        scene.frame();

        let check = |scene: &ParagraphScene| {
            for (key, base, extent) in [("first", 2, 12), ("second", 0, 14), ("third", 0, 5)] {
                assert_eq!(
                    paragraph_selections(scene, key),
                    [TextSelection::new(base, extent)],
                    "{platform:?} {key}"
                );
            }
        };
        check(&scene);
        let point = scene.offset_of("second", 7);
        secondary_mouse_click(&mut scene, point);
        check(&scene);
        assert!(menu_items.borrow().contains(&Button::Copy));
        assert!(menu_items.borrow().contains(&Button::SelectAll));

        // Clicking outside the active selection still starts a new word.
        let point = scene.offset_of("third", 10);
        secondary_mouse_click(&mut scene, point);
        assert!(paragraph_selections(&scene, "first").is_empty());
        assert!(paragraph_selections(&scene, "second").is_empty());
        assert_eq!(
            paragraph_selections(&scene, "third"),
            [TextSelection::new(6, 11)]
        );
    }
}

#[test]
fn apple_secondary_click_selects_words_and_macos_toggles_at_the_same_point() {
    use incular_text::TextSelection;
    use incular_widgets::{ContextMenuButtonType as Button, SelectableRegion, SizedBox};
    use std::{cell::RefCell, rc::Rc};

    for platform in [TextShortcutPlatform::Ios, TextShortcutPlatform::MacOs] {
        let menu_items = Rc::new(RefCell::new(Vec::new()));
        let region = SelectableRegion::new(Align::new(
            Alignment::CENTER,
            Widget::from(Text::new("How are you")).with_key("text"),
        ))
        .context_menu_builder({
            let menu_items = Rc::clone(&menu_items);
            move |_, menu| {
                *menu_items.borrow_mut() = menu
                    .button_items
                    .iter()
                    .map(|item| item.button_type())
                    .collect();
                Widget::from(SizedBox::shrink()).with_key("toolbar")
            }
        });
        let mut scene = ParagraphScene::new(platform, region);
        let toolbar = |scene: &ParagraphScene| {
            scene
                .runtime
                .tree()
                .element_with_key(&"toolbar".into())
                .is_some()
        };
        assert!(!toolbar(&scene));
        let sequence = if platform == TextShortcutPlatform::MacOs {
            vec![
                (2, 0, 3, true),
                (2, 0, 3, false),
                (9, 8, 11, true),
                (9, 8, 11, false),
                (6, 4, 7, true),
            ]
        } else {
            vec![(2, 0, 3, true), (6, 4, 7, true), (9, 8, 11, true)]
        };
        for (position, start, end, visible) in sequence {
            let point = scene.offset_of("text", position);
            secondary_mouse_click(&mut scene, point);
            assert_eq!(
                paragraph_selections(&scene, "text"),
                [TextSelection::new(start, end)],
                "{platform:?} {position}"
            );
            assert_eq!(toolbar(&scene), visible, "{platform:?} {position}");
            assert!(menu_items.borrow().contains(&Button::Copy));
            assert!(menu_items.borrow().contains(&Button::SelectAll));
        }

        let point = scene.offset_of("text", 1);
        scene.finish_click(point);
        assert_eq!(scene.selection_of("text"), TextSelection::collapsed(1));
        assert!(!toolbar(&scene), "{platform:?}");
    }
}

#[test]
fn non_apple_secondary_click_uses_the_platform_toolbar_and_collapse_rules() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;
    use incular_widgets::{
        ContextMenuButtonType as Button, SelectableRegion, SizedBox, TextContextMenu,
    };
    use std::{cell::RefCell, rc::Rc, time::Duration};

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Windows,
        TargetPlatform::Linux,
    ] {
        let linux = platform == TargetPlatform::Linux;
        let built = Rc::new(RefCell::new(None::<TextContextMenu>));
        let region = SelectableRegion::new(Align::new(
            Alignment::CENTER,
            Widget::from(Text::new("How are you")).with_key("text"),
        ))
        .context_menu_builder({
            let built = Rc::clone(&built);
            move |_, menu| {
                *built.borrow_mut() = Some(menu.clone());
                Widget::from(SizedBox::shrink()).with_key("toolbar")
            }
        });
        let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, region);
        scene.runtime.set_text_target_platform(platform);
        let toolbar = |scene: &ParagraphScene| {
            scene
                .runtime
                .tree()
                .element_with_key(&"toolbar".into())
                .is_some()
        };
        assert!(!toolbar(&scene));
        assert!(built.borrow().is_none());
        let sequence = [
            (2, 2, true),
            (6, if linux { 2 } else { 6 }, !linux),
            (9, 9, true),
        ];
        for (click, selection, visible) in sequence {
            let at = scene.offset_of("text", click);
            secondary_mouse_click(&mut scene, at);
            assert_eq!(
                scene.selection_of("text"),
                TextSelection::collapsed(selection)
            );
            assert_eq!(toolbar(&scene), visible, "{platform:?} {click}");
            if visible {
                let menu = built.borrow();
                let menu = menu.as_ref().unwrap();
                assert_eq!(menu.anchors.primary_anchor, at);
                assert_eq!(menu.button_items.len(), 1);
                assert_eq!(menu.button_items[0].button_type(), Button::SelectAll);
            }
        }

        let one = scene.offset_of("text", 1);
        scene.finish_click(one);
        assert_eq!(scene.selection_of("text"), TextSelection::collapsed(1));
        assert!(!toolbar(&scene));

        // Wait out Flutter's primary multi-tap interval before the drag.
        scene.now += Duration::from_millis(301);
        let start = scene.offset_of("text", 0);
        let end = scene.offset_of("text", 5);
        scene.mouse(PointerPhase::Down, start);
        scene.mouse(PointerPhase::Move, end);
        scene.mouse(PointerPhase::Up, end);
        scene.frame();
        assert_eq!(scene.selection_of("text"), TextSelection::new(0, 5));
        let inside = scene.offset_of("text", 2);
        secondary_mouse_click(&mut scene, inside);
        assert_eq!(scene.selection_of("text"), TextSelection::new(0, 5));
        assert!(toolbar(&scene));

        let outside = scene.offset_of("text", 7);
        secondary_mouse_click(&mut scene, outside);
        if linux {
            assert_eq!(scene.selection_of("text"), TextSelection::new(0, 5));
            assert!(!toolbar(&scene));
            secondary_mouse_click(&mut scene, outside);
        }
        assert_eq!(scene.selection_of("text"), TextSelection::collapsed(7));
        assert!(toolbar(&scene));
        scene.finish_click(one);
        assert_eq!(scene.selection_of("text"), TextSelection::collapsed(1));
        assert!(!toolbar(&scene));
    }
}

#[test]
fn ios_tapping_an_existing_selection_toggles_the_toolbar_without_collapsing() {
    use incular_core::PointerDeviceKind::Touch;
    use incular_text::TextSelection;
    use incular_widgets::{Column, ContextMenuButtonType as Button, SelectableRegion, SizedBox};
    use std::{cell::RefCell, rc::Rc, time::Duration};

    let items = Rc::new(RefCell::new(Vec::new()));
    let region = SelectableRegion::new(Column::new([
        Widget::from(Text::new("How are you?")).with_key("first"),
        Text::new("Good, and you?").into(),
        Text::new("Fine, thank you.").into(),
    ]))
    .context_menu_builder({
        let items = Rc::clone(&items);
        move |_, menu| {
            *items.borrow_mut() = menu
                .button_items
                .iter()
                .map(|item| item.button_type())
                .collect();
            Widget::from(SizedBox::shrink()).with_key("toolbar")
        }
    });
    let mut scene = ParagraphScene::new(TextShortcutPlatform::Ios, region);
    let toolbar = |scene: &ParagraphScene| {
        scene
            .runtime
            .tree()
            .element_with_key(&"toolbar".into())
            .is_some()
    };
    let inside = scene.offset_of("first", 2);
    assert!(!toolbar(&scene));
    scene.pointer(Touch, PointerPhase::Down, inside);
    scene.now += Duration::from_millis(484);
    scene.frame();
    scene.pointer(Touch, PointerPhase::Up, inside);
    scene.frame();
    assert_eq!(scene.selection_of("first"), TextSelection::new(0, 3));
    assert!(toolbar(&scene));
    assert!(items.borrow().contains(&Button::Copy));
    assert!(items.borrow().contains(&Button::SelectAll));

    let tap = |scene: &mut ParagraphScene, point| {
        scene.pointer(Touch, PointerPhase::Down, point);
        scene.frame();
        scene.pointer(Touch, PointerPhase::Up, point);
        scene.frame();
    };
    for expected in [false, true] {
        tap(&mut scene, inside);
        assert_eq!(scene.selection_of("first"), TextSelection::new(0, 3));
        assert_eq!(toolbar(&scene), expected);
    }
    // Test a new single tap, rather than extending the earlier tap
    // series while this zero-size toolbar settles without animations.
    scene.now += Duration::from_millis(301);
    let outside = scene.offset_of("first", 9);
    tap(&mut scene, outside);
    assert_eq!(scene.selection_of("first"), TextSelection::collapsed(9));
    assert!(!toolbar(&scene));
}

#[test]
fn shift_arrows_extend_the_same_character_edge_before_reversing_direction() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;
    use incular_widgets::SelectableRegionSelectionStatus as Status;
    use std::{cell::RefCell, rc::Rc};

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let mut scene = keyboard_selection_scene(platform);
        drag_keyed_paragraph(&mut scene, "first", 2, 6);
        assert_eq!(
            paragraph_selections(&scene, "first"),
            [TextSelection::new(2, 6)]
        );
        let notifications = Rc::new(RefCell::new(Vec::new()));
        let status = scene.controller.selection_status_notifier();
        let _subscription = status.add_listener({
            let status = status.clone();
            let notifications = Rc::clone(&notifications);
            move || notifications.borrow_mut().push(status.value())
        });

        for extent in 7..=12 {
            region_keyboard_shortcut(&mut scene.runtime, Code::ArrowRight, Modifiers::SHIFT);
            scene.frame();
            assert_eq!(
                paragraph_selections(&scene, "first"),
                [TextSelection::new(2, extent)],
                "{platform:?}"
            );
        }
        for extent in (7..=11).rev() {
            region_keyboard_shortcut(&mut scene.runtime, Code::ArrowLeft, Modifiers::SHIFT);
            scene.frame();
            assert_eq!(
                paragraph_selections(&scene, "first"),
                [TextSelection::new(2, extent)],
                "{platform:?}"
            );
        }
        assert!(paragraph_selections(&scene, "second").is_empty());
        assert_eq!(
            notifications.borrow().as_slice(),
            [Status::Changing, Status::Finalized].repeat(11)
        );
        region_keyboard_shortcut(&mut scene.runtime, Code::ArrowLeft, Modifiers::empty());
        assert_eq!(
            paragraph_selections(&scene, "first"),
            [TextSelection::new(2, 7)]
        );
        assert_eq!(notifications.borrow().len(), 22);
    }
}

fn keyboard_selection_scene(platform: incular_config::TargetPlatform) -> ParagraphScene {
    styled_keyboard_selection_scene(platform, None)
}

fn styled_keyboard_selection_scene(
    platform: incular_config::TargetPlatform,
    style: Option<&TextStyle>,
) -> ParagraphScene {
    use incular_widgets::Column;

    let label = |key: &'static str, text| {
        let mut label = Text::new(text);
        if let Some(style) = style {
            label = label.style(style.clone());
        }
        Widget::from(label).with_key(key)
    };
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Column::new([
            label("first", "How are you?"),
            label("second", "Good, and you?"),
            label("third", "Fine, thank you."),
        ]),
    );
    scene.runtime.set_text_target_platform(platform);
    scene
}

fn drag_keyed_paragraph(scene: &mut ParagraphScene, key: &str, from: usize, to: usize) {
    let start = scene.offset_of(key, from);
    let end = scene.offset_of(key, to);
    scene.mouse(PointerPhase::Down, start);
    scene.frame();
    scene.mouse(PointerPhase::Move, end);
    scene.mouse(PointerPhase::Up, end);
    scene.frame();
}

#[test]
fn keyboard_selection_reaches_the_previous_paragraph_without_losing_original_extent() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let mut scene = keyboard_selection_scene(platform);
        drag_keyed_paragraph(&mut scene, "third", 2, 6);
        assert_eq!(
            paragraph_selections(&scene, "third"),
            [TextSelection::new(2, 6)]
        );
        let line_modifier = if matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs) {
            Modifiers::META
        } else {
            Modifiers::ALT
        };
        region_keyboard_shortcut(
            &mut scene.runtime,
            Code::ArrowLeft,
            Modifiers::SHIFT | line_modifier,
        );
        scene.frame();
        assert_eq!(
            paragraph_selections(&scene, "third"),
            [TextSelection::new(0, 6)],
            "{platform:?}"
        );
        region_keyboard_shortcut(&mut scene.runtime, Code::ArrowLeft, Modifiers::SHIFT);
        scene.frame();
        assert_eq!(
            paragraph_selections(&scene, "third"),
            [TextSelection::new(0, 6)],
            "{platform:?}"
        );
        assert_eq!(
            paragraph_selections(&scene, "second"),
            [TextSelection::new(13, 14)],
            "{platform:?}"
        );
    }
}

#[test]
fn inherited_selection_status_tracks_the_nearest_region_without_a_layout_wrapper() {
    use incular_widgets::{Builder, Column, SelectableRegionSelectionStatusScope as Scope};
    use std::{cell::RefCell, rc::Rc};

    let seen = Rc::new(RefCell::new(Vec::new()));
    let observer = |key: &'static str| {
        let seen = Rc::clone(&seen);
        Widget::from(Builder::new(move |context| {
            seen.borrow_mut().push((key, Scope::maybe_of(context)));
            Widget::from(Text::new(key))
        }))
    };
    let inner = SelectionAreaController::new();
    let nested = Widget::selection_area(inner.clone(), observer("inner"));
    let scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Column::new([observer("outer"), nested]),
    );
    let snapshots = seen.borrow();
    assert!(snapshots.iter().any(|(key, inherited)| {
        *key == "inner" && inherited.as_ref() == Some(&inner.selection_status_notifier())
    }));
    assert!(snapshots.iter().any(|(key, inherited)| {
        *key == "outer" && inherited.as_ref() == Some(&scene.controller.selection_status_notifier())
    }));
    assert!(snapshots.iter().all(|(key, inherited)| {
        inherited.as_ref()
            == Some(&if *key == "inner" {
                inner.selection_status_notifier()
            } else {
                scene.controller.selection_status_notifier()
            })
    }));
}

#[test]
fn keyboard_word_line_and_document_reversal_retain_collapsed_fragment_carets() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let apple = matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs);
        let word = Modifiers::SHIFT
            | if apple {
                Modifiers::ALT
            } else {
                Modifiers::CONTROL
            };
        let line_document = Modifiers::SHIFT
            | if apple {
                Modifiers::META
            } else {
                Modifiers::ALT
            };
        let press = |scene: &mut ParagraphScene, key, modifiers| {
            region_keyboard_shortcut(&mut scene.runtime, key, modifiers);
            scene.frame();
        };
        let check = |scene: &ParagraphScene, key, base, extent| {
            assert_eq!(
                paragraph_selections(scene, key),
                [TextSelection::new(base, extent)],
                "{platform:?} {key}"
            );
        };

        let mut scene = keyboard_selection_scene(platform);
        drag_keyed_paragraph(&mut scene, "first", 2, 6);
        for extent in [7, 11, 12] {
            press(&mut scene, Code::ArrowRight, word);
            check(&scene, "first", 2, extent);
        }
        press(&mut scene, Code::ArrowRight, word);
        check(&scene, "first", 2, 12);
        check(&scene, "second", 0, 4);
        press(&mut scene, Code::ArrowLeft, word);
        check(&scene, "first", 2, 12);
        check(&scene, "second", 0, 0);
        press(&mut scene, Code::ArrowLeft, word);
        check(&scene, "first", 2, 8);
        check(&scene, "second", 0, 0);

        let mut scene = keyboard_selection_scene(platform);
        drag_keyed_paragraph(&mut scene, "first", 2, 6);
        press(&mut scene, Code::ArrowRight, line_document);
        check(&scene, "first", 2, 12);
        press(&mut scene, Code::ArrowRight, line_document);
        check(&scene, "first", 2, 12);
        check(&scene, "second", 0, 14);
        press(&mut scene, Code::ArrowLeft, line_document);
        check(&scene, "first", 2, 12);
        check(&scene, "second", 0, 0);
        press(&mut scene, Code::ArrowLeft, line_document);
        check(&scene, "first", 2, 0);

        let mut scene = keyboard_selection_scene(platform);
        drag_keyed_paragraph(&mut scene, "first", 2, 6);
        press(&mut scene, Code::ArrowDown, line_document);
        for (key, base, extent) in [("first", 2, 12), ("second", 0, 14), ("third", 0, 16)] {
            check(&scene, key, base, extent);
        }
        press(&mut scene, Code::ArrowUp, line_document);
        check(&scene, "first", 2, 0);
        check(&scene, "second", 0, 0);
        check(&scene, "third", 0, 0);
        assert_eq!(scene.controller.selected_text(), "Ho");
        drag_keyed_paragraph(&mut scene, "first", 4, 6);
        assert!(paragraph_selections(&scene, "second").is_empty());
        assert!(paragraph_selections(&scene, "third").is_empty());
    }
}

#[test]
fn vertical_shift_selection_reuses_its_original_horizontal_baseline() {
    use incular_config::TargetPlatform;

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest directional selection";
    incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
    let style = TextStyle::new().font_family(FONT).font_size(14.);
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let mut scene = styled_keyboard_selection_scene(platform, Some(&style));
        drag_keyed_paragraph(&mut scene, "second", 2, 6);
        let check = |scene: &ParagraphScene, key, start, end| {
            let ranges = paragraph_selections(scene, key);
            assert_eq!(
                ranges
                    .iter()
                    .map(|range| (range.start(), range.end()))
                    .collect::<Vec<_>>(),
                [(start, end)],
                "{platform:?} {key}"
            );
        };
        let press = |scene: &mut ParagraphScene, code| {
            region_keyboard_shortcut(&mut scene.runtime, code, Modifiers::SHIFT);
            scene.frame();
        };
        check(&scene, "second", 2, 6);

        press(&mut scene, Code::ArrowDown);
        check(&scene, "second", 2, 14);
        check(&scene, "third", 0, 7);
        press(&mut scene, Code::ArrowDown);
        check(&scene, "second", 2, 14);
        check(&scene, "third", 0, 16);
        press(&mut scene, Code::ArrowUp);
        check(&scene, "second", 2, 6);
        check(&scene, "third", 0, 0);
        press(&mut scene, Code::ArrowUp);
        check(&scene, "first", 5, 12);
        check(&scene, "second", 0, 2);
        press(&mut scene, Code::ArrowUp);
        check(&scene, "first", 0, 12);
        check(&scene, "second", 0, 2);
    }
}

#[test]
fn keyboard_selection_callbacks_report_every_content_change_across_regions() {
    use incular_config::TargetPlatform;
    use incular_widgets::SelectedContent;
    use std::{cell::RefCell, rc::Rc};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    const FONT: &str = "FlutterTest keyboard selection callbacks";
    incular_text::register_application_font_as(FONT, std::fs::read(font).unwrap());
    let style = TextStyle::new().font_family(FONT).font_size(14.);
    let mut scene = styled_keyboard_selection_scene(TargetPlatform::Linux, Some(&style));
    let received = Rc::new(RefCell::new(Vec::<Option<SelectedContent>>::new()));
    scene.controller.set_selection_changed_listener({
        let received = Rc::clone(&received);
        move |content| received.borrow_mut().push(content)
    });
    assert!(received.borrow().is_empty());
    let last = |expected| {
        assert_eq!(
            received
                .borrow()
                .last()
                .and_then(|content| content.as_ref())
                .map(|content| content.plain_text.as_str()),
            Some(expected)
        );
    };
    drag_keyed_paragraph(&mut scene, "first", 2, 6);
    last("w ar");
    const FIRST: &str = "How are you?";
    for extent in 7..=12 {
        let previous = received.borrow().len();
        region_keyboard_shortcut(&mut scene.runtime, Code::ArrowRight, Modifiers::SHIFT);
        scene.frame();
        assert_eq!(received.borrow().len(), previous + 1);
        last(&FIRST[2..extent]);
    }
    for extent in (7..=11).rev() {
        let previous = received.borrow().len();
        region_keyboard_shortcut(&mut scene.runtime, Code::ArrowLeft, Modifiers::SHIFT);
        scene.frame();
        assert_eq!(received.borrow().len(), previous + 1);
        last(&FIRST[2..extent]);
    }
    for (code, expected) in [
        (Code::ArrowDown, "w are you?Good, an"),
        (Code::ArrowDown, "w are you?Good, and you?Fine, tha"),
        (Code::ArrowDown, "w are you?Good, and you?Fine, thank you."),
        (Code::ArrowUp, "w are you?Good, an"),
        (Code::ArrowUp, "w are"),
        (Code::ArrowUp, "Ho"),
    ] {
        let previous = received.borrow().len();
        region_keyboard_shortcut(&mut scene.runtime, code, Modifiers::SHIFT);
        scene.frame();
        assert_eq!(received.borrow().len(), previous + 1);
        last(expected);
    }
}

#[test]
fn selectable_regions_preserve_stretch_and_tight_parent_minimums() {
    use incular_config::{CrossAxisAlignment, TargetPlatform};
    use incular_widgets::{Center, Column, ConstrainedBox, SelectableRegion, SizedBox};

    let region = |child| {
        Widget::from(
            SelectableRegion::new(child).context_menu_builder(|_, _| SizedBox::shrink().into()),
        )
    };
    let bounds = |scene: &ParagraphScene, key: &str| {
        let tree = scene.runtime.tree();
        tree.element_bounds(tree.element_with_key(&key.into()).unwrap())
            .unwrap()
    };
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let first = Widget::from(Text::new("row 1")).with_key("selectable");
        let second = Widget::from(Text::new("row 2")).with_key("plain");
        let column =
            Column::new([region(first), second]).cross_axis_alignment(CrossAxisAlignment::Stretch);
        let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, column);
        scene.runtime.set_text_target_platform(platform);
        scene.frame();
        let selectable = bounds(&scene, "selectable");
        let plain = bounds(&scene, "plain");
        assert_eq!(selectable.origin.x, plain.origin.x, "{platform:?}");
        assert_eq!(selectable.size, plain.size, "{platform:?}");

        let child = Widget::from(ConstrainedBox::new(
            Constraints::new(0., 200., 0., 200.),
            Column::new([Text::new("Row 1")]).cross_axis_alignment(CrossAxisAlignment::Stretch),
        ))
        .with_key("bounded");
        let content = Center::new(ConstrainedBox::new(
            Constraints::new(300., f32::INFINITY, 400., f32::INFINITY),
            region(child),
        ));
        let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, content);
        scene.runtime.set_text_target_platform(platform);
        scene.frame();
        assert_eq!(
            bounds(&scene, "bounded").size,
            Size::new(300., 400.),
            "{platform:?}"
        );
    }
}

#[test]
fn clearing_the_mounted_selection_region_retires_every_fragment() {
    use incular_config::TargetPlatform;
    use incular_text::TextSelection;
    use incular_widgets::SelectionStatus;

    let mut scene = keyboard_selection_scene(TargetPlatform::Linux);
    let first = scene.offset_of("first", 2);
    scene.finish_click(first);
    scene.mouse(PointerPhase::Down, first);
    scene.frame();
    assert_eq!(
        paragraph_selections(&scene, "first"),
        [TextSelection::new(0, 3)]
    );
    let check = |scene: &ParagraphScene, key, base, extent| {
        assert_eq!(
            paragraph_selections(scene, key),
            [TextSelection::new(base, extent)]
        );
    };
    let end = scene.offset_of("first", 4);
    scene.mouse(PointerPhase::Move, end);
    scene.frame();
    check(&scene, "first", 0, 7);
    let end = scene.offset_of("second", 5);
    scene.mouse(PointerPhase::Move, end);
    scene.frame();
    check(&scene, "first", 0, 12);
    check(&scene, "second", 0, 6);
    let end = scene.offset_of("third", 6);
    scene.mouse(PointerPhase::Move, end);
    scene.mouse(PointerPhase::Up, end);
    scene.frame();
    check(&scene, "first", 0, 12);
    check(&scene, "second", 0, 14);
    check(&scene, "third", 0, 11);

    let tree = scene.runtime.tree();
    let first_label = tree.element_with_key(&"first".into()).unwrap();
    let region = tree.selectable_text_region(first_label).unwrap();
    assert!(scene.runtime.clear_selectable_region_selection(region));
    for key in ["first", "second", "third"] {
        assert!(paragraph_selections(&scene, key).is_empty(), "{key}");
    }
    assert_eq!(
        scene.controller.selection_geometry().status,
        SelectionStatus::None
    );
    assert!(scene.controller.selected_content().is_none());
    assert_eq!(scene.controller.registered_child_count(), 3);

    // A later contact can start selecting, but a clear during that drag
    // must stop the current pointer from recreating a range on release.
    let start = scene.offset_of("first", 2);
    let middle = scene.offset_of("second", 4);
    let end = scene.offset_of("third", 5);
    scene.mouse(PointerPhase::Down, start);
    scene.mouse(PointerPhase::Move, middle);
    scene.frame();
    assert!(scene.controller.selected_content().is_some());
    assert!(scene.runtime.clear_selectable_region_selection(region));
    scene.mouse(PointerPhase::Move, end);
    scene.mouse(PointerPhase::Up, end);
    scene.frame();
    assert!(scene.controller.selected_content().is_none());
    assert!(!scene.runtime.clear_selectable_region_selection(region));
}

fn touch_long_press(scene: &mut ParagraphScene, target: Offset) {
    use incular_core::PointerDeviceKind::Touch;
    use std::time::Duration;

    scene.pointer(Touch, PointerPhase::Down, target);
    scene.now += Duration::from_millis(484);
    scene.frame();
    scene.pointer(Touch, PointerPhase::Up, target);
    scene.frame();
}

#[test]
fn escape_dismisses_the_selection_toolbar_without_losing_the_word() {
    use incular_text::TextSelection;
    use incular_widgets::{SelectableRegion, SizedBox};

    let region = SelectableRegion::new(Widget::from(Text::new("How are you?")).with_key("text"))
        .context_menu_builder(|_, _| Widget::from(SizedBox::shrink()).with_key("toolbar"));
    let mut scene = ParagraphScene::new(TextShortcutPlatform::Android, region);
    let point = scene.offset_of("text", 6);
    touch_long_press(&mut scene, point);
    assert_eq!(
        paragraph_selections(&scene, "text"),
        [TextSelection::new(4, 7)]
    );
    let toolbar = || incular_widgets::internal::Key::from("toolbar");
    assert!(scene.runtime.tree().element_with_key(&toolbar()).is_some());
    let event = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Escape), Code::Escape);
    let _ = scene.runtime.handle_input(InputEvent::Key(event));
    scene.frame();
    assert!(scene.runtime.tree().element_with_key(&toolbar()).is_none());
    assert_eq!(
        paragraph_selections(&scene, "text"),
        [TextSelection::new(4, 7)]
    );
}

#[test]
fn selection_toolbar_buttons_copy_or_select_all_from_actual_taps() {
    use incular_config::TargetPlatform;
    use incular_core::{Color, PointerDeviceKind::Touch};
    use incular_text::TextSelection;
    use incular_widgets::{
        Column, ContextMenuButtonType as ButtonType, GestureDetector, HitTestBehavior,
        SelectableRegion,
    };

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        for action in ["copy", "select_all"] {
            let label = |key: &'static str, text| {
                Widget::from(Text::new(text).style(TextStyle::new().font_size(48.))).with_key(key)
            };
            let region = SelectableRegion::new(Column::new([
                label("first", "How are you?"),
                label("second", "Good, and you?"),
                label("third", "Fine, thank you."),
            ]))
            .context_menu_builder(|_, menu| {
                Column::new(menu.button_items.iter().filter_map(|item| {
                    let name = match item.button_type() {
                        ButtonType::Copy => "copy",
                        ButtonType::SelectAll => "select_all",
                        _ => return None,
                    };
                    let item = item.clone();
                    Some(
                        Widget::from(
                            GestureDetector::new(Widget::box_(
                                Size::new(120., 40.),
                                Color::TRANSPARENT,
                            ))
                            .behavior(HitTestBehavior::Opaque)
                            .on_tap(move || item.press()),
                        )
                        .with_key(name),
                    )
                }))
                .into()
            });
            let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, region);
            scene.runtime.set_text_target_platform(platform);
            let selected = scene.offset_of("third", 7);
            touch_long_press(&mut scene, selected);
            assert_eq!(
                paragraph_selections(&scene, "third"),
                [TextSelection::new(6, 11)]
            );
            let tree = scene.runtime.tree();
            let button = tree.element_with_key(&action.into()).unwrap();
            let rect = tree.element_bounds(button).unwrap();
            let point = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
            scene.pointer(Touch, PointerPhase::Down, point);
            scene.frame();
            scene.pointer(Touch, PointerPhase::Up, point);
            scene.frame();
            let mut application = incular_runtime::Application::from_runtime(scene.runtime, |_| {});
            application.process_runtime_work_at(scene.now);
            scene.runtime = application.into_runtime();
            scene.frame();

            if action == "copy" {
                let clipboard = scene
                    .runtime
                    .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
                    .expect("Copy button must write plain text");
                assert_eq!(
                    clipboard.plain_text_value().unwrap().as_deref(),
                    Some("thank")
                );
                if matches!(platform, TargetPlatform::Android | TargetPlatform::Fuchsia) {
                    for key in ["first", "second", "third"] {
                        assert!(
                            paragraph_selections(&scene, key).is_empty(),
                            "{platform:?} {key}"
                        );
                    }
                } else {
                    assert_eq!(
                        paragraph_selections(&scene, "third"),
                        [TextSelection::new(6, 11)]
                    );
                }
            } else {
                for (key, extent) in [("first", 12), ("second", 14), ("third", 16)] {
                    assert_eq!(
                        paragraph_selections(&scene, key),
                        [TextSelection::new(0, extent)]
                    );
                }
                let mobile = matches!(
                    platform,
                    TargetPlatform::Android | TargetPlatform::Fuchsia | TargetPlatform::Ios
                );
                assert_eq!(
                    scene
                        .runtime
                        .tree()
                        .element_with_key(&"select_all".into())
                        .is_some(),
                    mobile,
                    "{platform:?}"
                );
            }
        }
    }
}

#[test]
fn selection_listener_reports_widget_span_offsets_in_both_directions() {
    use incular_widgets::{
        Column, SelectedContentRange, SelectionListener, SelectionListenerNotifier, SelectionStatus,
    };

    let notifier = SelectionListenerNotifier::new();
    let span = TextSpan::new("Hello world, ").child(WidgetSpan::new(1));
    let rich = RichParagraph::new(RichText::new(span)).child(
        1,
        Widget::from(Text::new("how are you today.")).with_key("inline"),
    );
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        SelectionListener::new(
            notifier.clone(),
            Column::new([Widget::from(rich).with_key("outer")]),
        ),
    );
    let check = |from, to| {
        let selection = notifier.selection();
        assert_eq!(selection.range, Some(SelectedContentRange::new(from, to)));
        assert_eq!(
            selection.status,
            if from == to {
                SelectionStatus::Collapsed
            } else {
                SelectionStatus::Uncollapsed
            },
        );
    };

    let start = scene.offset_of("outer", 0);
    scene.mouse(PointerPhase::Down, start);
    for (key, byte, to) in [("outer", 1, 1), ("outer", 10, 10), ("inline", 10, 23)] {
        let point = scene.offset_of(key, byte);
        scene.mouse(PointerPhase::Move, point);
        scene.frame();
        check(0, to);
    }
    let end = scene.offset_of("inline", 10);
    scene.mouse(PointerPhase::Up, end);
    scene.frame();
    check(0, 23);

    let point = scene.offset_of("inline", 3);
    scene.finish_click(point);
    check(16, 16);
    scene.now += std::time::Duration::from_millis(301);
    let point = scene.offset_of("inline", 4);
    scene.mouse(PointerPhase::Down, point);
    scene.mouse(PointerPhase::Move, start);
    scene.frame();
    check(17, 0);
    scene.mouse(PointerPhase::Up, start);
    scene.frame();
    check(17, 0);
    scene.finish_click(start);
    check(0, 0);
}

#[test]
fn registering_plain_paragraphs_does_not_add_accessibility_focus_stops() {
    use incular_semantics::SemanticActionKind as Action;
    use incular_widgets::Column;

    let row = |key: &'static str, label| Widget::from(Text::new(label)).with_key(key);
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Column::new([row("one", "Line one"), row("two", "Line two")]),
    );
    let one = scene
        .runtime
        .tree()
        .element_with_key(&"one".into())
        .unwrap();
    let point = scene.offset_of("one", 2);
    scene.finish_click(point);
    // The runtime can still route keyboard selection through its pressed
    // paragraph. That synthetic focus does not belong in the semantic tree.
    assert_eq!(scene.runtime.focused_element(), Some(one));

    let semantics = scene.runtime.tree().semantics();
    let mut labels = semantics
        .iter()
        .filter_map(|(_, node)| {
            node.label.as_deref().map(|label| {
                assert!(!node.state.focusable);
                assert!(!node.state.focused);
                assert!(!node.actions.contains(&Action::Focus));
                assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
                label
            })
        })
        .collect::<Vec<_>>();
    labels.sort_unstable();
    assert_eq!(labels, ["Line one", "Line two"]);
}

fn tap_selection_touch(scene: &mut ParagraphScene, point: Offset) {
    use incular_core::PointerDeviceKind::Touch;

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        scene.pointer(Touch, phase, point);
        scene.frame();
    }
}

#[test]
fn mobile_touch_double_tap_drag_selects_whole_words_and_spaces() {
    use incular_config::TargetPlatform;
    use incular_core::PointerDeviceKind::Touch;
    use incular_text::TextSelection;
    use std::time::Duration;

    let text = || {
        Widget::from(
            Text::new("How are you")
                .style(TextStyle::new().font_family("monospace").font_size(48.)),
        )
        .with_key("text")
    };
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
    ] {
        let mut scene = ParagraphScene::new(
            TextShortcutPlatform::Linux,
            Align::new(Alignment::CENTER, text()),
        );
        scene.runtime.set_text_target_platform(platform);
        let start = scene.offset_of("text", 2);
        tap_selection_touch(&mut scene, start);
        scene.pointer(Touch, PointerPhase::Down, start);
        scene.frame();
        assert_eq!(
            scene.selection_of("text"),
            TextSelection::new(0, 3),
            "{platform:?}"
        );

        for (offset, extent) in [(3, 4), (4, 7), (7, 8), (8, 11), (1, 3)] {
            let point = scene.offset_of("text", offset);
            scene.pointer(Touch, PointerPhase::Move, point);
            scene.frame();
            assert_eq!(
                scene.selection_of("text"),
                TextSelection::new(0, extent),
                "{platform:?} {offset}"
            );
        }
        scene.pointer(Touch, PointerPhase::Up, scene.offset_of("text", 1));
        scene.frame();
        let next = scene.offset_of("text", 5);
        tap_selection_touch(&mut scene, next);
        assert_eq!(scene.selection_of("text"), TextSelection::collapsed(5));
        scene.now += Duration::from_millis(301);
        tap_selection_touch(&mut scene, next);
        scene.pointer(Touch, PointerPhase::Down, next);
        scene.frame();
        assert_eq!(scene.selection_of("text"), TextSelection::new(4, 7));
        let outside = next + Offset::new(0., 200.);
        scene.pointer(Touch, PointerPhase::Move, outside);
        scene.frame();
        assert_eq!(scene.selection_of("text"), TextSelection::new(4, 11));
        scene.pointer(Touch, PointerPhase::Up, outside);
    }
}

#[test]
fn mobile_touch_double_tap_drag_crosses_paragraphs_and_preserves_direction() {
    use incular_config::TargetPlatform;
    use incular_core::PointerDeviceKind::Touch;
    use incular_text::TextSelection;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
    ] {
        let mut scene = keyboard_selection_scene(platform);
        let point = scene.offset_of("first", 2);
        tap_selection_touch(&mut scene, point);
        scene.pointer(Touch, PointerPhase::Down, point);
        scene.frame();
        let check = |scene: &ParagraphScene, key, base, extent| {
            assert_eq!(
                paragraph_selections(scene, key),
                [TextSelection::new(base, extent)],
                "{platform:?} {key}"
            );
        };
        check(&scene, "first", 0, 3);
        let mut to = point;
        for (key, offset) in [
            ("first", 4),
            ("second", 5),
            ("third", 6),
            ("second", 5),
            ("first", 4),
        ] {
            to = scene.offset_of(key, offset);
            scene.pointer(Touch, PointerPhase::Move, to);
            scene.frame();
            match key {
                "first" => {
                    check(&scene, "first", 0, 7);
                    assert!(paragraph_selections(&scene, "second").is_empty());
                    assert!(paragraph_selections(&scene, "third").is_empty());
                }
                "second" => {
                    check(&scene, "first", 0, 12);
                    check(&scene, "second", 0, 6);
                    assert!(paragraph_selections(&scene, "third").is_empty());
                }
                _ => {
                    check(&scene, "first", 0, 12);
                    check(&scene, "second", 0, 14);
                    check(&scene, "third", 0, 11);
                }
            }
        }
        scene.pointer(Touch, PointerPhase::Up, to);
        scene.frame();

        let mut scene = keyboard_selection_scene(platform);
        let point = scene.offset_of("third", 10);
        tap_selection_touch(&mut scene, point);
        scene.pointer(Touch, PointerPhase::Down, point);
        scene.frame();
        check(&scene, "third", 6, 11);
        for (key, offset) in [("third", 4), ("second", 5), ("first", 6)] {
            to = scene.offset_of(key, offset);
            scene.pointer(Touch, PointerPhase::Move, to);
            scene.frame();
            match key {
                "third" => check(&scene, "third", 11, 4),
                "second" => {
                    check(&scene, "third", 11, 0);
                    check(&scene, "second", 14, 5);
                }
                _ => {
                    check(&scene, "third", 11, 0);
                    check(&scene, "second", 14, 0);
                    check(&scene, "first", 12, 4);
                }
            }
        }
        scene.pointer(Touch, PointerPhase::Up, to);
    }
}

#[test]
fn android_and_ios_touch_triple_taps_do_not_select_a_paragraph() {
    use incular_config::TargetPlatform;
    use incular_core::PointerDeviceKind::Touch;
    use incular_text::TextSelection;

    let text = "Hello world this is some long piece of text \
        that will represent a long paragraph, when triple clicking this block \
        of text all of it will be selected.\n\
        This will be the start of a new line. When triple clicking this block \
        of text all of it should be selected.";
    for platform in [TargetPlatform::Android, TargetPlatform::Ios] {
        let view = Align::new(
            Alignment::CENTER,
            Widget::from(Text::new(text)).with_key("text"),
        );
        let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, view.clone());
        scene.runtime.set_text_target_platform(platform);
        let point = scene.offset_of("text", 2);
        scene.finish_click(point);
        scene.finish_click(point);
        scene.mouse(PointerPhase::Down, point);
        scene.frame();
        assert_eq!(scene.selection_of("text"), TextSelection::new(0, 150));
        let end = scene.offset_of("text", 155);
        scene.mouse(PointerPhase::Move, end);
        scene.frame();
        assert_eq!(scene.selection_of("text"), TextSelection::new(0, 257));
        scene.mouse(PointerPhase::Up, end);

        let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, view);
        scene.runtime.set_text_target_platform(platform);
        let point = scene.offset_of("text", 2);
        tap_selection_touch(&mut scene, point);
        tap_selection_touch(&mut scene, point);
        assert_eq!(scene.selection_of("text"), TextSelection::new(0, 5));
        scene.pointer(Touch, PointerPhase::Down, point);
        scene.frame();
        scene.pointer(Touch, PointerPhase::Up, point);
        scene.frame();
        let want = if platform == TargetPlatform::Android {
            TextSelection::collapsed(2)
        } else {
            TextSelection::new(0, 5)
        };
        assert_eq!(scene.selection_of("text"), want, "{platform:?}");
    }
}

fn selectable_mixed_inline_scene(
    platform: incular_config::TargetPlatform,
    leading: &str,
) -> ParagraphScene {
    let style = TextStyle::new().font_size(16.);
    let outer = Widget::from(
        RichParagraph::new(RichText::new(
            TextSpan::new(leading)
                .style(style.clone())
                .child(WidgetSpan::new(1))
                .child(TextSpan::new("Fine, thank you.").style(style.clone())),
        ))
        .child(
            1,
            Widget::from(Text::new("Good, and you?").style(style)).with_key("inner"),
        ),
    )
    .with_key("outer");
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        Align::new(Alignment::CENTER, outer),
    );
    scene.runtime.set_text_target_platform(platform);
    scene
}

fn displayed_caret(scene: &ParagraphScene, key: &str, byte: usize) -> Offset {
    let tree = scene.runtime.tree();
    let label = tree.element_with_key(&key.into()).unwrap();
    let (transform, _) = tree.element_geometry(label).unwrap();
    let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
    let (line, x) = layout
        .lines
        .iter()
        .enumerate()
        .find_map(|(index, line)| {
            let x = layout
                .line_caret_positions(index)
                .iter()
                .find(|point| point.offset == byte)?
                .x;
            Some((line, x))
        })
        .unwrap();
    let point = transform.transform_point(Offset::new(x, line.top + line.height - 2.));
    assert_eq!(
        tree.selectable_text_position_at(label, point),
        Some(byte),
        "{key} at {byte}"
    );
    point
}

const MIXED_INLINE_PLATFORMS: [incular_config::TargetPlatform; 4] = [
    incular_config::TargetPlatform::Android,
    incular_config::TargetPlatform::Windows,
    incular_config::TargetPlatform::Linux,
    incular_config::TargetPlatform::Fuchsia,
];

#[test]
fn mouse_copy_concatenates_the_partial_outer_and_full_inline_paragraphs() {
    const START: &str = "How are you?";
    for platform in MIXED_INLINE_PLATFORMS {
        let mut scene = selectable_mixed_inline_scene(platform, START);
        let first = displayed_caret(&scene, "outer", 2);
        let last = displayed_caret(&scene, "outer", START.len() + '\u{fffc}'.len_utf8() + 4);
        scene.mouse(PointerPhase::Down, first);
        scene.frame();
        scene.mouse(PointerPhase::Move, last);
        scene.mouse(PointerPhase::Up, last);
        scene.frame();
        region_keyboard_shortcut(&mut scene.runtime, Code::KeyC, Modifiers::CONTROL);
        let clipboard = scene
            .runtime
            .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
            .unwrap();
        assert_eq!(
            clipboard.plain_text_value().unwrap().as_deref(),
            Some("w are you?Good, and you?Fine"),
            "{platform:?}"
        );
    }
}

#[test]
fn double_mouse_click_extends_by_word_through_inline_widgets_in_clipboard_order() {
    const START: &str = "How are you?";
    for platform in MIXED_INLINE_PLATFORMS {
        let mut scene = selectable_mixed_inline_scene(platform, START);
        let first = displayed_caret(&scene, "outer", 0);
        let last = displayed_caret(&scene, "outer", START.len() + '\u{fffc}'.len_utf8() + 4);
        scene.finish_click(first);
        scene.mouse(PointerPhase::Down, first);
        scene.frame();
        scene.mouse(PointerPhase::Move, last);
        scene.mouse(PointerPhase::Up, last);
        scene.frame();
        region_keyboard_shortcut(&mut scene.runtime, Code::KeyC, Modifiers::CONTROL);
        let clipboard = scene
            .runtime
            .read_clipboard(TransferReadRequest::format(TransferFormat::PlainText))
            .unwrap();
        assert_eq!(
            clipboard.plain_text_value().unwrap().as_deref(),
            Some("How are you?Good, and you?Fine,"),
            "{platform:?}"
        );
    }
}

#[test]
fn double_click_drag_across_a_line_break_into_an_inline_widget_does_not_panic() {
    for platform in MIXED_INLINE_PLATFORMS {
        let mut scene = selectable_mixed_inline_scene(platform, "How are you\n?");
        let first = displayed_caret(&scene, "outer", 0);
        let last = displayed_caret(&scene, "inner", 2);
        scene.finish_click(first);
        scene.mouse(PointerPhase::Down, first);
        scene.frame();
        scene.mouse(PointerPhase::Move, last);
        scene.frame();
        scene.mouse(PointerPhase::Up, last);
        scene.frame();
        assert!(
            !paragraph_selections(&scene, "inner").is_empty(),
            "{platform:?}"
        );
    }
}

#[test]
fn reverse_mouse_drag_from_paragraph_corners_selects_all_nested_inline_fragments() {
    use incular_config::TargetPlatform;
    use incular_widgets::Column;

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let labels = (1..=5).map(|index| {
            let span = TextSpan::empty()
                .child(WidgetSpan::new(1))
                .child(TextSpan::new(format!("Item {index}")));
            let inline_label = Widget::from(Text::new(format!("{index}. ")))
                .with_key(format!("inner-{index}").as_str());
            Widget::from(RichParagraph::new(RichText::new(span)).child(1, inline_label))
                .with_key(format!("outer-{index}").as_str())
        });
        let mut scene = ParagraphScene::new(TextShortcutPlatform::Linux, Column::new(labels));
        scene.runtime.set_text_target_platform(platform);
        let bounds = |scene: &ParagraphScene, key: &str| {
            let tree = scene.runtime.tree();
            tree.element_bounds(tree.element_with_key(&key.into()).unwrap())
                .unwrap()
        };
        let lower = bounds(&scene, "outer-5");
        let start = lower.origin + Offset::new(lower.size.width, lower.size.height);
        let end = bounds(&scene, "outer-1").origin;
        assert!(
            scene.runtime.tree().hit_test(start).is_none(),
            "{platform:?}: the paragraph's bottom edge is half-open"
        );
        scene.mouse(PointerPhase::Down, start);
        scene.frame();
        scene.mouse(PointerPhase::Move, end);
        scene.frame();
        scene.mouse(PointerPhase::Up, end);
        scene.frame();
        for index in 1..=5 {
            assert_eq!(
                paragraph_selections(&scene, &format!("inner-{index}")),
                [incular_text::TextSelection::new(3, 0)],
                "{platform:?}: inner {index}",
            );
            let placeholder = '\u{fffc}'.len_utf8();
            assert_eq!(
                paragraph_selections(&scene, &format!("outer-{index}")),
                [incular_text::TextSelection::new(
                    placeholder + 6,
                    placeholder
                )],
                "{platform:?}: outer {index}",
            );
        }
        assert_eq!(
            scene.controller.selected_text(),
            "1. Item 12. Item 23. Item 34. Item 45. Item 5"
        );
    }
}

#[test]
fn selection_region_does_not_merge_its_child_semantics() {
    use incular_semantics::{Role, SemanticAction, SemanticActionKind as Action};
    use incular_widgets::{
        Center, Column, FocusableActionDetector, GestureDetector, SelectableRegion, Semantics,
    };
    use std::{cell::Cell, rc::Rc};

    let node = incular_widgets::FocusNode::new();
    let outer_taps = Rc::new(Cell::new(0));
    let inner_taps = Rc::new(Cell::new(0));
    let button = Semantics::new(
        FocusableActionDetector::new(GestureDetector::new(Text::new("Button")).on_tap({
            let taps = inner_taps.clone();
            move || taps.set(taps.get() + 1)
        }))
        .focus_node(node.clone()),
    )
    .label("button")
    .button(true)
    .enabled(true)
    .focusable(true)
    .on_tap({
        let taps = outer_taps.clone();
        move || taps.set(taps.get() + 1)
    })
    .on_focus(|| {});
    let body = Column::new([
        Widget::from(Text::new("Line one")),
        Widget::from(Text::new("Line two")),
        Widget::from(button),
    ]);
    let mut scene = ParagraphScene::new(
        TextShortcutPlatform::Linux,
        SelectableRegion::new(Center::new(body)),
    );
    let semantics = scene.runtime.tree().semantics();
    let find = |label| {
        let mut matching = semantics
            .iter()
            .filter_map(|(id, node)| (node.label.as_deref() == Some(label)).then_some((id, node)));
        let target = matching
            .next()
            .unwrap_or_else(|| panic!("missing label {label:?}"));
        assert!(matching.next().is_none(), "duplicate label {label:?}");
        target
    };
    let (line_one, first) = find("Line one");
    let (line_two, second) = find("Line two");
    let (button_id, button) = find("button");
    let (inner_button, inner) = find("Button");
    for node in [first, second, button, inner] {
        assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
    }
    let ordered_siblings = [line_one, line_two, button_id];
    assert!(
        semantics
            .iter()
            .any(|(_, node)| node.children.as_slice() == ordered_siblings)
            || semantics.roots() == ordered_siblings
    );
    for node in [first, second] {
        assert!(!node.state.focusable);
        assert!(!node.actions.contains(&Action::Focus));
    }
    assert_eq!(button.role, Role::Button);
    assert!(button.state.enabled && button.state.has_enabled_state && button.state.focusable);
    assert!(button.actions.contains(&Action::Activate));
    assert!(button.actions.contains(&Action::Focus));
    assert!(
        button.children.as_slice() == [inner_button],
        "{:?}",
        semantics
            .iter()
            .map(|(id, node)| {
                (
                    id,
                    node.label.as_deref(),
                    node.children.as_slice(),
                    node.actions.as_slice(),
                )
            })
            .collect::<Vec<_>>()
    );
    assert!(inner.children.is_empty());
    assert!(inner.state.focusable && inner.actions.contains(&Action::Activate));
    assert!(inner.actions.contains(&Action::Focus));
    assert!(
        scene
            .runtime
            .dispatch_semantic_action(button_id, SemanticAction::Activate)
    );
    assert!(
        scene
            .runtime
            .dispatch_semantic_action(inner_button, SemanticAction::Activate)
    );
    assert_eq!(outer_taps.get(), 1);
    assert_eq!(inner_taps.get(), 1);
    assert!(
        scene
            .runtime
            .dispatch_semantic_action(inner_button, SemanticAction::Focus)
    );
    scene.frame();
    assert!(node.has_primary_focus());
}

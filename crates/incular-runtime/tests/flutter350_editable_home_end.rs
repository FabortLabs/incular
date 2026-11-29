//! Pinned Flutter 3.50.0 EditableText Home and End behavior across six platforms.

use std::{cell::Cell, rc::Rc};

use incular_config::{Alignment, Constraints, TargetPlatform, TextDirection};
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::Runtime;
use incular_text::{
    SelectionChangedCause, TextAffinity, TextAlign, TextEditingController, TextSelection, TextStyle,
};
use incular_widgets::{Align, EditableText, FocusNode, SizedBox};

const HARD: &str = "Now is the time for\nall good people\nto come to the aid\nof their country.";
const WRAPPED: &str = concat!(
    "Now is the time for all good people to come to the aid of their country. ",
    "Now is the time for all good people to come to the aid of their country."
);
const PLATFORMS: [TargetPlatform; 6] = [
    TargetPlatform::Android,
    TargetPlatform::Fuchsia,
    TargetPlatform::Ios,
    TargetPlatform::Linux,
    TargetPlatform::MacOs,
    TargetPlatform::Windows,
];

struct Scene {
    runtime: Runtime,
    controller: TextEditingController,
    cause: Rc<Cell<Option<SelectionChangedCause>>>,
    platform: TargetPlatform,
}

impl Scene {
    fn new(platform: TargetPlatform, text: &str, font: &[u8]) -> Self {
        Self::with_alignment(platform, text, font, TextAlign::Right)
    }

    fn with_alignment(platform: TargetPlatform, text: &str, font: &[u8], align: TextAlign) -> Self {
        const FONT: &str = "FlutterTest editor Home End";
        incular_text::register_application_font_as(FONT, font.to_vec());
        let controller = TextEditingController::with_text(text);
        controller.set_selection_with_affinity(TextSelection::collapsed(0), TextAffinity::Upstream);
        let focus = FocusNode::new();
        let cause = Rc::new(Cell::new(None));
        let seen = cause.clone();
        let field = EditableText::new(controller.clone())
            .focus_node(focus.clone())
            .autofocus(true)
            .text_direction(TextDirection::Ltr)
            .text_align(align)
            .max_lines(Some(10))
            .style(TextStyle::new().font_size(14.).font_family(FONT))
            .on_selection_changed(move |_, cause| seen.set(Some(cause)));
        let root = Align::new(
            Alignment::TOP_LEFT,
            SizedBox::new().width(400.).child(field),
        );
        let mut runtime = Runtime::new(root.into()).unwrap();
        runtime.set_text_target_platform(platform);
        let mut scene = Self {
            runtime,
            controller,
            cause,
            platform,
        };
        scene.frame();
        assert!(focus.has_primary_focus());
        scene
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
    }

    fn key(&mut self, code: Code, named: NamedKey, shift: bool) {
        self.chord(code, named, shift, false);
    }

    fn chord(&mut self, code: Code, named: NamedKey, shift: bool, primary: bool) {
        let (primary_flag, primary_key, primary_code) = if self.apple() {
            (Modifiers::META, NamedKey::Meta, Code::MetaLeft)
        } else {
            (Modifiers::CONTROL, NamedKey::Control, Code::ControlLeft)
        };
        self.modified_chord(
            code,
            named,
            shift,
            primary.then_some((primary_flag, primary_key, primary_code)),
        );
    }

    fn modified_chord(
        &mut self,
        code: Code,
        named: NamedKey,
        shift: bool,
        extra: Option<(Modifiers, NamedKey, Code)>,
    ) {
        let mut modifiers = Modifiers::empty();
        let mut keys = Vec::new();
        if let Some((flag, key, code)) = extra {
            keys.push((flag, KeyboardKey::Named(key), code));
        }
        if shift {
            keys.push((
                Modifiers::SHIFT,
                KeyboardKey::Named(NamedKey::Shift),
                Code::ShiftLeft,
            ));
        }
        for (flag, key, code) in &keys {
            modifiers.insert(*flag);
            let _ = self.runtime.dispatch_keyboard_event(KeyboardEvent {
                modifiers,
                ..KeyboardEvent::key_down(key.clone(), *code)
            });
        }
        let key = KeyboardKey::Named(named);
        let _ = self.runtime.dispatch_keyboard_event(KeyboardEvent {
            modifiers,
            ..KeyboardEvent::key_down(key.clone(), code)
        });
        let _ = self.runtime.dispatch_keyboard_event(KeyboardEvent {
            modifiers,
            ..KeyboardEvent::key_up(key, code)
        });
        for (flag, key, code) in keys.into_iter().rev() {
            modifiers.remove(flag);
            let _ = self.runtime.dispatch_keyboard_event(KeyboardEvent {
                modifiers,
                ..KeyboardEvent::key_up(key, code)
            });
        }
        self.frame();
    }

    fn shift_arrow(&mut self, right: bool, by_word: bool) {
        let (code, named) = if right {
            (Code::ArrowRight, NamedKey::ArrowRight)
        } else {
            (Code::ArrowLeft, NamedKey::ArrowLeft)
        };
        let extra = match (self.apple(), by_word) {
            (true, true) | (false, false) => (Modifiers::ALT, NamedKey::Alt, Code::AltLeft),
            (true, false) => (Modifiers::META, NamedKey::Meta, Code::MetaLeft),
            (false, true) => (Modifiers::CONTROL, NamedKey::Control, Code::ControlLeft),
        };
        self.modified_chord(code, named, true, Some(extra));
    }

    fn set_range(&mut self, base: usize, extent: usize, affinity: TextAffinity) {
        self.controller
            .set_selection_with_affinity(TextSelection::new(base, extent), affinity);
        self.frame();
        self.expect_range(base, extent);
    }

    fn expect_range(&self, base: usize, extent: usize) {
        assert_eq!(
            self.controller.selection(),
            TextSelection::new(base, extent),
            "{:?}",
            self.platform
        );
    }

    fn enter_second_line(&mut self, offset: usize) {
        self.key(Code::ArrowDown, NamedKey::ArrowDown, false);
        for _ in 0..3 {
            self.key(Code::ArrowRight, NamedKey::ArrowRight, false);
        }
        self.expect(offset, offset, TextAffinity::Downstream);
        assert_eq!(self.cause.get(), Some(SelectionChangedCause::Keyboard));
    }

    fn apple(&self) -> bool {
        matches!(self.platform, TargetPlatform::Ios | TargetPlatform::MacOs)
    }

    fn expect(&self, base: usize, extent: usize, affinity: TextAffinity) {
        let actual = self.controller.selection();
        assert_eq!(
            (actual.base, actual.extent, self.controller.caret_affinity()),
            (base, extent, affinity),
            "{:?}",
            self.platform
        );
    }
}

fn font() -> Option<Vec<u8>> {
    let path = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
    Some(std::fs::read(path).unwrap())
}

#[test]
fn home_and_end_match_platform_behavior_at_explicit_line_breaks() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, HARD, &font);
        scene.enter_second_line(23);
        scene.key(Code::Home, NamedKey::Home, false);
        let home = if scene.apple() { 23 } else { 20 };
        scene.expect(home, home, TextAffinity::Downstream);
        assert_eq!(scene.controller.text(), HARD);
        scene.key(Code::End, NamedKey::End, false);
        if scene.apple() {
            scene.expect(23, 23, TextAffinity::Downstream);
        } else {
            scene.expect(35, 35, TextAffinity::Upstream);
        }
        assert_eq!(scene.controller.text(), HARD);
    }
}

#[test]
fn repeated_home_obeys_the_host_soft_wrap_policy() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, WRAPPED, &font);
        scene.enter_second_line(32);
        scene.key(Code::Home, NamedKey::Home, false);
        let first = if scene.apple() { 32 } else { 29 };
        scene.expect(first, first, TextAffinity::Downstream);
        assert_eq!(scene.controller.text(), WRAPPED);
        scene.key(Code::Home, NamedKey::Home, false);
        let second = match platform {
            TargetPlatform::Ios | TargetPlatform::MacOs => 32,
            TargetPlatform::Linux => 29,
            _ => 0,
        };
        scene.expect(second, second, TextAffinity::Downstream);
    }
}

#[test]
fn repeated_end_obeys_the_host_soft_wrap_policy() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, WRAPPED, &font);
        scene.enter_second_line(32);
        scene.key(Code::End, NamedKey::End, false);
        let first = if scene.apple() { 32 } else { 58 };
        let affinity = if scene.apple() {
            TextAffinity::Downstream
        } else {
            TextAffinity::Upstream
        };
        scene.expect(first, first, affinity);
        assert_eq!(scene.controller.text(), WRAPPED);
        scene.key(Code::End, NamedKey::End, false);
        let second = match platform {
            TargetPlatform::Ios | TargetPlatform::MacOs => 32,
            TargetPlatform::Linux => 58,
            _ => 84,
        };
        scene.expect(second, second, affinity);
    }
}

#[test]
fn shift_home_and_end_keep_the_keyboard_selection_anchor() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, HARD, &font);
        scene.enter_second_line(23);
        scene.key(Code::Home, NamedKey::Home, true);
        let selection = scene.controller.selection();
        assert_eq!(
            (selection.base, selection.extent),
            (23, if scene.apple() { 0 } else { 20 }),
            "{platform:?}"
        );
        assert_eq!(scene.controller.text(), HARD);
        scene.controller.set_selection(TextSelection::collapsed(23));
        scene.frame();
        scene.key(Code::End, NamedKey::End, true);
        let selection = scene.controller.selection();
        // Flutter's TextSelection equality intentionally does not compare
        // its stored affinity for a non-collapsed range.
        assert_eq!(
            (selection.base, selection.extent),
            (23, if scene.apple() { 72 } else { 35 }),
            "{platform:?}"
        );
        assert_eq!(scene.controller.text(), HARD);
    }
}

#[test]
fn windows_shift_line_keys_invert_the_selection_without_collapsing() {
    let Some(font) = font() else { return };
    let mut scene = Scene::new(TargetPlatform::Windows, HARD, &font);
    for _ in 0..4 {
        scene.key(Code::ArrowRight, NamedKey::ArrowRight, false);
    }
    scene.expect(4, 4, TextAffinity::Downstream);
    for (code, named, extent) in [
        (Code::End, NamedKey::End, 19),
        (Code::Home, NamedKey::Home, 0),
        (Code::End, NamedKey::End, 19),
    ] {
        scene.key(code, named, true);
        assert_eq!(scene.controller.selection(), TextSelection::new(4, extent));
    }
}

#[test]
fn primary_home_and_end_move_to_document_edges_off_apple() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, HARD, &font);
        scene.chord(Code::End, NamedKey::End, false, true);
        if scene.apple() {
            scene.expect(0, 0, TextAffinity::Upstream);
        } else {
            scene.expect(HARD.len(), HARD.len(), TextAffinity::Downstream);
        }
        scene.chord(Code::Home, NamedKey::Home, false, true);
        scene.expect(
            0,
            0,
            if scene.apple() {
                TextAffinity::Upstream
            } else {
                TextAffinity::Downstream
            },
        );
    }
}

#[test]
fn primary_shift_home_and_end_extend_to_document_edges_off_apple() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, HARD, &font);
        scene.chord(Code::End, NamedKey::End, true, true);
        if scene.apple() {
            scene.expect(0, 0, TextAffinity::Upstream);
        } else {
            assert_eq!(
                scene.controller.selection(),
                TextSelection::new(0, HARD.len())
            );
        }
        scene
            .controller
            .set_selection(TextSelection::collapsed(HARD.len()));
        scene.frame();
        scene.chord(Code::Home, NamedKey::Home, true, true);
        if scene.apple() {
            scene.expect(HARD.len(), HARD.len(), TextAffinity::Downstream);
        } else {
            assert_eq!(
                scene.controller.selection(),
                TextSelection::new(HARD.len(), 0)
            );
        }
    }
}

#[test]
fn mac_home_and_end_scroll_to_the_document_edges_without_changing_selection() {
    let Some(font) = font() else { return };
    let mut scene = Scene::new(TargetPlatform::MacOs, WRAPPED, &font);
    let editor = scene.runtime.focused_element().unwrap();
    let offset = |scene: &Scene| {
        scene
            .runtime
            .tree()
            .text_field_scroll_offset(editor)
            .unwrap()
            .y
    };
    assert_eq!(offset(&scene), 0.);
    let max = scene
        .runtime
        .tree()
        .editable_max_scroll_extent(editor)
        .unwrap();
    scene.key(Code::End, NamedKey::End, false);
    assert_eq!(offset(&scene), max);
    scene.key(Code::Home, NamedKey::Home, false);
    assert_eq!(offset(&scene), 0.);
    scene.expect(0, 0, TextAffinity::Upstream);
}

#[test]
fn mac_shift_home_and_end_expand_a_range_to_both_document_edges() {
    let Some(font) = font() else { return };
    let mut scene = Scene::new(TargetPlatform::MacOs, WRAPPED, &font);
    let editor = scene.runtime.focused_element().unwrap();
    let offset = |scene: &Scene| {
        scene
            .runtime
            .tree()
            .text_field_scroll_offset(editor)
            .unwrap()
            .y
    };
    assert_eq!(offset(&scene), 0.);
    scene.enter_second_line(32);
    scene.key(Code::Home, NamedKey::Home, true);
    assert_eq!(offset(&scene), 0.);
    assert_eq!(scene.controller.selection(), TextSelection::new(32, 0));
    scene.key(Code::End, NamedKey::End, true);
    let max = scene
        .runtime
        .tree()
        .editable_max_scroll_extent(editor)
        .unwrap();
    assert_eq!(offset(&scene), max);
    assert_eq!(
        scene.controller.selection(),
        TextSelection::new(0, WRAPPED.len())
    );
}

#[test]
fn a_wrapped_range_uses_its_extent_side_rather_than_the_stored_affinity() {
    let Some(font) = font() else { return };
    for platform in [TargetPlatform::Linux, TargetPlatform::Windows] {
        let mut scene = Scene::new(platform, WRAPPED, &font);
        let windows = platform == TargetPlatform::Windows;
        scene
            .controller
            .set_selection_with_affinity(TextSelection::new(32, 58), TextAffinity::Downstream);
        scene.frame();
        scene.cause.set(None);
        scene.key(Code::End, NamedKey::End, true);
        assert_eq!(
            scene.controller.selection(),
            TextSelection::new(32, if windows { 84 } else { 58 }),
            "{platform:?}"
        );
        assert_eq!(
            scene.cause.get(),
            windows.then_some(SelectionChangedCause::Keyboard)
        );

        scene
            .controller
            .set_selection_with_affinity(TextSelection::new(32, 29), TextAffinity::Upstream);
        scene.frame();
        scene.cause.set(None);
        scene.key(Code::Home, NamedKey::Home, true);
        assert_eq!(
            scene.controller.selection(),
            TextSelection::new(32, if windows { 0 } else { 29 }),
            "{platform:?}"
        );
        assert_eq!(
            scene.cause.get(),
            windows.then_some(SelectionChangedCause::Keyboard)
        );
    }
}

#[test]
fn repeated_shift_home_keeps_the_anchor_and_follows_the_platform_wrap_policy() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, WRAPPED, &font);
        scene.enter_second_line(32);
        scene.key(Code::Home, NamedKey::Home, true);
        assert_eq!(
            scene.controller.selection(),
            TextSelection::new(32, if scene.apple() { 0 } else { 29 }),
            "{platform:?}"
        );
        assert_eq!(scene.controller.text(), WRAPPED);
        scene.key(Code::Home, NamedKey::Home, true);
        assert_eq!(
            scene.controller.selection(),
            TextSelection::new(
                32,
                if platform == TargetPlatform::Linux {
                    29
                } else {
                    0
                }
            ),
            "{platform:?}"
        );
    }
}

#[test]
fn repeated_shift_end_keeps_the_anchor_and_follows_the_platform_wrap_policy() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::new(platform, WRAPPED, &font);
        scene.enter_second_line(32);
        scene.key(Code::End, NamedKey::End, true);
        assert_eq!(
            scene.controller.selection(),
            TextSelection::new(32, if scene.apple() { WRAPPED.len() } else { 58 }),
            "{platform:?}"
        );
        assert_eq!(scene.controller.text(), WRAPPED);
        scene.key(Code::End, NamedKey::End, true);
        let end = match platform {
            TargetPlatform::Ios | TargetPlatform::MacOs => WRAPPED.len(),
            TargetPlatform::Linux => 58,
            _ => 84,
        };
        assert_eq!(
            scene.controller.selection(),
            TextSelection::new(32, end),
            "{platform:?}"
        );
    }
}

const WORDS: &str = "word word word";
const MULTILINE: &str = "word word word\nword word\nword";

#[test]
fn shift_word_navigation_preserves_the_anchor_and_obeys_apple_reversal() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::with_alignment(platform, WORDS, &font, TextAlign::Left);
        scene.set_range(7, 9, TextAffinity::Upstream);
        scene.shift_arrow(true, true);
        scene.expect_range(7, 14);
        scene.shift_arrow(false, true);
        scene.expect_range(7, 10);
        scene.shift_arrow(false, true);
        if scene.apple() {
            scene.expect_range(7, 7);
            assert_eq!(scene.controller.caret_affinity(), TextAffinity::Downstream);
            scene.shift_arrow(false, true);
        }
        scene.expect_range(7, 5);
        scene.shift_arrow(false, true);
        scene.expect_range(7, 0);
        scene.shift_arrow(true, true);
        scene.expect_range(7, 4);
        scene.shift_arrow(true, true);
        if scene.apple() {
            scene.expect_range(7, 7);
            assert_eq!(scene.controller.caret_affinity(), TextAffinity::Upstream);
            scene.shift_arrow(true, true);
        }
        scene.expect_range(7, 9);
    }
}

#[test]
fn shift_line_navigation_respects_real_newlines_and_platform_anchor_rules() {
    let Some(font) = font() else { return };
    for platform in PLATFORMS {
        let mut scene = Scene::with_alignment(platform, MULTILINE, &font, TextAlign::Left);
        scene.set_range(17, 22, TextAffinity::Upstream);
        for _ in 0..3 {
            scene.shift_arrow(true, false);
        }
        scene.expect_range(17, 24);
        for _ in 0..3 {
            scene.shift_arrow(false, false);
        }
        if scene.apple() {
            scene.expect_range(15, 24);
        } else {
            scene.expect_range(17, 15);
        }

        scene.set_range(24, 24, TextAffinity::Upstream);
        scene.shift_arrow(true, false);
        scene.expect_range(24, 24);
        scene.shift_arrow(false, false);
        scene.expect_range(24, 15);

        scene.set_range(15, 15, TextAffinity::Downstream);
        scene.shift_arrow(false, false);
        scene.expect_range(15, 15);
        scene.shift_arrow(true, false);
        scene.expect_range(15, 24);
    }
}

#[test]
fn mac_line_expansion_can_grow_both_edges_on_different_lines() {
    let Some(font) = font() else { return };
    let mut scene = Scene::with_alignment(TargetPlatform::MacOs, MULTILINE, &font, TextAlign::Left);
    scene.set_range(17, 26, TextAffinity::Upstream);
    scene.shift_arrow(true, false);
    scene.expect_range(17, 29);
    for _ in 0..3 {
        scene.shift_arrow(true, false);
    }
    scene.expect_range(17, 29);
    scene.shift_arrow(false, false);
    scene.expect_range(15, 29);
    for _ in 0..3 {
        scene.shift_arrow(false, false);
    }
    scene.expect_range(15, 29);
}

#[test]
fn mac_line_expansion_preserves_direction_and_the_opposite_extent() {
    let Some(font) = font() else { return };
    let text = "Now is the time for all good people to come to the aid of their country";
    let mut scene = Scene::with_alignment(TargetPlatform::MacOs, text, &font, TextAlign::Left);
    for (base, extent, directions, expected) in [
        (10, 10, &[false][..], (10, 0)),
        (10, 10, &[true][..], (10, 29)),
        (10, 10, &[false, true][..], (29, 0)),
        (10, 10, &[true, false][..], (0, 29)),
        (12, 8, &[false][..], (12, 0)),
        (12, 8, &[true][..], (29, 8)),
        (8, 12, &[true][..], (8, 29)),
        (8, 12, &[false][..], (0, 12)),
    ] {
        scene.set_range(base, extent, TextAffinity::Downstream);
        for &right in directions {
            scene.shift_arrow(right, false);
        }
        scene.expect_range(expected.0, expected.1);
    }
}

#[test]
fn mac_shift_home_then_end_expands_from_one_direction_to_the_other() {
    let Some(font) = font() else { return };
    let mut scene = Scene::with_alignment(TargetPlatform::MacOs, WORDS, &font, TextAlign::Left);
    scene.set_range(7, 9, TextAffinity::Upstream);
    scene.key(Code::Home, NamedKey::Home, true);
    scene.expect_range(9, 0);
    scene.key(Code::End, NamedKey::End, true);
    scene.expect_range(0, 14);
}

#[test]
fn vertical_arrow_motion_uses_both_visual_sides_of_a_soft_wrap() {
    let Some(font) = font() else { return };
    let mut scene = Scene::new(TargetPlatform::Linux, WRAPPED, &font);
    let mut seen = Vec::new();
    for (affinity, code, key) in [
        (TextAffinity::Upstream, Code::ArrowUp, NamedKey::ArrowUp),
        (TextAffinity::Upstream, Code::ArrowDown, NamedKey::ArrowDown),
        (TextAffinity::Downstream, Code::ArrowUp, NamedKey::ArrowUp),
        (
            TextAffinity::Downstream,
            Code::ArrowDown,
            NamedKey::ArrowDown,
        ),
    ] {
        scene.set_range(58, 58, affinity);
        scene.key(code, key, false);
        let sel = scene.controller.selection();
        assert!(sel.is_collapsed());
        seen.push((sel.extent, scene.controller.caret_affinity()));
    }
    assert_eq!(
        seen,
        [28, 83, 32, 86].map(|offset| (offset, TextAffinity::Downstream))
    );
}

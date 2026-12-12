use incular_config::{Constraints, TextDirection};
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{FlutterTextSelection, TextAffinity, TextEditingController, TextStyle};
use incular_widgets::EditableText;

const TEXT: &str = "Now is the time for\nall good people\nto come to the aid\nof their country.";
const ALL: &[TextShortcutPlatform] = &[
    TextShortcutPlatform::Android, // Fuchsia has this same shortcut table.
    TextShortcutPlatform::Ios,
    TextShortcutPlatform::Linux,
    TextShortcutPlatform::MacOs,
    TextShortcutPlatform::Windows,
];
const NON_APPLE: &[TextShortcutPlatform] = &[
    TextShortcutPlatform::Android,
    TextShortcutPlatform::Linux,
    TextShortcutPlatform::Windows,
];

fn select(base: i64, extent: i64) -> FlutterTextSelection {
    FlutterTextSelection::new(base, extent)
}

fn upstream(offset: i64) -> FlutterTextSelection {
    FlutterTextSelection {
        affinity: TextAffinity::Upstream,
        ..select(offset, offset)
    }
}

fn original_style() -> TextStyle {
    thread_local! {
        static REGISTERED: std::cell::OnceCell<bool> = const { std::cell::OnceCell::new() };
    }
    const FAMILY: &str = "Pinned FlutterTest for horizontal arrows";
    let style = TextStyle::new().font_size(10.);
    if REGISTERED.with(|registered| {
        *registered.get_or_init(|| {
            let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
                return false;
            };
            incular_text::register_application_font_as(FAMILY, std::fs::read(path).unwrap());
            true
        })
    }) {
        style.font_family(FAMILY)
    } else {
        style
    }
}

fn mount(
    platform: TextShortcutPlatform,
    initial: FlutterTextSelection,
) -> (Runtime, TextEditingController) {
    mount_with_selection_policy(platform, initial, true)
}

fn mount_with_selection_policy(
    platform: TextShortcutPlatform,
    initial: FlutterTextSelection,
    interactive: bool,
) -> (Runtime, TextEditingController) {
    let controller = TextEditingController::with_text(TEXT);
    assert!(controller.set_flutter_selection_utf16(initial));
    let editor = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .style(original_style())
        .cursor_width(0.)
        .multiline(true)
        .enable_interactive_selection(interactive)
        .autofocus(true);
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.set_text_shortcut_platform(platform);
    render(&mut runtime);
    assert!(runtime.focused_element().is_some(), "{platform:?}");
    (runtime, controller)
}

fn render(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(201., 200.)))
        .unwrap();
}

fn arrow(runtime: &mut Runtime, right: bool, modifiers: Modifiers) {
    let (key, code) = if right {
        (NamedKey::ArrowRight, Code::ArrowRight)
    } else {
        (NamedKey::ArrowLeft, Code::ArrowLeft)
    };
    let mut down = KeyboardEvent::key_down(KeyboardKey::Named(key), code);
    let mut up = KeyboardEvent::key_up(KeyboardKey::Named(key), code);
    down.modifiers = modifiers;
    up.modifiers = modifiers;
    for event in [down, up] {
        let _ = runtime.handle_input(InputEvent::Key(event));
    }
    render(runtime);
}

fn check(
    platforms: &[TextShortcutPlatform],
    steps: &[(FlutterTextSelection, bool, Modifiers, FlutterTextSelection)],
) {
    for &platform in platforms {
        let (mut runtime, controller) = mount(platform, steps[0].0);
        let focus = runtime.focused_element();
        for &(initial, right, mods, expected) in steps {
            assert!(controller.set_flutter_selection_utf16(initial));
            render(&mut runtime);
            arrow(&mut runtime, right, mods);
            assert_eq!(runtime.focused_element(), focus);
            assert_eq!(controller.text(), TEXT);
            assert_eq!(
                controller.flutter_selection(),
                expected,
                "{platform:?}: {initial:?}, right={right}, {mods:?}"
            );
        }
    }
}

#[test]
fn every_modifier_combination_respects_the_document_edges() {
    for &platform in ALL {
        for (edge, right) in [(0, false), (72, true)] {
            let (mut runtime, controller) = mount(platform, select(edge, edge));
            let focus = runtime.focused_element();
            for mask in 0..16 {
                let mods = [
                    Modifiers::SHIFT,
                    Modifiers::CONTROL,
                    Modifiers::ALT,
                    Modifiers::META,
                ]
                .into_iter()
                .enumerate()
                .filter_map(|(bit, modifier)| (mask & (1 << bit) != 0).then_some(modifier))
                .fold(Modifiers::empty(), |all, next| all | next);
                arrow(&mut runtime, right, mods);
                let result = controller.flutter_selection();
                assert_eq!(
                    (result.base_offset, result.extent_offset),
                    (edge, edge),
                    "{platform:?}: {mods:?}"
                );
                if !right {
                    assert_eq!(result, select(0, 0), "{platform:?}: {mods:?}");
                }
                assert_eq!(runtime.focused_element(), focus);
                assert_eq!(controller.text(), TEXT);
            }
        }
    }
}

#[test]
fn unmodified_arrows_move_or_collapse_selection_in_both_directions() {
    let none = Modifiers::empty();
    check(
        ALL,
        &[
            (select(20, 20), false, none, select(19, 19)),
            (select(20, 20), true, none, select(21, 21)),
        ],
    );
    check(
        ALL,
        &[
            (select(20, 23), false, none, select(20, 20)),
            (select(23, 20), false, none, select(20, 20)),
            (select(20, 23), true, none, select(23, 23)),
            (select(23, 20), true, none, select(23, 23)),
        ],
    );
}

fn check_modified(platforms: &[TextShortcutPlatform], word: Modifiers, line: Modifiers) {
    check(
        platforms,
        &[
            (select(7, 7), false, word, select(4, 4)),
            (select(7, 7), true, word, select(10, 10)),
            (select(24, 24), false, line, select(20, 20)),
            (select(24, 24), true, line, upstream(35)),
        ],
    );
    check(
        platforms,
        &[
            (select(24, 43), false, word, select(39, 39)),
            (select(43, 24), false, word, select(20, 20)),
            (select(24, 43), true, word, select(46, 46)),
            (select(43, 24), true, word, select(28, 28)),
        ],
    );
    check(
        platforms,
        &[
            (select(24, 43), false, line, select(36, 36)),
            (select(43, 24), false, line, select(20, 20)),
            (select(24, 43), true, line, upstream(54)),
            (select(43, 24), true, line, upstream(35)),
        ],
    );
}

#[test]
fn non_apple_word_and_line_arrows_move_from_the_active_endpoint() {
    check_modified(NON_APPLE, Modifiers::CONTROL, Modifiers::ALT);
}

#[test]
fn macos_alt_and_meta_arrows_respect_the_same_word_and_visual_line_edges() {
    check_modified(
        &[TextShortcutPlatform::MacOs],
        Modifiers::ALT,
        Modifiers::META,
    );
}

#[test]
fn disabled_selection_keeps_shift_arrow_navigation_but_never_extends_the_range() {
    for &platform in ALL {
        for (initial, expected_left, expected_right) in [
            (select(5, 5), select(4, 4), select(6, 6)),
            (select(7, 4), select(4, 4), select(7, 7)),
        ] {
            let (mut runtime, controller) = mount_with_selection_policy(platform, initial, false);
            let focus = runtime.focused_element();
            for (right, expected) in [(false, expected_left), (true, expected_right)] {
                assert!(controller.set_flutter_selection_utf16(initial));
                render(&mut runtime);
                arrow(&mut runtime, right, Modifiers::SHIFT);
                assert_eq!(runtime.focused_element(), focus);
                assert_eq!(controller.text(), TEXT);
                assert_eq!(
                    controller.flutter_selection(),
                    expected,
                    "{platform:?} {right}"
                );
            }
        }
    }
}

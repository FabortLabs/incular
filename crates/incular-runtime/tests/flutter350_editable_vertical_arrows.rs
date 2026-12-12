use incular_config::{Constraints, TextDirection};
use incular_core::{Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{
    FlutterTextSelection, TextAffinity, TextAlign, TextEditingController, TextStyle,
};
use incular_widgets::{EditableText, FocusNode};

const TEXT: &str = "Now is the time for\nall good people\nto come to the aid\nof their country.";
const UNEVEN: &str = "aa\na\naa\naaa\naaaa";
const ALL: &[TextShortcutPlatform] = &[
    TextShortcutPlatform::Android, // Fuchsia uses the same shortcut map.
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

fn collapsed(offset: i64) -> FlutterTextSelection {
    FlutterTextSelection::new(offset, offset)
}

fn upstream(offset: i64) -> FlutterTextSelection {
    FlutterTextSelection {
        affinity: TextAffinity::Upstream,
        ..collapsed(offset)
    }
}

fn style(size: f32) -> TextStyle {
    thread_local! {
        static FONT_REGISTERED: std::cell::OnceCell<bool> = const { std::cell::OnceCell::new() };
    }
    const FAMILY: &str = "Pinned FlutterTest for vertical arrows";
    let style = TextStyle::new().font_size(size);
    if FONT_REGISTERED.with(|registered| {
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

fn editor(
    controller: &TextEditingController,
    focus: &FocusNode,
    align: TextAlign,
    max_lines: Option<usize>,
    style: TextStyle,
) -> EditableText {
    EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .text_align(align)
        .style(style)
        .cursor_width(0.)
        .multiline(max_lines != Some(1))
        .max_lines(max_lines)
        .autofocus(true)
}

fn mount(
    platform: TextShortcutPlatform,
    content: &str,
    initial: i64,
    align: TextAlign,
    max_lines: Option<usize>,
    style: TextStyle,
) -> (Runtime, TextEditingController, FocusNode) {
    let controller = TextEditingController::with_text(content);
    assert!(controller.set_flutter_selection_utf16(collapsed(initial)));
    let focus = FocusNode::new();
    let mut runtime =
        Runtime::new(editor(&controller, &focus, align, max_lines, style).into()).unwrap();
    runtime.set_text_shortcut_platform(platform);
    frame(&mut runtime);
    assert!(focus.has_primary_focus(), "{platform:?}");
    (runtime, controller, focus)
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(201., 200.)))
        .unwrap();
}

#[derive(Clone, Copy, Debug)]
enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
}

fn press(runtime: &mut Runtime, key: Key, modifiers: Modifiers) {
    let (logical, physical) = match key {
        Key::Up => (NamedKey::ArrowUp, Code::ArrowUp),
        Key::Down => (NamedKey::ArrowDown, Code::ArrowDown),
        Key::PageUp => (NamedKey::PageUp, Code::PageUp),
        Key::PageDown => (NamedKey::PageDown, Code::PageDown),
    };
    let mut down = KeyboardEvent::key_down(KeyboardKey::Named(logical), physical);
    let mut up = KeyboardEvent::key_up(KeyboardKey::Named(logical), physical);
    down.modifiers = modifiers;
    up.modifiers = modifiers;
    for event in [down, up] {
        let _ = runtime.handle_input(InputEvent::Key(event));
    }
    frame(runtime);
}

fn run(
    runtime: &mut Runtime,
    controller: &TextEditingController,
    focus: &FocusNode,
    platform: TextShortcutPlatform,
    steps: &[(Key, FlutterTextSelection)],
) {
    let original = controller.text();
    for &(key, selection) in steps {
        press(runtime, key, Modifiers::empty());
        assert!(focus.has_primary_focus());
        assert_eq!(controller.text(), original);
        assert_eq!(
            controller.flutter_selection(),
            selection,
            "{platform:?} {key:?}"
        );
    }
}

#[test]
fn all_vertical_and_page_modifier_combinations_preserve_document_edges() {
    for &platform in ALL {
        for (initial, keys) in [
            (0, [Key::Up, Key::PageUp]),
            (72, [Key::Down, Key::PageDown]),
        ] {
            let (mut runtime, controller, focus) =
                mount(platform, TEXT, initial, TextAlign::Left, None, style(10.));
            for key in keys {
                for mask in 0..16 {
                    let modifiers = [
                        Modifiers::SHIFT,
                        Modifiers::CONTROL,
                        Modifiers::ALT,
                        Modifiers::META,
                    ]
                    .into_iter()
                    .enumerate()
                    .filter_map(|(bit, modifier)| (mask & (1 << bit) != 0).then_some(modifier))
                    .fold(Modifiers::empty(), |all, next| all | next);
                    press(&mut runtime, key, modifiers);
                    assert!(focus.has_primary_focus());
                    assert_eq!(controller.text(), TEXT);
                    let actual = controller.flutter_selection();
                    assert_eq!(
                        (actual.base_offset, actual.extent_offset),
                        (initial, initial),
                        "{platform:?} {key:?} {modifiers:?}"
                    );
                    if initial == 0 {
                        assert_eq!(actual, collapsed(0), "{platform:?} {key:?} {modifiers:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn moving_over_short_lines_preserves_the_desired_horizontal_coordinate() {
    use Key::{Down, Up};
    for &platform in ALL {
        let (mut rt, ctl, focus) = mount(platform, UNEVEN, 2, TextAlign::Left, None, style(10.));
        run(
            &mut rt,
            &ctl,
            &focus,
            platform,
            &[
                (Down, upstream(4)),
                (Down, upstream(7)),
                (Down, collapsed(10)),
                (Down, collapsed(14)),
                (Down, collapsed(16)),
                (Up, collapsed(10)),
                (Up, upstream(7)),
                (Up, upstream(4)),
                (Up, upstream(2)),
                (Up, collapsed(0)),
                (Down, upstream(4)),
            ],
        );
    }
}

#[test]
fn aligned_single_line_moves_to_the_document_edges() {
    for &platform in ALL {
        for align in [TextAlign::Center, TextAlign::Right, TextAlign::End] {
            let (mut rt, ctl, focus) = mount(platform, "aaaa", 2, align, Some(1), style(10.));
            run(
                &mut rt,
                &ctl,
                &focus,
                platform,
                &[(Key::Down, collapsed(4)), (Key::Up, collapsed(0))],
            );
        }
    }
}

#[test]
fn page_and_arrow_movement_share_the_horizontal_coordinate() {
    let text = format!("aa\na\naa\naaa\n{}aaaa", "aaa\n".repeat(50));
    for &platform in NON_APPLE {
        let (mut rt, ctl, focus) = mount(
            platform,
            &text,
            2,
            TextAlign::Left,
            None,
            style(10.).line_height_absolute(10.),
        );
        let node = rt.tree().render_id(rt.focused_element().unwrap()).unwrap();
        let layout = rt.tree().text_layout(node).unwrap();
        assert!((layout.lines[1].baseline - layout.lines[0].baseline - 10.).abs() < 0.0001);
        run(
            &mut rt,
            &ctl,
            &focus,
            platform,
            &[
                (Key::Down, upstream(4)),
                (Key::PageDown, collapsed(82)),
                (Key::Up, collapsed(78)),
                (Key::PageUp, upstream(2)),
            ],
        );
    }
}

#[test]
fn observable_layout_and_selection_changes_end_a_vertical_run() {
    for &platform in ALL {
        let (mut rt, ctl, focus) = mount(platform, UNEVEN, 2, TextAlign::Left, None, style(10.));
        run(&mut rt, &ctl, &focus, platform, &[(Key::Up, collapsed(0))]);
        let target = rt.focused_element().unwrap();
        rt.schedule_update(
            target,
            editor(&ctl, &focus, TextAlign::Right, None, style(10.)).into(),
        )
        .unwrap();
        frame(&mut rt);
        assert_eq!(rt.focused_element(), Some(target));
        run(
            &mut rt,
            &ctl,
            &focus,
            platform,
            &[(Key::Down, collapsed(3))],
        );

        let (mut rt, ctl, focus) = mount(platform, UNEVEN, 2, TextAlign::Left, None, style(10.));
        run(&mut rt, &ctl, &focus, platform, &[(Key::Up, collapsed(0))]);
        for external in [1, 0] {
            assert!(ctl.set_flutter_selection_utf16(collapsed(external)));
            frame(&mut rt);
        }
        run(
            &mut rt,
            &ctl,
            &focus,
            platform,
            &[(Key::Down, collapsed(3))],
        );
    }
}

#[test]
fn ninety_eight_line_moves_stay_on_the_same_utf16_column_at_fractional_height() {
    let text = format!("{}źdźbło", "źdźbło\n".repeat(49));
    let steps: Vec<_> = (1..=49)
        .map(|line| (Key::Down, collapsed(2 + 7 * line)))
        .chain((0..49).rev().map(|line| (Key::Up, collapsed(2 + 7 * line))))
        .collect();
    for &platform in ALL {
        let (mut rt, ctl, focus) = mount(
            platform,
            &text,
            2,
            TextAlign::Left,
            None,
            style(13.).height(Some(1.17)),
        );
        run(&mut rt, &ctl, &focus, platform, &steps);
    }
}

#[test]
fn editing_to_a_larger_caret_then_moving_down_cannot_create_an_invalid_selection() {
    use incular_text::{TextEditingValue, TextSelection};
    for &platform in ALL {
        let (mut rt, ctl, focus) = mount(platform, "A", 1, TextAlign::Left, None, style(10.));
        ctl.set_value(TextEditingValue::new("AA").with_selection(TextSelection::collapsed(2)));
        // Match Flutter: press before installing new frame geometry.
        press(&mut rt, Key::Down, Modifiers::empty());
        assert!(focus.has_primary_focus());
        assert_eq!(ctl.text(), "AA");
        assert_eq!(ctl.flutter_selection(), collapsed(2), "{platform:?}");
    }
}

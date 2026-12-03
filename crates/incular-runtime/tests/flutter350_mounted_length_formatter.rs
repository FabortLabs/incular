use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::Size;
use incular_platform::TextInputClientId;
use incular_runtime::Runtime;
use incular_text::TextEditingController;
use incular_widgets::{
    EditableText, LengthLimitingTextInputFormatter as Limit, MaxLengthEnforcement as Mode,
};
use serde_json::json;

const PLATFORMS: [TargetPlatform; 6] = [
    TargetPlatform::Android,
    TargetPlatform::Fuchsia,
    TargetPlatform::Ios,
    TargetPlatform::Linux,
    TargetPlatform::MacOs,
    TargetPlatform::Windows,
];

struct Editor {
    runtime: Runtime,
    controller: TextEditingController,
    client: TextInputClientId,
}

impl Editor {
    fn mount(platform: TargetPlatform, enforcement: Mode) -> Self {
        Self::mount_formatter(platform, Limit::with_enforcement(5, enforcement))
    }
    fn mount_formatter(
        platform: TargetPlatform,
        formatter: impl incular_widgets::TextInputFormatter + 'static,
    ) -> Self {
        let controller = TextEditingController::new();
        let mut runtime = Runtime::new(
            EditableText::new(controller.clone())
                .autofocus(true)
                .text_direction(TextDirection::Ltr)
                .input_formatter(formatter)
                .into(),
        )
        .unwrap();
        runtime.set_text_target_platform(platform);
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let client = runtime.flutter_text_input_configuration().unwrap().0;
        Self {
            runtime,
            controller,
            client,
        }
    }
    fn same_platform(platform: TargetPlatform) -> Self {
        Self::mount(platform, Limit::default_enforcement(platform, false))
    }
    fn update(&mut self, text: &str, composing: Option<(i32, i32)>) {
        let (start, end) = composing.unwrap_or((-1, -1));
        // Real attached editing packets keep a caret within composition.
        // The original direct, unfocused Flutter tests leave it unset.
        let caret = composing.map_or(text.encode_utf16().count() as i32, |(_, end)| end);
        let command = json!({
            "method":"TextInputClient.updateEditingState",
            "args":[self.client.get(), {
                "text":text, "selectionBase":caret, "selectionExtent":caret,
                "selectionAffinity":"TextAffinity.downstream", "selectionIsDirectional":false,
                "composingBase":start, "composingExtent":end
            }],
        })
        .to_string();
        assert_eq!(
            self.runtime
                .handle_flutter_text_input_editing_call(command.as_bytes())
                .unwrap(),
            Some(true)
        );
    }
    fn assert_value(&self, text: &str, composing: Option<(usize, usize)>) {
        let value = self.controller.value();
        assert_eq!(value.text, text);
        let units = |byte| value.text[..byte].encode_utf16().count();
        assert_eq!(
            value
                .composing
                .map(|range| (units(range.start), units(range.end))),
            composing,
            "{text}"
        );
    }
}

#[test]
fn deferred_length_limit_allows_a_live_composition_and_truncates_when_it_commits() {
    let mut e = Editor::mount(TargetPlatform::Linux, Mode::TruncateAfterCompositionEnds);
    e.update("abcde", None);
    e.assert_value("abcde", None);
    e.update("abcde", Some((2, 4)));
    e.assert_value("abcde", Some((2, 4)));
    e.update("abcdef", Some((2, 5)));
    e.assert_value("abcdef", Some((2, 5)));
    e.update("abcdef", None);
    e.assert_value("abcde", None);
}

#[test]
fn deferred_limit_does_not_start_an_over_limit_composition_on_a_full_editor() {
    let mut e = Editor::mount(TargetPlatform::Linux, Mode::TruncateAfterCompositionEnds);
    e.controller.set_text("abcde");
    e.update("abcde", Some((2, 4)));
    e.assert_value("abcde", Some((2, 4)));
    e.controller.set_text("abcde");
    e.assert_value("abcde", None);
    e.update("abcdef", Some((5, 6)));
    e.assert_value("abcde", None);
}

#[test]
fn immediate_limit_truncates_composing_text_and_preserves_only_the_in_bounds_range() {
    let mut e = Editor::mount(TargetPlatform::Android, Mode::Enforced);
    e.update("abcde", None);
    e.assert_value("abcde", None);
    e.update("abcde", Some((3, 5)));
    e.assert_value("abcde", Some((3, 5)));
    e.update("abcdef", Some((3, 6)));
    e.assert_value("abcde", Some((3, 5)));
    e.update("abcde", None);
    e.assert_value("abcde", None);
    e.update("你好啊朋友", None);
    e.assert_value("你好啊朋友", None);
    e.update("你好啊朋友们", Some((3, 6)));
    e.assert_value("你好啊朋友", None);
}

#[test]
fn every_platform_uses_its_default_length_policy_for_a_live_cjk_composition() {
    for platform in PLATFORMS {
        let mut e = Editor::same_platform(platform);
        e.update("你好啊朋友", None);
        e.assert_value("你好啊朋友", None);
        e.update("你好啊朋友", Some((3, 5)));
        e.assert_value("你好啊朋友", Some((3, 5)));
        e.update("你好啊朋友们", Some((3, 6)));
        if matches!(platform, TargetPlatform::Android | TargetPlatform::Windows) {
            e.assert_value("你好啊朋友", Some((3, 5)));
        } else {
            e.assert_value("你好啊朋友们", Some((3, 6)));
        }
        e.update("你好啊朋友", None);
        e.assert_value("你好啊朋友", None);
        e.update("你好啊朋友们", Some((3, 6)));
        e.assert_value("你好啊朋友", None);
    }
}

#[test]
fn a_composing_range_outside_the_truncated_committed_value_is_removed() {
    let mut e = Editor::mount(TargetPlatform::Android, Mode::Enforced);
    e.update("abc", None);
    e.assert_value("abc", None);
    e.update("abcde", Some((3, 5)));
    e.assert_value("abcde", Some((3, 5)));
    e.update("abc", None);
    e.assert_value("abc", None);
    e.update("abcdefgh", Some((5, 7)));
    e.assert_value("abcde", None);
}

#[test]
fn overflowed_composition_is_retained_only_on_platforms_with_a_deferred_default() {
    for platform in PLATFORMS {
        let mut e = Editor::same_platform(platform);
        e.update("abc", None);
        e.assert_value("abc", None);
        e.update("abcde", Some((3, 5)));
        e.assert_value("abcde", Some((3, 5)));
        e.update("abc", None);
        e.assert_value("abc", None);
        e.update("abcdefgh", Some((5, 7)));
        if matches!(platform, TargetPlatform::Android | TargetPlatform::Windows) {
            e.assert_value("abcde", None);
        } else {
            e.assert_value("abcdefgh", Some((5, 7)));
        }
    }
}

#[test]
fn an_emoji_family_uses_one_position_and_out_of_range_composition_is_discarded() {
    let mut e = Editor::same_platform(TargetPlatform::Android);
    let input = "👨‍👩‍👦0123456";
    let limited = "👨‍👩‍👦0123";
    e.update(input, None);
    e.assert_value(limited, None);
    e.update(input, Some((10, 10)));
    e.assert_value(limited, None);
    e.update(input, Some((10, 11)));
    e.assert_value(limited, None);
}

#[test]
fn typing_in_the_middle_preserves_the_platform_specific_composition_and_suffix() {
    for platform in PLATFORMS {
        let mut e = Editor::same_platform(platform);
        e.update("abc", None);
        e.assert_value("abc", None);
        e.update("abDEc", Some((3, 4)));
        e.assert_value("abDEc", Some((3, 4)));
        e.update("abDEFc", Some((3, 5)));
        if matches!(platform, TargetPlatform::Android | TargetPlatform::Windows) {
            e.assert_value("abDEc", Some((3, 4)));
        } else {
            e.assert_value("abDEFc", Some((3, 5)));
        }
        e.update("abDEc", None);
        e.assert_value("abDEc", None);
        e.update("abDEFc", Some((4, 5)));
        e.assert_value("abDEc", None);
    }
}

#[test]
fn two_mounted_fields_reuse_one_constant_formatter_but_not_editing_state() {
    static SHARED: Limit = Limit::with_enforcement(2, Mode::Enforced);
    const FIRST: &Limit = &SHARED;
    const SECOND: &Limit = &SHARED;
    assert!(std::ptr::eq(FIRST, SECOND));

    let mut left = Editor::mount_formatter(TargetPlatform::Android, FIRST);
    let mut right = Editor::mount_formatter(TargetPlatform::Android, SECOND);
    left.update("a😀b", None);
    right.update("你好啊", None);
    left.assert_value("a😀", None);
    right.assert_value("你好", None);
    assert_eq!(left.controller.value().selection.extent, "a😀".len());
    assert_eq!(right.controller.value().selection.extent, "你好".len());

    left.controller.set_text("not a user edit");
    left.assert_value("not a user edit", None);
    right.assert_value("你好", None);
}

#[test]
fn separately_constructed_constants_format_equally_without_dart_object_interning() {
    use incular_text::TextEditingValue;
    use incular_widgets::TextInputFormatter;

    struct ConstFormatter(Limit);
    impl ConstFormatter {
        const fn new() -> Self {
            Self(Limit::with_enforcement(2, Mode::Enforced))
        }
    }
    impl TextInputFormatter for ConstFormatter {
        fn format_edit_update(
            &self,
            old: &TextEditingValue,
            new: &TextEditingValue,
        ) -> TextEditingValue {
            self.0.format_edit_update(old, new)
        }
    }

    const FIRST: ConstFormatter = ConstFormatter::new();
    const SECOND: ConstFormatter = ConstFormatter::new();
    let stored = [FIRST, SECOND];
    // Rust stores the two const values in separate inline array slots.
    // The Dart equivalent stores two references to one canonical object.
    assert!(!std::ptr::eq(&stored[0], &stored[1]));
    let [first, second] = stored;
    let mut left = Editor::mount_formatter(TargetPlatform::Android, first);
    let mut right = Editor::mount_formatter(TargetPlatform::Android, second);
    left.update("a😀b", None);
    right.update("a😀b", None);
    left.assert_value("a😀", None);
    right.assert_value("a😀", None);

    left.update("你好啊", None);
    left.assert_value("a😀", None);
    left.update("", None);
    left.update("你好啊", None);
    left.assert_value("你好", None);
    right.assert_value("a😀", None);
    assert_eq!(left.controller.value().selection.extent, "你好".len());
    assert_eq!(right.controller.value().selection.extent, "a😀".len());
}

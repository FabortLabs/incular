//! Raw autocomplete opens from actual focus and keeps options out of Tab traversal.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Alignment, Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PRIMARY_POINTER_BUTTON,
    PointerDeviceKind, PointerPhase, Size,
};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextEditingValue, TextSelection};
use incular_widgets::{
    Align, Column, EditableText, ExcludeFocus, Expanded, Focus, FocusNode, GestureDetector,
    ListView, RawAutocomplete, Row, SizedBox, Text, Widget, WidgetsApp,
};

type SharedCallback = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

const ANIMALS: &[&str] = &[
    "aardvark",
    "bobcat",
    "chameleon",
    "dingo",
    "elephant",
    "flamingo",
    "goose",
    "hippopotamus",
    "iguana",
    "jaguar",
    "koala",
    "lemur",
    "mouse",
    "northern white rhinoceros",
];

type Binding = Rc<RefCell<Option<(TextEditingController, FocusNode)>>>;
type Shown = Rc<RefCell<Vec<&'static str>>>;

fn raw(
    options: &'static [&'static str],
    no_empty_query: bool,
    focusable_options: bool,
    binding: Binding,
    shown: Shown,
) -> RawAutocomplete<&'static str> {
    RawAutocomplete::new(options.iter().copied(), |option| (*option).to_owned())
        .options_builder(move |value| {
            if no_empty_query && value.text.is_empty() {
                return Vec::new();
            }
            let query = value.text.to_lowercase();
            options
                .iter()
                .copied()
                .filter(|option| option.contains(&query))
                .collect()
        })
        .field_view_builder(move |_, controller, focus, submitted| {
            binding.replace(Some((controller.clone(), focus.clone())));
            Widget::from(
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .size(Size::new(800., 30.))
                    .on_submit(move |_| submitted()),
            )
            .with_key("autocomplete field")
        })
        .options_view_builder(move |_, select, values| {
            let values = values.to_vec();
            shown.replace(values.clone());
            Widget::from(
                ListView::builder(values.len(), move |index| {
                    let value = values[index];
                    let select = select.clone();
                    let text = Widget::from(Text::new(value)).with_key(value);
                    let content = if focusable_options {
                        Widget::from(Focus::new(text))
                    } else {
                        text
                    };
                    GestureDetector::new(content).on_tap(move || select(value))
                })
                .shrink_wrap(focusable_options),
            )
            .with_key("options")
        })
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn app(widget: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(WidgetsApp::new(widget).into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Android);
    frame(&mut runtime);
    runtime
}

fn shown(runtime: &Runtime, key: &str) -> bool {
    runtime.tree().element_with_key(&key.into()).is_some()
}

fn tap(runtime: &mut Runtime, key: &str) {
    let tree = runtime.tree();
    let element = tree
        .element_with_key(&key.into())
        .unwrap_or_else(|| panic!("missing {key}"));
    let rect = tree.element_bounds(element).unwrap();
    let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 3,
            kind: PointerDeviceKind::Mouse,
            buttons: if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: Some(PRIMARY_POINTER_BUTTON),
            phase,
            position,
            sample: Default::default(),
        });
    }
}

#[test]
fn options_are_visible_on_the_first_frame_after_tapping_the_field() {
    let binding = Binding::default();
    let scene = raw(ANIMALS, false, false, binding.clone(), Default::default());
    let mut runtime = app(Align::new(Alignment::TOP_CENTER, scene));
    assert_eq!(
        binding.borrow().as_ref().unwrap().0.selection_if_set(),
        None,
        "an unseeded, unfocused field keeps its default unset selection"
    );
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));
    assert!(!shown(&runtime, "aardvark"));
    tap(&mut runtime, "autocomplete field");
    frame(&mut runtime);
    assert!(shown(&runtime, "autocomplete field"));
    assert!(shown(&runtime, "options"));
    assert!(shown(&runtime, "aardvark"));
}

#[test]
fn an_empty_query_result_stays_closed_until_a_real_match() {
    let binding = Binding::default();
    let visible = Shown::default();
    let scene = raw(ANIMALS, true, false, binding.clone(), visible.clone());
    let mut runtime = app(scene);
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));
    let (controller, focus) = binding.borrow().clone().unwrap();
    focus.request_focus();
    controller.set_value(TextEditingValue::new("").with_selection(TextSelection::collapsed(0)));
    frame(&mut runtime);
    assert!(focus.has_focus());
    assert!(!shown(&runtime, "options"));
    controller.set_value(TextEditingValue::new("ele").with_selection(TextSelection::collapsed(3)));
    frame(&mut runtime);
    assert!(shown(&runtime, "autocomplete field"));
    assert!(shown(&runtime, "options"));
    assert_eq!(*visible.borrow(), ["chameleon", "elephant"]);
}

#[test]
fn replacing_a_keyed_autocomplete_with_no_displayed_overlay_keeps_the_editor_usable() {
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let revision = Rc::new(Cell::new(0));
    let scene = Widget::stateful_builder(revision.clone(), {
        let (controller, focus, revision) = (controller.clone(), focus.clone(), revision.clone());
        move |_| {
            let key = if revision.get() == 0 {
                "initial"
            } else {
                "new-key"
            };
            Widget::from(
                raw(&[], false, false, Default::default(), Default::default())
                    .text_editing_controller(controller.clone())
                    .focus_node(focus.clone()),
            )
            .with_key(key)
        }
    });
    let mut runtime = app(scene);
    assert!(shown(&runtime, "initial"));
    assert!(!shown(&runtime, "options"));
    revision.set(1);
    frame(&mut runtime);
    assert!(!shown(&runtime, "initial"));
    assert!(shown(&runtime, "new-key"));
    tap(&mut runtime, "autocomplete field");
    let _ = runtime.handle_input(InputEvent::Text("trigger".to_owned()));
    frame(&mut runtime);
    assert_eq!(controller.text(), "trigger");
    assert!(!shown(&runtime, "options"));
}

#[test]
fn the_same_option_can_be_tapped_again_after_clear_and_refocus() {
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let picked = Rc::new(RefCell::new(Vec::new()));
    let list = raw(
        &["test", "abc", "dexter"],
        false,
        false,
        Default::default(),
        Default::default(),
    )
    .text_editing_controller(controller.clone())
    .focus_node(focus.clone())
    .on_selected({
        let picked = picked.clone();
        move |option| picked.borrow_mut().push(*option)
    });
    let clear = GestureDetector::new(
        SizedBox::new()
            .width(80.)
            .height(30.)
            .child(Text::new("Clear")),
    )
    .on_tap({
        let controller = controller.clone();
        move || controller.set_text("")
    });
    let mut runtime = app(Align::new(
        Alignment::TOP_LEFT,
        Row::new([
            Expanded::new(list).into(),
            Widget::from(clear).with_key("clear"),
        ]),
    ));
    tap(&mut runtime, "autocomplete field");
    frame(&mut runtime);
    assert!(shown(&runtime, "test"));
    tap(&mut runtime, "test");
    frame(&mut runtime);
    assert_eq!(controller.text(), "test");

    tap(&mut runtime, "clear");
    focus.unfocus();
    frame(&mut runtime);
    assert_eq!(controller.text(), "");
    assert!(!shown(&runtime, "options"));

    tap(&mut runtime, "autocomplete field");
    frame(&mut runtime);
    assert!(shown(&runtime, "test"));
    tap(&mut runtime, "test");
    frame(&mut runtime);
    assert_eq!(controller.text(), "test");
    assert_eq!(*picked.borrow(), ["test", "test"]);
}

#[test]
fn tab_skips_focusable_popup_children_and_the_excluded_field() {
    let target = FocusNode::new();
    let scene = Column::new([
        Widget::from(raw(
            ANIMALS,
            false,
            true,
            Default::default(),
            Default::default(),
        )),
        ExcludeFocus::new(EditableText::new(TextEditingController::new())).into(),
        EditableText::new(TextEditingController::new())
            .focus_node(target.clone())
            .into(),
    ]);
    let mut runtime = app(scene);
    tap(&mut runtime, "autocomplete field");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    assert!(!target.has_focus());
    let tab = KeyboardKey::Named(NamedKey::Tab);
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_down(tab.clone(), Code::Tab));
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(tab, Code::Tab));
    frame(&mut runtime);
    assert!(target.has_focus());
    assert!(!shown(&runtime, "options"));
}

#[test]
fn the_internal_controller_starts_at_initial_value_and_filters_on_focus() {
    let binding = Binding::default();
    let captured = Rc::new(RefCell::new(
        None::<(
            Vec<&'static str>,
            incular_widgets::AutocompleteOnSelected<&'static str>,
        )>,
    ));
    let scene = raw(ANIMALS, false, false, binding.clone(), Default::default())
        .initial_value(TextEditingValue::new("lem"))
        .options_view_builder({
            let captured = captured.clone();
            move |_, select, values| {
                captured.replace(Some((values.to_vec(), select)));
                Widget::from(SizedBox::expand()).with_key("options")
            }
        });
    let mut runtime = app(scene);
    let (controller, focus) = binding.borrow().clone().unwrap();
    assert_eq!(controller.text(), "lem");
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));

    focus.request_focus();
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    let (values, select) = captured.borrow().clone().unwrap();
    assert_eq!(values, ["lemur"]);
    select(values[0]);
    frame(&mut runtime);
    assert_eq!(controller.text(), "lemur");
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));
}

#[test]
fn initial_value_and_an_external_controller_are_mutually_exclusive() {
    let error = std::panic::catch_unwind(|| {
        let _invalid = raw(
            ANIMALS,
            false,
            false,
            Default::default(),
            Default::default(),
        )
        .focus_node(FocusNode::new())
        .initial_value(TextEditingValue::new("lemur"))
        .text_editing_controller(TextEditingController::new());
    });
    assert!(error.is_err());

    let reversed = std::panic::catch_unwind(|| {
        let _invalid = raw(
            ANIMALS,
            false,
            false,
            Default::default(),
            Default::default(),
        )
        .text_editing_controller(TextEditingController::new())
        .initial_value(TextEditingValue::new("lemur"));
    });
    assert!(
        reversed.is_err(),
        "Rust setter order cannot bypass validation"
    );
}

#[test]
fn changing_the_initial_descriptor_does_not_replace_a_retained_live_value() {
    let binding = Binding::default();
    let revision = Rc::new(Cell::new(0));
    let body = Widget::stateful_builder(revision.clone(), {
        let binding = binding.clone();
        let revision = revision.clone();
        move |_| {
            let seed = if revision.get() == 0 { "lem" } else { "aard" };
            raw(ANIMALS, false, false, binding.clone(), Default::default())
                .initial_value(TextEditingValue::new(seed))
                .into()
        }
    });
    let mut runtime = app(body);
    let (controller, focus) = binding.borrow().clone().unwrap();
    assert_eq!(controller.text(), "lem");
    focus.request_focus();
    frame(&mut runtime);
    controller
        .set_value(TextEditingValue::new("chameleon").with_selection(TextSelection::new(2, 5)));
    frame(&mut runtime);
    revision.set(1);
    frame(&mut runtime);
    let (retained, _) = binding.borrow().clone().unwrap();
    assert_eq!(retained.text(), "chameleon");
    assert_eq!(retained.selection(), TextSelection::new(2, 5));
    assert!(focus.has_focus());
}

fn send_mounted_key(runtime: &mut Runtime, named: NamedKey, code: Code) {
    let _ =
        runtime.dispatch_keyboard_event(KeyboardEvent::key_down(KeyboardKey::Named(named), code));
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(KeyboardKey::Named(named), code));
    frame(runtime);
}

fn set_query(controller: &TextEditingController, text: &str) {
    controller.set_value(
        TextEditingValue::new(text).with_selection(TextSelection::collapsed(text.len())),
    );
}

#[test]
fn submitting_the_focused_field_selects_the_first_match_and_closes_the_popup() {
    let binding = Binding::default();
    let seen = Shown::default();
    let submit = Rc::new(RefCell::new(None));
    let mut runtime = app(raw(ANIMALS, false, false, binding.clone(), seen.clone())
        .field_view_builder({
            let submit = submit.clone();
            let binding = binding.clone();
            move |_, controller, focus, on_field_submitted| {
                binding.replace(Some((controller.clone(), focus.clone())));
                submit.replace(Some(on_field_submitted));
                Widget::from(
                    EditableText::new(controller.clone())
                        .focus_node(focus.clone())
                        .text_direction(TextDirection::Ltr)
                        .size(Size::new(800., 30.)),
                )
                .with_key("autocomplete field")
            }
        }));
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));
    let (controller, focus) = binding.borrow().clone().unwrap();
    focus.request_focus();
    set_query(&controller, "ele");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    assert_eq!(*seen.borrow(), ["chameleon", "elephant"]);
    let on_field_submitted = submit.borrow().clone().unwrap();
    on_field_submitted();
    frame(&mut runtime);
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));
    assert_eq!(controller.text(), "chameleon");
    assert_eq!(
        controller.selection(),
        TextSelection::collapsed("chameleon".len())
    );
}

#[test]
fn arrows_refocus_and_text_edits_reopen_a_dismissed_popup_but_caret_changes_do_not() {
    let binding = Binding::default();
    let seen = Shown::default();
    let mut runtime = app(raw(ANIMALS, false, false, binding.clone(), seen.clone()));
    let (controller, focus) = binding.borrow().clone().unwrap();
    focus.request_focus();
    set_query(&controller, "ele");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    assert_eq!(*seen.borrow(), ["chameleon", "elephant"]);
    let escape = |runtime: &mut Runtime| {
        send_mounted_key(runtime, NamedKey::Escape, Code::Escape);
        assert!(shown(runtime, "autocomplete field"));
        assert!(!shown(runtime, "options"));
    };
    escape(&mut runtime);
    for (named, code) in [
        (NamedKey::ArrowDown, Code::ArrowDown),
        (NamedKey::ArrowUp, Code::ArrowUp),
    ] {
        send_mounted_key(&mut runtime, named, code);
        assert!(shown(&runtime, "options"));
        escape(&mut runtime);
    }
    focus.unfocus();
    frame(&mut runtime);
    assert!(!shown(&runtime, "options"));
    focus.request_focus();
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    escape(&mut runtime);
    set_query(&controller, "elep");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    assert_eq!(*seen.borrow(), ["elephant"]);
    escape(&mut runtime);
    controller.set_selection(TextSelection::collapsed(3));
    frame(&mut runtime);
    assert!(!shown(&runtime, "options"));
}

#[test]
fn escape_closes_options_first_and_only_then_reaches_the_ancestor_dismiss_action() {
    use incular_widgets::{ActionScope, Actions, DismissIntent};

    let binding = Binding::default();
    let fallback = Rc::new(Cell::new(0));
    let mut actions = Actions::<DismissIntent>::typed();
    actions.register(DismissIntent, {
        let fallback = fallback.clone();
        move || fallback.set(fallback.get() + 1)
    });
    let mut runtime = app(ActionScope::new(
        Rc::new(actions),
        raw(ANIMALS, false, false, binding.clone(), Default::default()),
    ));
    let (controller, focus) = binding.borrow().clone().unwrap();
    focus.request_focus();
    set_query(&controller, "ele");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));

    send_mounted_key(&mut runtime, NamedKey::Escape, Code::Escape);
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));
    assert_eq!(fallback.get(), 0);

    send_mounted_key(&mut runtime, NamedKey::Escape, Code::Escape);
    assert_eq!(fallback.get(), 1);
    assert!(focus.has_primary_focus());
}

#[test]
fn a_zero_area_autocomplete_keeps_its_initial_text_and_a_zero_size_editor() {
    let binding = Binding::default();
    let field = raw(&["Y"], false, false, binding.clone(), Default::default())
        .initial_value(TextEditingValue::new("X"));
    let runtime = app(Align::new(
        Alignment::CENTER,
        SizedBox::shrink().child(field),
    ));
    let editor = runtime
        .tree()
        .element_with_key(&"autocomplete field".into())
        .unwrap();
    assert_eq!(runtime.tree().element_layout_size(editor), Some(Size::ZERO));
    assert_eq!(binding.borrow().as_ref().unwrap().0.text(), "X");
    assert!(!shown(&runtime, "options"));
}

#[test]
fn refocusing_an_already_selected_value_reopens_the_popup_without_another_edit() {
    let binding = Binding::default();
    let mut runtime = app(raw(
        ANIMALS,
        false,
        false,
        binding.clone(),
        Default::default(),
    ));
    let (controller, focus) = binding.borrow().clone().unwrap();
    assert!(!shown(&runtime, "options"));
    focus.request_focus();
    set_query(&controller, "aardvark");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    tap(&mut runtime, "aardvark");
    frame(&mut runtime);
    assert!(!shown(&runtime, "options"));
    assert_eq!(controller.text(), "aardvark");
    focus.unfocus();
    frame(&mut runtime);
    assert!(!shown(&runtime, "options"));
    focus.request_focus();
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    assert_eq!(controller.text(), "aardvark");
}

const E_OPTIONS: &[&str] = &[
    "chameleon",
    "elephant",
    "goose",
    "lemur",
    "mouse",
    "northern white rhinoceros",
];

type Highlighted = Rc<RefCell<Option<(Vec<&'static str>, usize)>>>;
type SelectOption = Rc<RefCell<Option<incular_widgets::AutocompleteOnSelected<&'static str>>>>;

struct KeyboardOptions {
    runtime: Runtime,
    controller: TextEditingController,
    focus: FocusNode,
    highlighted: Highlighted,
    select: SelectOption,
    submit: SharedCallback,
}

impl KeyboardOptions {
    fn mount() -> Self {
        use incular_widgets::AutocompleteHighlightedOption;

        let binding = Binding::default();
        let highlighted = Highlighted::default();
        let select = SelectOption::default();
        let submit = Rc::new(RefCell::new(None));
        let widget = raw(ANIMALS, false, false, binding.clone(), Default::default())
            .field_view_builder({
                let binding = binding.clone();
                let submit = submit.clone();
                move |_, controller, focus, submitted| {
                    binding.replace(Some((controller.clone(), focus.clone())));
                    submit.replace(Some(submitted));
                    Widget::from(
                        EditableText::new(controller.clone())
                            .focus_node(focus.clone())
                            .text_direction(TextDirection::Ltr)
                            .size(Size::new(800., 30.)),
                    )
                    .with_key("autocomplete field")
                }
            })
            .options_view_builder({
                let highlighted = highlighted.clone();
                let select = select.clone();
                move |context, select_option, options| {
                    highlighted.replace(Some((
                        options.to_vec(),
                        AutocompleteHighlightedOption::of(context),
                    )));
                    select.replace(Some(select_option));
                    Widget::from(SizedBox::new().width(100.).height(40.)).with_key("options")
                }
            });
        let runtime = app(widget);
        let (controller, focus) = binding.take().unwrap();
        Self {
            runtime,
            controller,
            focus,
            highlighted,
            select,
            submit,
        }
    }

    fn query(&mut self, value: &str) {
        self.focus.request_focus();
        set_query(&self.controller, value);
        frame(&mut self.runtime);
        assert!(shown(&self.runtime, "autocomplete field"));
        assert!(shown(&self.runtime, "options"));
    }

    fn assert_options(&self, options: &[&str], index: usize) {
        let view = self.highlighted.borrow();
        let (actual, highlighted) = view.as_ref().unwrap();
        assert_eq!(actual, options);
        assert_eq!(*highlighted, index);
    }

    fn key(&mut self, named: NamedKey, code: Code, control: bool) {
        use incular_core::Modifiers;
        let mut down = KeyboardEvent::key_down(KeyboardKey::Named(named), code);
        let mut up = KeyboardEvent::key_up(KeyboardKey::Named(named), code);
        if control {
            down.modifiers = Modifiers::CONTROL;
            up.modifiers = Modifiers::CONTROL;
        }
        let _ = self.runtime.dispatch_keyboard_event(down);
        let _ = self.runtime.dispatch_keyboard_event(up);
        frame(&mut self.runtime);
    }
}

#[test]
fn autocomplete_arrows_clamp_highlight_and_submit_the_highlighted_option() {
    let mut fixture = KeyboardOptions::mount();
    fixture.query("ele");
    fixture.assert_options(&E_OPTIONS[..2], 0);
    fixture.key(NamedKey::ArrowDown, Code::ArrowDown, false);
    fixture.assert_options(&E_OPTIONS[..2], 1);
    let submit = fixture.submit.borrow().clone().unwrap();
    submit();
    frame(&mut fixture.runtime);
    assert!(!shown(&fixture.runtime, "options"));
    assert_eq!(fixture.controller.text(), "elephant");

    fixture.query("e");
    for _ in 0..2 {
        fixture.key(NamedKey::ArrowUp, Code::ArrowUp, false);
        fixture.assert_options(E_OPTIONS, 0);
    }
    for index in [1, 2, 3, 4, 5, 5] {
        fixture.key(NamedKey::ArrowDown, Code::ArrowDown, false);
        fixture.assert_options(E_OPTIONS, index);
    }
}

#[test]
fn autocomplete_control_arrows_jump_to_ends() {
    let mut fixture = KeyboardOptions::mount();
    fixture.query("e");
    fixture.assert_options(E_OPTIONS, 0);
    for (named, code, index) in [
        (NamedKey::ArrowDown, Code::ArrowDown, 5),
        (NamedKey::ArrowDown, Code::ArrowDown, 5),
        (NamedKey::ArrowUp, Code::ArrowUp, 0),
        (NamedKey::ArrowUp, Code::ArrowUp, 0),
    ] {
        fixture.key(named, code, true);
        fixture.assert_options(E_OPTIONS, index);
    }
}

#[test]
fn autocomplete_page_keys_move_by_four_and_saturate() {
    let mut fixture = KeyboardOptions::mount();
    fixture.query("e");
    fixture.assert_options(E_OPTIONS, 0);
    for index in [4, 5, 5] {
        fixture.key(NamedKey::PageDown, Code::PageDown, false);
        fixture.assert_options(E_OPTIONS, index);
    }
    for index in [1, 0, 0] {
        fixture.key(NamedKey::PageUp, Code::PageUp, false);
        fixture.assert_options(E_OPTIONS, index);
    }
}

#[test]
fn options_view_reads_the_highlight_as_it_changes_in_both_directions() {
    let mut fixture = KeyboardOptions::mount();
    fixture.query("e");
    fixture.assert_options(E_OPTIONS, 0);
    for index in [1, 2, 3, 4, 5] {
        fixture.key(NamedKey::ArrowDown, Code::ArrowDown, false);
        fixture.assert_options(E_OPTIONS, index);
    }
    for index in [4, 3, 2, 1, 0, 0] {
        fixture.key(NamedKey::ArrowUp, Code::ArrowUp, false);
        fixture.assert_options(E_OPTIONS, index);
    }
}

#[test]
fn selecting_from_the_mounted_options_view_closes_the_floating_menu() {
    let mut fixture = KeyboardOptions::mount();
    assert!(shown(&fixture.runtime, "autocomplete field"));
    assert!(!shown(&fixture.runtime, "options"));
    fixture.query("aardvark");
    let select = fixture.select.borrow().clone().unwrap();
    select("aardvark");
    frame(&mut fixture.runtime);
    assert!(shown(&fixture.runtime, "autocomplete field"));
    assert!(!shown(&fixture.runtime, "options"));
    assert_eq!(fixture.controller.text(), "aardvark");
}

struct SplitAutocomplete {
    runtime: Runtime,
    controller: TextEditingController,
    focus: FocusNode,
    submit: incular_widgets::AutocompleteSubmitController,
    select: SelectOption,
    seen: Shown,
}

impl SplitAutocomplete {
    fn mount() -> Self {
        use incular_widgets::AutocompleteSubmitController;

        let controller = TextEditingController::new();
        let focus = FocusNode::new();
        let submit = AutocompleteSubmitController::new();
        assert!(!submit.submit());
        let seen = Shown::default();
        let select = SelectOption::default();
        let split = RawAutocomplete::new(ANIMALS.iter().copied(), |option| (*option).to_owned())
            .split_field(controller.clone(), focus.clone(), submit.clone())
            .options_builder(|value| {
                let text = value.text.to_lowercase();
                ANIMALS
                    .iter()
                    .copied()
                    .filter(|option| option.contains(&text))
                    .collect()
            })
            .options_view_builder({
                let seen = seen.clone();
                let select = select.clone();
                move |_, selected, choices| {
                    seen.replace(choices.to_vec());
                    select.replace(Some(selected));
                    Widget::from(SizedBox::new().width(f32::INFINITY).height(48.))
                        .with_key("options")
                }
            });
        let external = EditableText::new(controller.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(800., 30.))
            .on_submit({
                let submit = submit.clone();
                move |_| {
                    assert!(
                        submit.submit(),
                        "the split field resolves a live submit target"
                    );
                }
            });
        let split = Widget::from(split).with_key("split anchor");
        let runtime = app(Column::new([
            Widget::from(external).with_key("external field"),
            Expanded::new(Align::new(Alignment::TOP_LEFT, split)).into(),
        ]));
        assert_eq!(runtime.tree().text_field_elements().count(), 1);
        assert!(shown(&runtime, "external field"));
        assert!(!shown(&runtime, "options"));
        let anchor = runtime
            .tree()
            .element_with_key(&"split anchor".into())
            .unwrap();
        assert_eq!(
            runtime.tree().element_layout_size(anchor),
            Some(Size::new(800., 0.))
        );
        Self {
            runtime,
            controller,
            focus,
            submit,
            select,
            seen,
        }
    }
}

#[test]
fn split_field_focus_and_text_updates_drive_the_separate_options_anchor() {
    let mut fixture = SplitAutocomplete::mount();
    fixture.focus.request_focus();
    frame(&mut fixture.runtime);
    assert!(shown(&fixture.runtime, "options"));
    assert_eq!(*fixture.seen.borrow(), ANIMALS);
    let popup = fixture
        .runtime
        .tree()
        .element_with_key(&"options".into())
        .unwrap();
    let bounds = fixture.runtime.tree().element_bounds(popup).unwrap();
    assert_eq!(bounds.size.width, 800.);
    assert_eq!(bounds.origin.y, 30.);

    set_query(&fixture.controller, "ele");
    frame(&mut fixture.runtime);
    assert_eq!(*fixture.seen.borrow(), ["chameleon", "elephant"]);
    let select = fixture.select.borrow().clone().unwrap();
    select("elephant");
    frame(&mut fixture.runtime);
    assert!(!shown(&fixture.runtime, "options"));
    assert!(shown(&fixture.runtime, "external field"));
    assert_eq!(fixture.controller.text(), "elephant");

    set_query(&fixture.controller, "e");
    frame(&mut fixture.runtime);
    assert!(shown(&fixture.runtime, "options"));
    assert_eq!(*fixture.seen.borrow(), E_OPTIONS);
}

#[test]
fn done_on_a_separate_editable_field_submits_the_live_autocomplete() {
    use incular_platform::{PlatformEvent, TextInputAction};

    let mut fixture = SplitAutocomplete::mount();
    fixture.focus.request_focus();
    set_query(&fixture.controller, "ele");
    frame(&mut fixture.runtime);
    assert_eq!(*fixture.seen.borrow(), ["chameleon", "elephant"]);
    assert!(shown(&fixture.runtime, "options"));
    let _ = fixture
        .runtime
        .handle_platform_event(PlatformEvent::TextInputAction(TextInputAction::Done));
    frame(&mut fixture.runtime);
    assert!(!shown(&fixture.runtime, "options"));
    assert!(shown(&fixture.runtime, "external field"));
    assert_eq!(fixture.controller.text(), "chameleon");

    let root = fixture.runtime.tree().root().unwrap();
    fixture
        .runtime
        .schedule_update(root, WidgetsApp::new(SizedBox::shrink()).into())
        .unwrap();
    frame(&mut fixture.runtime);
    assert!(
        !fixture.submit.submit(),
        "the handle must not invoke a disposed widget"
    );
}

#[test]
fn a_string_choice_updates_the_field_and_filtering_can_immediately_continue() {
    let mut fixture = KeyboardOptions::mount();
    assert!(!shown(&fixture.runtime, "options"));
    fixture.query("");
    fixture.assert_options(ANIMALS, 0);
    fixture.query("ele");
    fixture.assert_options(&E_OPTIONS[..2], 0);
    let select = fixture.select.borrow().clone().unwrap();
    select("elephant");
    frame(&mut fixture.runtime);
    assert!(shown(&fixture.runtime, "autocomplete field"));
    assert!(!shown(&fixture.runtime, "options"));
    assert_eq!(fixture.controller.text(), "elephant");
    fixture.query("e");
    fixture.assert_options(E_OPTIONS, 0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UserChoice {
    name: &'static str,
    email: &'static str,
}

impl std::fmt::Display for UserChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}, {}", self.name, self.email)
    }
}

fn verify_user_options(name_only: bool) {
    const USERS: [UserChoice; 3] = [
        UserChoice {
            name: "Alice",
            email: "alice@example.com",
        },
        UserChoice {
            name: "Bob",
            email: "bob@example.com",
        },
        UserChoice {
            name: "Charlie",
            email: "charlie123@gmail.com",
        },
    ];
    let binding = Binding::default();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let selected = Rc::new(RefCell::new(None));
    let select = Rc::new(RefCell::new(None));
    let field = RawAutocomplete::new(USERS, move |user| {
        if name_only {
            user.name.to_owned()
        } else {
            user.to_string()
        }
    })
    .options_builder(|value| {
        let query = value.text.to_lowercase();
        USERS
            .iter()
            .copied()
            .filter(|user| user.to_string().contains(&query))
            .collect()
    })
    .on_selected({
        let selected = selected.clone();
        move |user| {
            selected.replace(Some(*user));
        }
    })
    .field_view_builder({
        let binding = binding.clone();
        move |_, controller, focus, _| {
            binding.replace(Some((controller.clone(), focus.clone())));
            Widget::from(
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .size(Size::new(800., 30.)),
            )
            .with_key("autocomplete field")
        }
    })
    .options_view_builder({
        let seen = seen.clone();
        let select = select.clone();
        move |_, choose, options| {
            seen.replace(options.to_vec());
            select.replace(Some(choose));
            Widget::from(SizedBox::new().width(800.).height(50.)).with_key("options")
        }
    });
    let mut runtime = app(field);
    assert!(shown(&runtime, "autocomplete field"));
    assert!(!shown(&runtime, "options"));
    let (controller, focus) = binding.borrow().clone().unwrap();
    focus.request_focus();
    set_query(&controller, "example");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    assert_eq!(*seen.borrow(), USERS[..2]);

    let callback = select.borrow().clone().unwrap();
    callback(USERS[1]);
    frame(&mut runtime);
    assert!(!shown(&runtime, "options"));
    assert!(shown(&runtime, "autocomplete field"));
    assert_eq!(*selected.borrow(), Some(USERS[1]));
    let expected = if name_only {
        "Bob"
    } else {
        "Bob, bob@example.com"
    };
    assert_eq!(controller.text(), expected);
    assert_eq!(
        controller.selection(),
        TextSelection::collapsed(expected.len())
    );

    set_query(&controller, "B");
    frame(&mut runtime);
    assert!(shown(&runtime, "options"));
    assert_eq!(*seen.borrow(), [USERS[1]]);
}

#[test]
fn custom_typed_users_filter_by_email_then_by_name_and_preserve_the_selected_value() {
    verify_user_options(false);
}

#[test]
fn a_custom_display_string_changes_inserted_text_but_not_option_identity_or_filtering() {
    verify_user_options(true);
}

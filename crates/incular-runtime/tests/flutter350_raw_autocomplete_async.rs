//! Control asynchronous option completion order without wall-clock sleeps.
use std::{
    cell::{Cell, RefCell},
    convert::Infallible,
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PRIMARY_POINTER_BUTTON,
    PointerDeviceKind, PointerPhase, Size,
};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextEditingValue, TextSelection};
use incular_widgets::{
    EditableText, FocusNode, RawAutocomplete, SizedBox, UiCompleter, UiFuture, Widget, WidgetsApp,
};

static ANIMALS: &[&str] = &[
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

type Options = Vec<&'static str>;
type Pending = UiCompleter<Options, Infallible>;

#[derive(Clone, Default)]
struct Fixture {
    editing: TextEditingController,
    focus: FocusNode,
    delivered: Rc<RefCell<Option<Options>>>,
    pending: Rc<RefCell<Vec<(String, Pending)>>>,
    delayed: Rc<Cell<bool>>,
}

impl Fixture {
    fn new() -> Self {
        Self {
            delayed: Rc::new(Cell::new(true)),
            ..Default::default()
        }
    }

    fn widget(&self) -> Widget {
        RawAutocomplete::new(ANIMALS.iter().copied(), |value| (*value).to_owned())
            .text_editing_controller(self.editing.clone())
            .focus_node(self.focus.clone())
            .field_view_builder(|_, controller, focus, _| {
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .size(Size::new(800., 30.))
                    .into()
            })
            .async_options_builder({
                let delayed = self.delayed.clone();
                let pending = self.pending.clone();
                move |value| {
                    if !delayed.get() {
                        return UiFuture::value(filter(&value.text));
                    }
                    let (future, complete) = UiFuture::pending();
                    pending.borrow_mut().push((value.text.clone(), complete));
                    future
                }
            })
            .options_view_builder({
                let delivered = self.delivered.clone();
                move |_, _, options| {
                    delivered.replace(Some(options.to_vec()));
                    Widget::from(SizedBox::expand()).with_key("results")
                }
            })
            .into()
    }

    fn query(&self, runtime: &mut Runtime, query: &str) {
        self.editing.set_value(
            TextEditingValue::new(query).with_selection(TextSelection::collapsed(query.len())),
        );
        frame(runtime);
    }

    fn take(&self, query: &str) -> Pending {
        let mut pending = self.pending.borrow_mut();
        let index = pending
            .iter()
            .position(|(text, _)| text == query)
            .unwrap_or_else(|| panic!("no request for {query:?}"));
        pending.remove(index).1
    }

    fn deliver(&self, runtime: &mut Runtime, query: &str) {
        assert!(self.take(query).complete(filter(query)));
        frame(runtime);
    }

    fn assert_delivered(&self, runtime: &Runtime, expected: Option<&[&str]>) {
        let delivered = self.delivered.borrow();
        assert_eq!(delivered.as_deref(), expected);
        assert_eq!(is_open(runtime), expected.is_some());
    }
}

fn filter(query: &str) -> Options {
    ANIMALS
        .iter()
        .copied()
        .filter(|option| option.contains(query))
        .collect()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn mount(widget: Widget) -> Runtime {
    let mut runtime = Runtime::new(WidgetsApp::new(widget).into()).unwrap();
    frame(&mut runtime);
    runtime
}

fn is_open(runtime: &Runtime) -> bool {
    runtime.tree().element_with_key(&"results".into()).is_some()
}

#[test]
fn a_delayed_query_opens_only_on_completion_and_a_ready_query_updates_next_frame() {
    let fixture = Fixture::new();
    let mut runtime = mount(fixture.widget());
    fixture.focus.request_focus();
    fixture.query(&mut runtime, "go");
    fixture.assert_delivered(&runtime, None);

    fixture.deliver(&mut runtime, "go");
    fixture.assert_delivered(&runtime, Some(&["dingo", "flamingo", "goose"]));

    fixture.delayed.set(false);
    fixture.query(&mut runtime, "ngo");
    fixture.assert_delivered(&runtime, Some(&["dingo", "flamingo"]));
}

#[test]
fn a_slower_old_request_cannot_replace_a_faster_new_one() {
    let fixture = Fixture::new();
    let mut runtime = mount(fixture.widget());
    fixture.focus.request_focus();
    fixture.query(&mut runtime, "c");
    fixture.assert_delivered(&runtime, None);
    fixture.query(&mut runtime, "ch");
    fixture.assert_delivered(&runtime, None);
    fixture.deliver(&mut runtime, "ch");
    fixture.assert_delivered(&runtime, Some(&["chameleon"]));

    fixture.deliver(&mut runtime, "c");
    fixture.assert_delivered(&runtime, Some(&["chameleon"]));
}

#[test]
fn earlier_in_order_completions_wait_for_the_latest_query() {
    let fixture = Fixture::new();
    let mut runtime = mount(fixture.widget());
    fixture.focus.request_focus();
    for query in ["l", "le", "lem"] {
        fixture.query(&mut runtime, query);
        fixture.assert_delivered(&runtime, None);
    }
    for query in ["l", "le"] {
        fixture.deliver(&mut runtime, query);
        fixture.assert_delivered(&runtime, None);
    }
    fixture.deliver(&mut runtime, "lem");
    fixture.assert_delivered(&runtime, Some(&["lemur"]));
}

#[test]
fn returning_to_the_initial_query_reopens_an_escaped_popup_after_completion() {
    let fixture = Fixture::new();
    let mut runtime = mount(fixture.widget());
    fixture.focus.request_focus();
    fixture.query(&mut runtime, "ele");
    fixture.deliver(&mut runtime, "ele");
    fixture.assert_delivered(&runtime, Some(&["chameleon", "elephant"]));

    let escape = KeyboardKey::Named(NamedKey::Escape);
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_down(escape.clone(), Code::Escape));
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(escape, Code::Escape));
    frame(&mut runtime);
    assert!(!is_open(&runtime));

    fixture.query(&mut runtime, "eleo");
    assert!(!is_open(&runtime));
    fixture.query(&mut runtime, "ele");
    assert!(!is_open(&runtime));
    fixture.deliver(&mut runtime, "eleo");
    assert!(!is_open(&runtime));
    fixture.deliver(&mut runtime, "ele");
    fixture.assert_delivered(&runtime, Some(&["chameleon", "elephant"]));
}

#[test]
fn a_completion_after_unmount_never_reopens_or_invokes_the_options_builder_view() {
    let fixture = Fixture::new();
    let revision = Rc::new(Cell::new(0));
    let body = Widget::stateful_builder(revision.clone(), {
        let fixture = fixture.clone();
        let revision = revision.clone();
        move |_| {
            if revision.get() == 0 {
                fixture.widget()
            } else {
                Widget::from(SizedBox::shrink()).with_key("replacement")
            }
        }
    });
    let mut runtime = mount(body);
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
            position: Offset::new(400., 15.),
            sample: Default::default(),
        });
    }
    frame(&mut runtime);
    assert!(fixture.focus.has_focus());
    let pending = fixture.take("");
    fixture.assert_delivered(&runtime, None);

    revision.set(1);
    frame(&mut runtime);
    assert!(
        runtime
            .tree()
            .element_with_key(&"replacement".into())
            .is_some()
    );
    assert!(pending.complete(vec!["option1", "option2"]));
    frame(&mut runtime);
    fixture.assert_delivered(&runtime, None);
}

#[test]
fn moving_the_caret_does_not_invalidate_a_pending_text_query() {
    let fixture = Fixture::new();
    let mut runtime = mount(fixture.widget());
    fixture.focus.request_focus();
    fixture.query(&mut runtime, "ele");
    let initial = fixture.take("ele");
    fixture.editing.set_selection(TextSelection::collapsed(1));
    frame(&mut runtime);
    fixture.assert_delivered(&runtime, None);

    assert!(initial.complete(filter("ele")));
    frame(&mut runtime);
    fixture.assert_delivered(&runtime, Some(&["chameleon", "elephant"]));
    assert_eq!(fixture.editing.selection(), TextSelection::collapsed(1));
}

#[test]
fn an_async_options_builder_can_return_different_values_for_the_same_later_query() {
    let fixture = Fixture::new();
    let mut runtime = mount(fixture.widget());
    fixture.focus.request_focus();
    fixture.query(&mut runtime, "ele");
    fixture.deliver(&mut runtime, "ele");
    fixture.assert_delivered(&runtime, Some(&["chameleon", "elephant"]));

    let escape = KeyboardKey::Named(NamedKey::Escape);
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_down(escape.clone(), Code::Escape));
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(escape, Code::Escape));
    frame(&mut runtime);
    assert!(!is_open(&runtime));
    fixture.query(&mut runtime, "eleo");
    assert!(!is_open(&runtime));
    fixture.query(&mut runtime, "ele");
    assert!(!is_open(&runtime));
    fixture.deliver(&mut runtime, "eleo");
    assert!(!is_open(&runtime));
    assert!(
        fixture
            .take("ele")
            .complete(vec!["something new and crazy for ele!"])
    );
    frame(&mut runtime);
    fixture.assert_delivered(&runtime, Some(&["something new and crazy for ele!"]));
}

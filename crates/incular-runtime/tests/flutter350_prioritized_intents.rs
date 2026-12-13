use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{AxisDirection, Constraints, TextDirection};
use incular_core::{
    Code, Color, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size, time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::{Runtime, Signal};
use incular_widgets::{
    Action, ActionResult, ActionScope, Actions, ActivateIntent, Builder, Center, Directionality,
    Focus, FocusNode, Intent, ListView, PrimaryScrollController, PrioritizedIntents,
    ScrollController, ScrollIncrementType, ScrollIntent, ShortcutScope, Shortcuts, SingleActivator,
    SizedBox, Widget, WidgetsApp,
};

const ORANGE: Color = Color::rgba(255, 150, 10, 255);
const BLUE: Color = Color::rgba(10, 85, 220, 255);
const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

fn key(runtime: &mut Runtime, key: KeyboardKey, code: Code) -> bool {
    let consumed = runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), code));
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, code));
    consumed
}

fn frame(runtime: &mut Runtime, now: Instant, ms: u64) -> Vec<Color> {
    let (list, _) = runtime
        .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(ms))
        .unwrap();
    runtime.tree().verify_invariants().unwrap();
    list.expanded()
        .commands()
        .iter()
        .filter_map(|paint| match paint {
            PaintCommand::Rect { color, .. } if [ORANGE, BLUE].contains(color) => Some(*color),
            _ => None,
        })
        .collect()
}

fn shortcuts(group: PrioritizedIntents) -> Rc<Shortcuts<PrioritizedIntents>> {
    let mut shortcuts = Shortcuts::typed();
    shortcuts.bind_activator(
        SingleActivator::new(KeyboardKey::Character(" ".into()), Modifiers::empty()),
        group,
    );
    Rc::new(shortcuts)
}

#[test]
fn space_scrolls_the_primary_view_until_a_focused_activate_action_takes_priority() {
    let primary_focus = FocusNode::new();
    let button_focus = FocusNode::new();
    let scroll = ScrollController::new();
    let value = Signal::new(true);
    let mut actions = Actions::<ActivateIntent>::typed();
    actions.register(ActivateIntent, {
        let value = value.clone();
        move || {
            value.set(!value.get());
        }
    });
    let button = ActionScope::new(
        Rc::new(actions),
        Focus::new(Builder::new({
            let value = value.clone();
            move |_| Widget::box_(Size::new(48., 48.), if value.get() { ORANGE } else { BLUE })
        }))
        .node(button_focus.clone()),
    );
    let list = ListView::new([Widget::from(button), SizedBox::new().height(1000.).into()])
        .controller(scroll.clone());
    let viewport = Center::new(SizedBox::new().width(300.).height(560.).child(list));
    let home = PrimaryScrollController::new(
        scroll.clone(),
        Focus::new(viewport)
            .node(primary_focus.clone())
            .autofocus(true)
            .skip_traversal(true),
    );
    let space = PrioritizedIntents::new()
        .with_intent(Intent::<ActivateIntent>::from(ActivateIntent))
        .with_intent(Intent::<ScrollIntent>::from(
            ScrollIntent::new(AxisDirection::Down).increment_type(ScrollIncrementType::Page),
        ));
    let mut runtime =
        Runtime::new(WidgetsApp::new(home).shortcuts(shortcuts(space)).into()).unwrap();
    let now = Instant::now();
    let _ = frame(&mut runtime, now, 0);
    assert!(frame(&mut runtime, now, 16).contains(&ORANGE));
    assert!(primary_focus.has_primary_focus());
    assert!(!button_focus.has_primary_focus());
    assert_eq!(scroll.offset(), 0.);
    assert!(value.get());

    assert!(key(
        &mut runtime,
        KeyboardKey::Character(" ".into()),
        Code::Space
    ));
    frame(&mut runtime, now, 17);
    frame(&mut runtime, now, 150);
    assert_eq!(scroll.offset(), 448.);
    assert!(value.get());

    assert!(key(
        &mut runtime,
        KeyboardKey::Named(NamedKey::PageUp),
        Code::PageUp
    ));
    frame(&mut runtime, now, 151);
    frame(&mut runtime, now, 300);
    assert!(key(
        &mut runtime,
        KeyboardKey::Named(NamedKey::Tab),
        Code::Tab
    ));
    frame(&mut runtime, now, 310);
    assert!(button_focus.has_primary_focus());
    assert!(value.get());
    assert_eq!(scroll.offset(), 0.);

    assert!(key(
        &mut runtime,
        KeyboardKey::Character(" ".into()),
        Code::Space
    ));
    let paint = frame(&mut runtime, now, 400);
    assert!(!value.get());
    assert!(paint.contains(&BLUE));
    assert_eq!(scroll.offset(), 0.);

    assert!(key(
        &mut runtime,
        KeyboardKey::Character(" ".into()),
        Code::Space
    ));
    assert!(frame(&mut runtime, now, 500).contains(&ORANGE));
    assert!(value.get());
    assert_eq!(scroll.offset(), 0.);
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Command {
    First,
    Second,
}

#[test]
fn disabled_candidates_yield_but_enabled_nonconsuming_actions_do_not_try_the_next_intent() {
    let enabled = Rc::new(Cell::new(false));
    let first = Rc::new(Cell::new(0));
    let second = Rc::new(Cell::new(0));
    let mut map = Actions::<Command>::typed();
    let first_action = Action::<Command>::with_handler(Command::First, {
        let first = first.clone();
        move |_: &Intent<Command>| {
            first.set(first.get() + 1);
            ActionResult::Ignored
        }
    })
    .enabled_when({
        let enabled = enabled.clone();
        move || enabled.get()
    });
    map.register_action(first_action);
    map.register(Command::Second, {
        let second = second.clone();
        move || second.set(second.get() + 1)
    });
    let ordered = PrioritizedIntents::new()
        .with_intent(Intent::<Command>::from(Command::First))
        .with_intent(Intent::<Command>::from(Command::Second));
    let widget = Directionality::new(
        TextDirection::Ltr,
        ShortcutScope::new(
            shortcuts(ordered),
            ActionScope::new(Rc::new(map), Focus::new(SizedBox::shrink()).autofocus(true)),
        ),
    );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now, 0);
    assert!(key(
        &mut runtime,
        KeyboardKey::Character(" ".into()),
        Code::Space
    ));
    assert_eq!((first.get(), second.get()), (0, 1));
    enabled.set(true);
    let _ = key(
        &mut runtime,
        KeyboardKey::Character(" ".into()),
        Code::Space,
    );
    assert_eq!((first.get(), second.get()), (1, 1));
}

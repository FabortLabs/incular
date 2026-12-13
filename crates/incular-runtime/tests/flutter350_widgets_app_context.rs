//! Mounted route invalidation and standard WidgetsApp keyboard actions.

use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment, TargetPlatform};
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::Runtime;
use incular_text::SelectionChangedCause;
use incular_widgets::{
    ActionScope, Actions, Builder, CopySelectionTextIntent, Focus, FocusNode, MediaQuery,
    PasteTextIntent, SelectAllTextIntent, SizedBox, Widget, WidgetsApp,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(180., 120.)))
        .unwrap();
}

#[test]
fn external_media_query_text_scale_does_not_rebuild_the_mounted_route() {
    let creates = Rc::new(Cell::new(0));
    let builds = Rc::new(Cell::new(0));
    let app = Widget::from(
        WidgetsApp::empty()
            .initial_route("/generated")
            .on_generate_route({
                let creates = creates.clone();
                let builds = builds.clone();
                move |route| {
                    if route.location() != "/generated" {
                        return None;
                    }
                    creates.set(creates.get() + 1);
                    let builds = builds.clone();
                    Some(
                        Builder::new(move |_| {
                            builds.set(builds.get() + 1);
                            SizedBox::square(10.).into()
                        })
                        .into(),
                    )
                }
            })
            .checked_mode_banner(false),
    );
    let ambient = |text_scale| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                text_scale,
                ..Default::default()
            },
            app.clone(),
        ))
    };
    let mut runtime = Runtime::new(ambient(10.)).unwrap();
    frame(&mut runtime);
    assert_eq!((creates.get(), builds.get()), (1, 1));
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, ambient(20.)).unwrap();
    frame(&mut runtime);
    assert_eq!((creates.get(), builds.get()), (1, 1));
}

#[test]
fn platform_default_editing_chords_reach_typed_actions_on_a_non_editor_focus() {
    for (platform, command, wrong) in [
        (TargetPlatform::Ios, Modifiers::META, Modifiers::CONTROL),
        (TargetPlatform::MacOs, Modifiers::META, Modifiers::CONTROL),
        (TargetPlatform::Linux, Modifiers::CONTROL, Modifiers::META),
    ] {
        let select = Rc::new(Cell::new(0));
        let copy = Rc::new(Cell::new(0));
        let paste = Rc::new(Cell::new(0));
        let mut select_actions = Actions::<SelectAllTextIntent>::typed();
        let selected = select.clone();
        select_actions.register(SelectAllTextIntent::KEYBOARD, move || {
            selected.set(selected.get() + 1)
        });
        let mut copy_actions = Actions::<CopySelectionTextIntent>::typed();
        let copied = copy.clone();
        copy_actions.register(CopySelectionTextIntent::COPY, move || {
            copied.set(copied.get() + 1)
        });
        let mut paste_actions = Actions::<PasteTextIntent>::typed();
        let pasted = paste.clone();
        paste_actions.register(
            PasteTextIntent::new(SelectionChangedCause::Keyboard),
            move || pasted.set(pasted.get() + 1),
        );
        let focus = FocusNode::new();
        let body = Widget::from(ActionScope::new(
            Rc::new(select_actions),
            ActionScope::new(
                Rc::new(copy_actions),
                ActionScope::new(
                    Rc::new(paste_actions),
                    Focus::new(SizedBox::square(24.)).node(focus.clone()),
                ),
            ),
        ));
        let app = WidgetsApp::empty()
            .builder(move |_| body.clone())
            .checked_mode_banner(false);
        let mut runtime = Runtime::new(app.into()).unwrap();
        runtime.set_text_target_platform(platform);
        frame(&mut runtime);
        focus.request_focus();
        frame(&mut runtime);
        assert!(focus.has_focus());
        assert_eq!((select.get(), copy.get(), paste.get()), (0, 0, 0));

        for (key, code, expected) in [
            ("a", Code::KeyA, (1, 0, 0)),
            ("c", Code::KeyC, (1, 1, 0)),
            ("v", Code::KeyV, (1, 1, 1)),
        ] {
            assert!(!chord(&mut runtime, key, code, wrong));
            assert!(
                chord(&mut runtime, key, code, command),
                "{platform:?}: {key}"
            );
            assert_eq!((select.get(), copy.get(), paste.get()), expected);
        }
    }
}

fn chord(runtime: &mut Runtime, key: &str, code: Code, modifiers: Modifiers) -> bool {
    let (modifier, modifier_code) = if modifiers == Modifiers::META {
        (KeyboardKey::Named(NamedKey::Meta), Code::MetaLeft)
    } else {
        (KeyboardKey::Named(NamedKey::Control), Code::ControlLeft)
    };
    runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_down(modifier.clone(), modifier_code)
    });
    let key = KeyboardKey::Character(key.to_owned());
    let handled = runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_down(key.clone(), code)
    });
    assert!(!runtime.dispatch_keyboard_event(KeyboardEvent {
        modifiers,
        ..KeyboardEvent::key_up(key, code)
    }));
    runtime.dispatch_keyboard_event(KeyboardEvent::key_up(modifier, modifier_code));
    handled
}

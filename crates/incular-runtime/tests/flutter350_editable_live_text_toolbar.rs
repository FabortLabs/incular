//! Neutral text-selection toolbar action dispatch.

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::TextEditingController;
use incular_widgets::{
    Align, ContextMenuButtonItem, ContextMenuButtonType, EditableText, GestureDetector, SizedBox,
    Text, Widget, internal::Key,
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

fn touch(runtime: &mut Runtime, now: Instant, position: Offset, phase: PointerPhase, pointer: u64) {
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons: if phase == PointerPhase::Down {
                PRIMARY_POINTER_BUTTON
            } else {
                0
            },
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
            phase,
            position,
        },
        now,
    );
}

#[test]
fn a_visible_live_text_toolbar_item_dispatches_its_handler_on_tap() {
    let key = Key::from("live-text-button");
    let calls = Rc::new(Cell::new(0));
    let editor = EditableText::new(TextEditingController::with_text("test"))
        .text_direction(TextDirection::Ltr)
        .autofocus(true)
        .context_menu_builder({
            let calls = calls.clone();
            let key = key.clone();
            move |_, _| {
                let calls = calls.clone();
                let button =
                    ContextMenuButtonItem::new(ContextMenuButtonType::LiveTextInput, move || {
                        calls.set(calls.get() + 1);
                    });
                let label = Text::new(button.resolved_label()).text_direction(TextDirection::Ltr);
                let size = SizedBox::new().width(120.).height(36.).child(label);
                Widget::from(GestureDetector::new(size).on_tap(move || button.press()))
                    .with_key(key.clone())
            }
        });
    let scene = Align::new(
        Alignment::TOP_LEFT,
        SizedBox::new().width(400.).height(42.).child(editor),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    let size = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    runtime.run_frame_at(size, now).unwrap();
    assert!(runtime.tree().element_with_key(&key).is_none());
    assert_eq!(calls.get(), 0);

    let position = Offset::new(12., 12.);
    touch(&mut runtime, now, position, PointerPhase::Down, 1);
    runtime
        .run_frame_at(size, now + Duration::from_millis(510))
        .unwrap();
    touch(
        &mut runtime,
        now + Duration::from_millis(520),
        position,
        PointerPhase::Up,
        1,
    );
    let editor = runtime.focused_element().unwrap();
    let _ = runtime.show_editable_text_toolbar(editor);
    runtime
        .run_frame_at(size, now + Duration::from_millis(560))
        .unwrap();
    let button = runtime
        .tree()
        .element_with_key(&key)
        .expect("toolbar action is visible");
    let (transform, shape) = runtime.tree().element_geometry(button).unwrap();
    let point = transform.transform_point(Offset::new(shape.width / 2., shape.height / 2.));
    touch(
        &mut runtime,
        now + Duration::from_millis(600),
        point,
        PointerPhase::Down,
        2,
    );
    touch(
        &mut runtime,
        now + Duration::from_millis(610),
        point,
        PointerPhase::Up,
        2,
    );
    assert_eq!(calls.get(), 1);
}

#[test]
fn platform_live_text_failure_is_reported_without_detaching_or_editing_the_field() {
    use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
    use incular_config::TargetPlatform;
    use incular_platform::{
        FlutterPlatformMessenger, FlutterTextInputWireCall, message_codecs::JsonMethodCodec,
    };
    use incular_text::TextSelection;
    use incular_widgets::{TextEditingCallback, ToolbarOptions};
    use std::cell::RefCell;

    struct RejectCamera(Rc<Cell<usize>>);
    impl FlutterPlatformMessenger for RejectCamera {
        type Error = &'static str;

        async fn send_platform_message(
            &mut self,
            channel: &'static str,
            payload: Option<Vec<u8>>,
        ) -> Result<Option<Vec<u8>>, Self::Error> {
            assert_eq!(channel, "flutter/textinput");
            let call = JsonMethodCodec::decode_method_call(payload.as_deref().unwrap()).unwrap();
            assert_eq!(call.method, "TextInput.startLiveTextInput");
            assert!(call.arguments.is_null());
            self.0.set(self.0.get() + 1);
            Err("Channel failed")
        }
    }

    let calls = Rc::new(Cell::new(0));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let item = Rc::new(RefCell::new(None));
    let controller = TextEditingController::new();
    let field = EditableText::new(controller.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .toolbar_options(ToolbarOptions::EMPTY)
        .context_menu_builder({
            let item = item.clone();
            move |_, menu| {
                item.replace(
                    menu.button_items
                        .iter()
                        .find(|entry| entry.button_type() == ContextMenuButtonType::LiveTextInput)
                        .cloned(),
                );
                SizedBox::shrink().into()
            }
        });
    let mut runtime = Runtime::new(field.into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    runtime.set_live_text_input_handler({
        let calls = calls.clone();
        move |_| {
            let calls = calls.clone();
            async move {
                FlutterTextInputWireCall::start_live_text_input()
                    .send(&mut RejectCamera(calls))
                    .await
            }
        }
    });
    runtime.observe_text_editing_error({
        let observed = observed.clone();
        move |error| observed.borrow_mut().push(error.clone())
    });
    let size = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(size, now + Duration::from_millis(millis))
            .unwrap();
        for _ in 0..12 {
            if !has_ready_scheduled_task() {
                break;
            }
            let _ = run_one_scheduled_task();
        }
    };
    frame(&mut runtime, 0);
    let id = runtime.focused_element().unwrap();
    assert!(runtime.show_editable_text_toolbar(id));
    frame(&mut runtime, 16);
    let button = item
        .borrow()
        .clone()
        .expect("supported host provides Live Text");
    assert_eq!(button.resolved_label(), "Scan text");
    assert_eq!(calls.get(), 0);
    assert!(observed.borrow().is_empty());
    button.press();
    frame(&mut runtime, 32);
    frame(&mut runtime, 48);
    assert_eq!(calls.get(), 1);
    assert_eq!(runtime.focused_element(), Some(id));
    assert!(controller.text().is_empty());
    let errors = observed.borrow();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].callback, TextEditingCallback::LiveTextInput);
    assert!(errors[0].message.contains("Channel failed"));
    assert!(errors[0].message.contains("while starting Live Text input"));
    drop(errors);

    controller.set_text("test");
    controller.set_selection(TextSelection::new(0, 4));
    frame(&mut runtime, 60);
    button.press();
    frame(&mut runtime, 72);
    frame(&mut runtime, 84);
    assert_eq!(
        calls.get(),
        1,
        "a stale command cannot replace selected text"
    );
}

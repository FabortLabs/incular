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

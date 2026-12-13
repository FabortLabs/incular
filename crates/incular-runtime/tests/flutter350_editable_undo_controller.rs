use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextEditingValue, TextSelection};
use incular_widgets::{Column, EditableText, UndoHistoryController, UndoHistoryValue, Widget};
use std::time::Duration;

fn value(undo: bool, redo: bool) -> UndoHistoryValue {
    UndoHistoryValue {
        can_undo: undo,
        can_redo: redo,
    }
}

#[test]
fn one_widget_controller_drives_the_retained_editor_then_detaches_on_replacement() {
    let first = UndoHistoryController::default();
    let replacement = UndoHistoryController::default();
    let text = TextEditingController::with_text("0");
    text.set_selection(TextSelection::collapsed(1));
    let scene = |undo: Option<&UndoHistoryController>| {
        let mut children: Vec<Widget> = Vec::new();
        if let Some(undo) = undo {
            children.push(
                EditableText::new(text.clone())
                    .undo_controller(undo.clone())
                    .text_direction(TextDirection::Ltr)
                    .into(),
            );
        }
        Column::new(children).into()
    };
    let mut runtime = Runtime::new(scene(Some(&first))).unwrap();
    let constraints = Constraints::tight(Size::new(240., 120.));
    let start = Instant::now();
    let frame = |runtime: &mut Runtime, time| {
        runtime
            .run_frame_at(constraints, start + Duration::from_millis(time))
            .unwrap();
    };
    let edit = |next: &'static str| {
        text.set_value(TextEditingValue::new(next).with_selection(TextSelection::collapsed(1)));
    };
    let expect = |controller: &UndoHistoryController, text_value, can_undo, can_redo| {
        assert_eq!(text.text(), text_value);
        assert_eq!(controller.value(), value(can_undo, can_redo));
    };
    frame(&mut runtime, 0);
    frame(&mut runtime, 500);
    assert!(runtime.focused_element().is_none());
    assert!(!first.undo());
    assert!(!first.redo());
    expect(&first, "0", false, false);

    edit("1");
    frame(&mut runtime, 999);
    expect(&first, "1", false, false);
    frame(&mut runtime, 1000);
    expect(&first, "1", true, false);
    assert!(first.undo());
    expect(&first, "0", false, true);
    assert!(first.redo());
    expect(&first, "1", true, false);
    edit("2");
    frame(&mut runtime, 1500);
    assert!(first.undo());
    expect(&first, "1", true, true);
    assert!(first.undo());
    expect(&first, "0", false, true);
    assert!(first.redo());
    expect(&first, "1", true, true);
    assert!(first.redo());
    expect(&first, "2", true, false);
    assert!(first.undo());
    edit("3");
    frame(&mut runtime, 2000);
    expect(&first, "3", true, false);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(Some(&replacement)))
        .unwrap();
    frame(&mut runtime, 2000);
    expect(&replacement, "3", true, false);
    assert!(!first.on_undo().has_listeners());
    assert!(!first.on_redo().has_listeners());
    let _ = first.undo();
    expect(&replacement, "3", true, false);
    assert!(replacement.undo());
    expect(&replacement, "1", true, true);

    runtime.schedule_update(root, scene(None)).unwrap();
    frame(&mut runtime, 2000);
    assert!(!replacement.on_undo().has_listeners());
    assert!(!replacement.on_redo().has_listeners());
    let _ = replacement.undo();
    assert_eq!(text.text(), "1");
}

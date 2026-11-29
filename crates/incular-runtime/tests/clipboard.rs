use incular_platform::{
    CapabilitySupport, DataTransfer, TransferData, TransferFormat, TransferItem,
    TransferReadRequest, TransferRepresentation,
};
use incular_runtime::Runtime;
use incular_widgets::SizedBox;

#[test]
fn runtime_exposes_rich_clipboard_without_text_only_side_channel() {
    let mut runtime = Runtime::new(SizedBox::shrink().into()).expect("runtime");
    let capabilities = runtime.clipboard_capabilities();
    assert_eq!(capabilities.read.plain_text, CapabilitySupport::Supported);
    assert_eq!(capabilities.read.html, CapabilitySupport::Supported);

    let transfer = DataTransfer::single(
        TransferItem::new([
            TransferRepresentation::plain_text("plain"),
            TransferRepresentation::html("<b>plain</b>"),
        ])
        .unwrap(),
    );
    let report = runtime.write_clipboard(transfer).expect("memory write");
    assert_eq!(
        report.written,
        vec![TransferFormat::PlainText, TransferFormat::Html]
    );

    let html = runtime
        .read_clipboard(TransferReadRequest::format(TransferFormat::Html))
        .expect("HTML read");
    assert_eq!(
        html.materialize(&TransferFormat::Html).unwrap(),
        Some(TransferData::text("<b>plain</b>"))
    );

    runtime.set_clipboard_text("replacement");
    let plain = runtime
        .read_clipboard(TransferReadRequest::all())
        .expect("plain-text convenience writes rich model");
    assert_eq!(plain.formats(), vec![TransferFormat::PlainText]);
}

struct FailingClipboard {
    read: incular_platform::ClipboardError,
    write: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl incular_platform::Clipboard for FailingClipboard {
    fn capabilities(&self) -> incular_platform::ClipboardCapabilities {
        use incular_platform::MemoryClipboard;
        MemoryClipboard::default().capabilities()
    }

    fn read(
        &mut self,
        request: TransferReadRequest,
    ) -> Result<DataTransfer, incular_platform::ClipboardError> {
        assert_eq!(request.requested_formats(), [TransferFormat::PlainText]);
        Err(self.read.clone())
    }

    fn write(
        &mut self,
        transfer: DataTransfer,
    ) -> Result<incular_platform::ClipboardWriteReport, incular_platform::ClipboardError> {
        self.write
            .borrow_mut()
            .push(transfer.plain_text_value().unwrap().unwrap().to_string());
        Err(incular_platform::ClipboardError::Backend(
            "Clipboard error".into(),
        ))
    }
}

#[test]
fn copy_reports_the_backend_error_with_context_without_changing_the_editor() {
    use incular_config::Constraints;
    use incular_core::Size;
    use incular_platform::ClipboardError;
    use incular_runtime::EditorClipboardOperation as Operation;
    use incular_text::{SelectionChangedCause, TextEditingController, TextSelection};
    use incular_widgets::{EditableText, TextDirection};
    use std::{cell::RefCell, rc::Rc};

    let controller = TextEditingController::with_text("test data");
    let mut runtime = Runtime::new(
        EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .into(),
    )
    .unwrap();
    let writes = Rc::new(RefCell::new(Vec::new()));
    runtime.set_clipboard(Box::new(FailingClipboard {
        read: ClipboardError::Unavailable,
        write: writes.clone(),
    }));
    let reports = Rc::new(RefCell::new(Vec::new()));
    let seen = reports.clone();
    runtime.observe_editor_clipboard_error(move |report| seen.borrow_mut().push(report.clone()));
    runtime
        .run_frame(Constraints::tight(Size::new(300., 40.)))
        .unwrap();
    let field = runtime.tree().root().unwrap();
    let original = TextSelection::new(0, 4);
    controller.set_selection(original);

    assert!(runtime.copy_text_selection(field, SelectionChangedCause::Toolbar));
    assert_eq!(&*writes.borrow(), &["test"]);
    let reports = reports.borrow();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].field, field);
    assert_eq!(reports[0].operation, Operation::Copy);
    assert!(
        reports[0]
            .operation
            .context()
            .contains("while copying selection")
    );
    assert_eq!(
        reports[0].error,
        ClipboardError::Backend("Clipboard error".into())
    );
    assert_eq!(controller.text(), "test data");
    assert_eq!(controller.selection(), original);
    assert!(runtime.focused_element().is_none());
}

#[test]
fn paste_reports_backend_failure_but_not_missing_clipboard_content() {
    use incular_config::Constraints;
    use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
    use incular_platform::ClipboardError;
    use incular_runtime::{EditorClipboardOperation as Operation, TextShortcutPlatform};
    use incular_text::{TextEditingController, TextSelection};
    use incular_widgets::{EditableText, FocusNode, TextDirection};
    use std::{cell::RefCell, rc::Rc};

    let controller = TextEditingController::with_text("test data");
    let focus = FocusNode::new();
    let mut runtime = Runtime::new(
        EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .focus_node(focus.clone())
            .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Windows);
    let bounds = Constraints::tight(Size::new(300., 40.));
    runtime.run_frame(bounds).unwrap();
    focus.request_focus();
    runtime.run_frame(bounds).unwrap();
    let field = runtime.focused_element().unwrap();
    let selection = TextSelection::new(0, 4);
    controller.set_selection(selection);

    let reports = Rc::new(RefCell::new(Vec::new()));
    let seen = reports.clone();
    runtime.observe_editor_clipboard_error(move |report| seen.borrow_mut().push(report.clone()));
    let failure = ClipboardError::Backend("Failed to read clipboard".into());
    for read in [ClipboardError::Unavailable, failure.clone()] {
        runtime.set_clipboard(Box::new(FailingClipboard {
            read,
            write: Default::default(),
        }));
        let mut event =
            KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Unidentified), Code::KeyV);
        event.modifiers = Modifiers::CONTROL;
        runtime.dispatch_keyboard_event(event);
        runtime.run_frame(bounds).unwrap();
        assert_eq!(controller.text(), "test data");
        assert_eq!(controller.selection(), selection);
        assert_eq!(runtime.focused_element(), Some(field));
    }
    let report = reports.borrow();
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].operation, Operation::Paste);
    assert_eq!(report[0].field, field);
    assert_eq!(report[0].error, failure);
}

#[test]
fn a_direct_paste_reports_the_platform_clipboard_code_without_focusing_or_editing() {
    use incular_config::Constraints;
    use incular_core::Size;
    use incular_platform::{
        Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport,
        FlutterClipboardCodec, MemoryClipboard, message_codecs::JsonMethodCodec,
    };
    use incular_runtime::EditorClipboardOperation as Operation;
    use incular_text::{SelectionChangedCause, TextEditingController, TextSelection};
    use incular_widgets::{EditableText, TextDirection};
    use std::{cell::RefCell, rc::Rc};

    type ClipboardCalls = Rc<RefCell<Vec<(&'static str, String, serde_json::Value)>>>;
    struct FlutterHostClipboard(ClipboardCalls);

    impl Clipboard for FlutterHostClipboard {
        fn capabilities(&self) -> ClipboardCapabilities {
            MemoryClipboard::default().capabilities()
        }

        fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
            assert_eq!(request.requested_formats(), [TransferFormat::PlainText]);
            let request =
                FlutterClipboardCodec::get_data_request(FlutterClipboardCodec::TEXT_PLAIN)?;
            let call = JsonMethodCodec::decode_method_call(&request).unwrap();
            self.0
                .borrow_mut()
                .push((FlutterClipboardCodec::CHANNEL, call.method, call.arguments));
            let reply = br#"["CLIPBOARD_ERROR","Failed to read clipboard",null]"#;
            Ok(FlutterClipboardCodec::decode_get_data_reply(Some(reply))?
                .map_or_else(DataTransfer::default, DataTransfer::plain_text))
        }

        fn write(&mut self, _: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
            panic!("paste must not write to the clipboard");
        }
    }

    let text = TextEditingController::with_text("text");
    let selection = TextSelection::collapsed(0);
    text.set_selection(selection);
    let mut runtime = Runtime::new(
        EditableText::new(text.clone())
            .text_direction(TextDirection::Ltr)
            .enable_interactive_selection(true)
            .into(),
    )
    .unwrap();
    let calls = ClipboardCalls::default();
    runtime.set_clipboard(Box::new(FlutterHostClipboard(calls.clone())));
    let reports = Rc::new(RefCell::new(Vec::new()));
    let observed = reports.clone();
    runtime.observe_editor_clipboard_error(move |error| observed.borrow_mut().push(error.clone()));
    let bounds = Constraints::tight(Size::new(300., 40.));
    runtime.run_frame(bounds).unwrap();
    let field = runtime.tree().text_field_elements().next().unwrap();
    assert!(runtime.focused_element().is_none());

    assert!(!runtime.paste_text_selection(field, SelectionChangedCause::Toolbar));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(
        &*calls.borrow(),
        &[(
            "flutter/platform",
            "Clipboard.getData".into(),
            serde_json::json!("text/plain")
        )]
    );
    let reports = reports.borrow();
    let [report] = reports.as_slice() else {
        panic!("expected one error");
    };
    assert_eq!(report.field, field);
    assert_eq!(report.operation, Operation::Paste);
    assert_eq!(
        report.error,
        ClipboardError::Platform {
            code: "CLIPBOARD_ERROR".into(),
            message: Some("Failed to read clipboard".into()),
            details: Box::new(serde_json::Value::Null),
            stacktrace: None,
        }
    );
    assert_eq!(text.text(), "text");
    assert_eq!(text.selection(), selection);
    assert!(runtime.focused_element().is_none());
    assert!(runtime.take_text_input_commands().is_empty());
}

#[test]
fn async_toolbar_paste_keeps_only_the_current_editor_and_never_uses_the_cached_read() {
    use incular_config::Constraints;
    use incular_core::Size;
    use incular_platform::{
        Clipboard, ClipboardCapabilities, ClipboardError, ClipboardTextReadCompletion,
        ClipboardWriteReport, MemoryClipboard,
    };
    use incular_text::{SelectionChangedCause, TextEditingController, TextSelection};
    use incular_widgets::{Column, EditableText, TextDirection, Widget, internal::Key};
    use std::{cell::RefCell, rc::Rc};

    type Reads = Rc<RefCell<Vec<ClipboardTextReadCompletion>>>;
    struct DeferredClipboard(Reads);

    impl Clipboard for DeferredClipboard {
        fn capabilities(&self) -> ClipboardCapabilities {
            MemoryClipboard::default().capabilities()
        }

        fn read(&mut self, _: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
            panic!("manual paste must not use the stale synchronous buffer");
        }

        fn write(&mut self, _: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
            panic!("read-only fixture must not write");
        }

        fn start_text_read(&mut self, complete: ClipboardTextReadCompletion) -> bool {
            self.0.borrow_mut().push(complete);
            true
        }
    }

    let first = TextEditingController::with_text("first");
    let second = TextEditingController::with_text("second");
    let widget = |controller: &TextEditingController, key| {
        Widget::from(
            EditableText::new(controller.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(300., 40.)),
        )
        .with_key(key)
    };
    let mut runtime =
        Runtime::new(Column::new([widget(&first, "first"), widget(&second, "second")]).into())
            .unwrap();
    let reads = Reads::default();
    runtime.set_clipboard(Box::new(DeferredClipboard(reads.clone())));
    let reports = Rc::new(RefCell::new(Vec::new()));
    runtime.observe_editor_clipboard_error({
        let reports = reports.clone();
        move |report| reports.borrow_mut().push(report.clone())
    });
    let bounds = Constraints::tight(Size::new(300., 120.));
    runtime.run_frame(bounds).unwrap();
    let first_id = runtime
        .tree()
        .element_with_key(&Key::from("first"))
        .unwrap();
    let second_id = runtime
        .tree()
        .element_with_key(&Key::from("second"))
        .unwrap();

    let paste = |runtime: &mut Runtime, field| {
        assert!(runtime.paste_text_selection(field, SelectionChangedCause::Toolbar));
    };
    let latest_read = || reads.borrow_mut().pop().expect("an outstanding host read");
    assert!(runtime.request_text_input_focus_for(first_id));
    first.set_selection(TextSelection::collapsed(5));
    paste(&mut runtime, first_id);
    let held = latest_read();
    assert_eq!(first.text(), "first");
    assert!(runtime.request_text_input_focus_for(second_id));
    held(Ok(Some("-stale".into())));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(first.text(), "first");
    assert_eq!(second.text(), "second");
    assert_eq!(runtime.focused_element(), Some(second_id));

    second.set_selection(TextSelection::collapsed(6));
    paste(&mut runtime, second_id);
    let round_trip = latest_read();
    assert!(runtime.request_text_input_focus_for(first_id));
    assert!(runtime.request_text_input_focus_for(second_id));
    round_trip(Ok(Some("-previous-focus".into())));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(second.text(), "second");

    second.set_selection(TextSelection::collapsed(6));
    paste(&mut runtime, second_id);
    let older = latest_read();
    paste(&mut runtime, second_id);
    let newer = latest_read();
    newer(Ok(Some("-fresh".into())));
    older(Ok(Some("-old".into())));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(second.text(), "second-fresh");
    assert_eq!(second.selection(), TextSelection::collapsed(12));
    assert_eq!(runtime.focused_element(), Some(second_id));

    paste(&mut runtime, second_id);
    latest_read()(Ok(None));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(second.text(), "second-fresh");
    assert!(reports.borrow().is_empty());

    paste(&mut runtime, second_id);
    latest_read()(Err(ClipboardError::Backend("browser read denied".into())));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(second.text(), "second-fresh");
    assert_eq!(reports.borrow().len(), 1);
    assert_eq!(reports.borrow()[0].field, second_id);
    assert_eq!(runtime.focused_element(), Some(second_id));
}

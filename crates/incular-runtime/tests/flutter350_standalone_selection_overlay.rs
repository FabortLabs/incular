use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    SelectionHandleType as Handle, SelectionOverlay, SelectionOverlayControls, SizedBox,
    TextSelectionHandle, TextSelectionHandleLayout, TextSelectionHandles, Widget,
};

const LEFT: Color = Color::rgba(155, 17, 182, 255);
const RIGHT: Color = Color::rgba(134, 108, 11, 255);

fn handle(kind: Handle, height: f32, anchor: Offset) -> TextSelectionHandle {
    TextSelectionHandle {
        handle_type: kind,
        line_height: height,
        anchor,
        direction: TextDirection::Ltr,
    }
}

fn paint(runtime: &mut Runtime) -> Vec<(Color, f32)> {
    let (display, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    display
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color } if [LEFT, RIGHT].contains(color) => {
                Some((*color, rect.size.height))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn standalone_handles_swap_their_artwork_and_apply_new_line_heights() {
    let overlay = SelectionOverlay::new();
    let start = Offset::new(10., 10.);
    let end = Offset::new(20., 20.);
    assert!(overlay.set_handles(Some(TextSelectionHandles {
        start: handle(Handle::Left, 10., start),
        end: Some(handle(Handle::Right, 11., end)),
    })));
    let controls = SelectionOverlayControls::new(|_, handle| {
        let color = if handle.handle_type == Handle::Left {
            LEFT
        } else {
            RIGHT
        };
        Widget::box_(Size::new(10., handle.line_height), color)
    })
    .handle_layout(|handle| {
        TextSelectionHandleLayout::new(Size::new(10., handle.line_height), Offset::ZERO)
    });
    let anchor = Widget::from(SizedBox::square(20.)).with_key("non-editor overlay host");
    let mut runtime = Runtime::new(overlay.host(anchor, controls)).unwrap();
    assert_eq!(paint(&mut runtime), []);
    let host = runtime
        .tree()
        .element_with_key(&"non-editor overlay host".into())
        .unwrap();
    assert!(overlay.show_handles());
    assert_eq!(paint(&mut runtime), [(LEFT, 10.), (RIGHT, 11.)]);
    assert!(overlay.set_handles(Some(TextSelectionHandles {
        start: handle(Handle::Right, 12., start),
        end: Some(handle(Handle::Left, 13., end)),
    })));
    assert_eq!(paint(&mut runtime), [(RIGHT, 12.), (LEFT, 13.)]);
    assert_eq!(
        runtime
            .tree()
            .element_with_key(&"non-editor overlay host".into()),
        Some(host)
    );
    assert!(overlay.dispose());
    assert_eq!(paint(&mut runtime), []);
    assert!(!overlay.show_handles());
}

#[test]
#[cfg(debug_assertions)]
fn standalone_selection_overlay_reports_one_create_and_dispose() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use std::{cell::RefCell, rc::Rc};

    let events = Rc::new(RefCell::new(Vec::new()));
    let capture = events.clone();
    let _listener = MemoryAllocations::current().add_listener(move |notice| {
        if notice.library == "widgets" && notice.class_name == "SelectionOverlay" {
            capture.borrow_mut().push(notice);
        }
    });
    let overlay = SelectionOverlay::new();
    assert_eq!(events.borrow().len(), 1);
    assert!(overlay.dispose());
    assert!(!overlay.dispose());
    drop(overlay);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
}

#[test]
fn standalone_handle_drag_callbacks_keep_logical_endpoint_and_global_positions() {
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, time::Instant};
    use incular_widgets::{
        RawPointerEvent, SelectionOverlayDrag, SelectionOverlayEndpoint as Endpoint,
    };
    use std::{cell::RefCell, rc::Rc, time::Duration};

    let overlay = SelectionOverlay::new();
    let start = Offset::new(26., 90.);
    let end = Offset::new(120., 210.);
    let geometry = TextSelectionHandles {
        start: handle(Handle::Left, 10., start),
        end: Some(handle(Handle::Right, 11., end)),
    };
    overlay.set_handles(Some(geometry));
    let trace = Rc::new(RefCell::new(Vec::new()));
    let history = trace.clone();
    let controls = SelectionOverlayControls::new(|_, handle| {
        let color = if handle.handle_type == Handle::Left {
            LEFT
        } else {
            RIGHT
        };
        Widget::box_(Size::new(10., handle.line_height), color)
    })
    .handle_layout(|handle| {
        TextSelectionHandleLayout::new(Size::new(10., handle.line_height), Offset::ZERO)
    })
    .on_handle_drag(move |endpoint, event| {
        let (kind, position) = match event {
            SelectionOverlayDrag::Start(details) => ("start", details.global_position),
            SelectionOverlayDrag::Update(details) => ("update", details.global_position),
            SelectionOverlayDrag::End(details) => ("end", details.global_position),
        };
        history.borrow_mut().push((endpoint, kind, position));
    });
    let mut runtime = Runtime::new(overlay.host(SizedBox::square(20.), controls)).unwrap();
    assert_eq!(paint(&mut runtime), []);
    overlay.show_handles();
    assert_eq!(paint(&mut runtime), [(LEFT, 10.), (RIGHT, 11.)]);
    assert!(trace.borrow().is_empty());
    let base = Instant::now();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let mut pointer = |phase, position, at, id| {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            id,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            position,
            phase,
            at,
        ));
        runtime.run_frame_at(bounds, at).unwrap();
    };
    let destination = Offset::new(20., 20.);
    for (index, (endpoint, center)) in [
        (Endpoint::Start, start + Offset::new(5., 5.)),
        (Endpoint::End, end + Offset::new(5., 5.5)),
    ]
    .into_iter()
    .enumerate()
    {
        let time = base + Duration::from_secs(index as u64);
        let id = index as u64 + 1;
        pointer(PointerPhase::Down, center, time, id);
        assert_eq!(trace.borrow().last(), Some(&(endpoint, "start", center)));
        pointer(
            PointerPhase::Move,
            destination,
            time + Duration::from_millis(220),
            id,
        );
        assert_eq!(
            trace.borrow().last(),
            Some(&(endpoint, "update", destination))
        );
        pointer(
            PointerPhase::Up,
            destination,
            time + Duration::from_millis(240),
            id,
        );
        assert_eq!(trace.borrow().last(), Some(&(endpoint, "end", destination)));
    }
    assert_eq!(trace.borrow().len(), 6);
}

#[test]
#[cfg(debug_assertions)]
fn the_embedded_text_selection_overlay_lives_until_the_editor_is_unmounted() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use incular_text::TextEditingController;
    use incular_widgets::EditableText;
    use std::{cell::RefCell, rc::Rc};

    let events = Rc::new(RefCell::new(Vec::new()));
    let capture = events.clone();
    let _listener = MemoryAllocations::current().add_listener(move |notice| {
        if notice.library == "widgets" && notice.class_name == "TextSelectionOverlay" {
            capture.borrow_mut().push(notice);
        }
    });

    let controller = TextEditingController::with_text("mounted editor");
    let view = |text: Option<&str>| {
        let child = if let Some(text) = text {
            Widget::from(
                EditableText::new(controller.clone())
                    .text_direction(TextDirection::Ltr)
                    .placeholder(text)
                    .selection_handle_builder(|_, _| SizedBox::square(10.).into()),
            )
        } else {
            SizedBox::shrink().into()
        };
        incular_widgets::Center::new(child).into()
    };
    let mut runtime = Runtime::new(view(Some("old"))).unwrap();
    paint(&mut runtime);
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(events.borrow()[0].kind, ObjectEventKind::Created);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, view(Some("new"))).unwrap();
    paint(&mut runtime);
    assert_eq!(
        events.borrow().len(),
        1,
        "ordinary editor updates retain the allocation"
    );

    runtime.schedule_update(root, view(None)).unwrap();
    paint(&mut runtime);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
}

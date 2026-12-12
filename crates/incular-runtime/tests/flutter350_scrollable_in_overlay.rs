//! A real scroll position can acquire layout only after an overlay is revealed.

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_navigation::{Overlay, OverlayEntry};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, Row, ScrollController, SingleChildScrollView, Text, Widget};

#[test]
fn an_offstage_maintained_scroller_gets_its_first_layout_when_revealed() {
    let overlay = Overlay::new();
    let controller = ScrollController::new();
    let lower = OverlayEntry::from_builder({
        let controller = controller.clone();
        move |_| {
            Widget::from(
                SingleChildScrollView::new(Row::new([Text::new("Main")]))
                    .scroll_direction(Axis::Horizontal)
                    .controller(controller.clone()),
            )
            .with_key("covered-scroll")
        }
    });
    let upper = OverlayEntry::from_builder(|_| Text::new("number2").into());
    for entry in [&lower, &upper] {
        entry.set_maintain_state(true);
        entry.set_opaque(true);
        overlay.insert(entry.clone());
    }
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, overlay.host()).into()).unwrap();
    let mut time = Instant::now();
    let frame = |runtime: &mut Runtime, time: &mut Instant| {
        *time += std::time::Duration::from_millis(16);
        runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), *time)
            .unwrap();
        runtime.tree().verify_invariants().unwrap();
    };
    let label_visible = |runtime: &Runtime, label: &str| {
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| !node.state.hidden && node.label.as_deref() == Some(label))
    };
    frame(&mut runtime, &mut time);
    assert!(lower.mounted() && upper.mounted());
    assert!(label_visible(&runtime, "number2"));
    assert!(!label_visible(&runtime, "Main"));
    assert_eq!(controller.attachment_id(), None);

    upper.try_remove().unwrap();
    frame(&mut runtime, &mut time);
    assert!(lower.mounted() && !upper.mounted());
    assert!(label_visible(&runtime, "Main"));
    assert!(!label_visible(&runtime, "number2"));
    assert!(controller.attachment_id().is_some());
    assert_eq!(controller.offset(), 0.);
    let scroller = runtime
        .tree()
        .element_with_key(&"covered-scroll".into())
        .unwrap();
    assert_eq!(
        runtime.tree().element_layout_size(scroller),
        Some(Size::new(800., 600.))
    );

    lower.try_remove().unwrap();
    frame(&mut runtime, &mut time);
    assert!(!lower.mounted());
    assert_eq!(controller.attachment_id(), None);
    upper.try_dispose().unwrap();
    lower.try_dispose().unwrap();
}

#[test]
fn discarding_a_never_laid_out_scrollable_does_not_leak_events_into_a_new_attachment() {
    use incular_widgets::{ScrollNotificationType, SizedBox};
    use std::{cell::RefCell, rc::Rc};

    let overlay = Overlay::new();
    let controller = ScrollController::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let _listener = controller.add_listener({
        let events = events.clone();
        move |event| {
            events.borrow_mut().push(event.kind);
            false
        }
    });
    let make_scrollable = || {
        OverlayEntry::from_builder({
            let controller = controller.clone();
            move |_| {
                SingleChildScrollView::new(SizedBox::new().height(1200.))
                    .controller(controller.clone())
                    .into()
            }
        })
    };
    let hidden = make_scrollable();
    hidden.set_maintain_state(true);
    let foreground = OverlayEntry::from_builder(|_| Text::new("visible").into());
    foreground.set_opaque(true);
    overlay.insert(hidden.clone());
    overlay.insert(foreground.clone());

    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, overlay.host()).into()).unwrap();
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                now + std::time::Duration::from_millis(millis),
            )
            .unwrap();
        runtime.tree().verify_invariants().unwrap();
    };
    frame(&mut runtime, 0);
    assert!(hidden.mounted() && foreground.mounted());
    assert!(!controller.has_clients());
    assert!(events.borrow().is_empty());
    hidden.try_remove().unwrap();
    frame(&mut runtime, 16);
    hidden.try_dispose().unwrap();
    assert!(!hidden.mounted() && foreground.mounted());
    assert!(!controller.has_clients());
    assert!(events.borrow().is_empty());

    let replacement = make_scrollable();
    overlay.insert(replacement.clone());
    frame(&mut runtime, 32);
    assert!(replacement.mounted() && controller.has_clients());
    assert_eq!(controller.offset(), 0.);
    assert_eq!(*events.borrow(), [ScrollNotificationType::Metrics]);
    events.borrow_mut().clear();
    assert!(controller.jump_to(60.));
    assert_eq!(controller.offset(), 60.);
    assert_eq!(
        *events.borrow(),
        [
            ScrollNotificationType::Start,
            ScrollNotificationType::Update,
            ScrollNotificationType::End
        ],
    );
}

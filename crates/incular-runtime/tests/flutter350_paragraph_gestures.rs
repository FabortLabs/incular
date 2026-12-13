//! Accessibility actions on literal RenderParagraph spans.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticNodeId, SemanticRole};
use incular_text::{RichText, TextSpan, TextSpanGesture, TextSpanGestureKind};
use incular_widgets::{RichParagraph, Widget};

fn viewport() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn paragraph(span: TextSpan, direction: TextDirection) -> Widget {
    Widget::from(RichParagraph::new(RichText::new(span)).text_direction(direction))
        .with_key("literal-paragraph")
}

fn action(kind: TextSpanGestureKind, count: &Arc<AtomicUsize>) -> TextSpanGesture {
    let count = Arc::clone(count);
    TextSpanGesture::new(kind, move || {
        count.fetch_add(1, Relaxed);
    })
}

fn children(rt: &Runtime) -> Vec<SemanticNodeId> {
    let graph = rt.tree().semantics();
    let [paragraph] = graph.roots() else {
        panic!("expected one mounted paragraph");
    };
    graph.node(*paragraph).unwrap().children.clone()
}

#[test]
fn literal_tap_long_press_and_double_tap_expose_only_the_supported_semantic_actions() {
    const ROOT: &str =
        "I polished up that handle so carefullee\nThat now I am the Ruler of the Queen's Navee!";
    let counts = [(); 3].map(|_| Arc::new(AtomicUsize::new(0)));
    let span = TextSpan::new(ROOT)
        .child(TextSpan::new("one").recognizer(action(TextSpanGestureKind::Tap, &counts[0])))
        .child(TextSpan::new("two").recognizer(action(TextSpanGestureKind::LongPress, &counts[1])))
        .child(
            TextSpan::new("three").recognizer(action(TextSpanGestureKind::DoubleTap, &counts[2])),
        );
    let mut rt = Runtime::new(paragraph(span, TextDirection::Rtl)).unwrap();
    rt.set_platform_semantics_enabled(true);
    rt.run_frame(viewport()).unwrap();

    let nodes = children(&rt);
    let [plain, tap, long, double] = nodes.as_slice() else {
        panic!("expected one plain and three separately actionable spans, got {nodes:?}");
    };
    for (id, text, role, actions) in [
        (*plain, ROOT, SemanticRole::Text, &[][..]),
        (
            *tap,
            "one",
            SemanticRole::Link,
            &[SemanticActionKind::Activate],
        ),
        (
            *long,
            "two",
            SemanticRole::Text,
            &[SemanticActionKind::LongPress],
        ),
        (
            *double,
            "three",
            SemanticRole::Link,
            &[SemanticActionKind::Activate],
        ),
    ] {
        let node = rt.tree().semantics().node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some(text));
        assert_eq!(node.role, role);
        assert_eq!(node.actions, actions);
    }
    assert!(!rt.dispatch_semantic_action(*plain, SemanticAction::Activate));
    assert!(!rt.dispatch_semantic_action(*long, SemanticAction::Activate));
    let bounds = rt.tree().semantics().node(*tap).unwrap().bounds;
    let center =
        bounds.origin + incular_core::Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    assert!(rt.dispatch_semantic_action_at(center, SemanticAction::Activate));
    assert!(rt.dispatch_semantic_action(*long, SemanticAction::LongPress));
    assert!(rt.dispatch_semantic_action(*double, SemanticAction::Activate));
    assert_eq!(
        counts.each_ref().map(|count| count.load(Relaxed)),
        [1, 1, 1]
    );
}

#[test]
fn replacing_only_the_recognizer_updates_the_live_action_without_relayout() {
    let tap = Arc::new(AtomicUsize::new(0));
    let long = Arc::new(AtomicUsize::new(0));
    let scene = |kind, count| {
        paragraph(
            TextSpan::new("How are you \n").recognizer(action(kind, count)),
            TextDirection::Ltr,
        )
    };
    let mut rt = Runtime::new(scene(TextSpanGestureKind::Tap, &tap)).unwrap();
    rt.set_platform_semantics_enabled(true);
    rt.run_frame(viewport()).unwrap();
    let [original] = children(&rt).try_into().unwrap();
    assert!(rt.dispatch_semantic_action(original, SemanticAction::Activate));
    assert!(!rt.dispatch_semantic_action(original, SemanticAction::LongPress));
    let tree = rt.tree();
    let root = tree.root().unwrap();
    let render = tree.render_id(root).unwrap();
    let before = tree.diagnostics().layouts;
    let semantics_revision = tree.semantics().revision();
    let layout = tree.text_layout(render).unwrap();
    let clusters = layout.lines[0].clusters.clone();
    let [(left, right)] = layout.lines[0].selection_spans(0, 1)[..] else {
        unreachable!()
    };
    let position = incular_core::Offset::new((left + right) / 2., layout.lines[0].height / 2.);
    let pointer = |phase| incular_core::InputEvent::Pointer { phase, position };
    let _ = rt.handle_input(pointer(incular_core::PointerPhase::Down));

    rt.schedule_update(root, scene(TextSpanGestureKind::LongPress, &long))
        .unwrap();
    rt.run_frame(viewport()).unwrap();
    let tree = rt.tree();
    let [current] = children(&rt).try_into().unwrap();
    assert_eq!(current, original);
    assert_eq!(
        tree.semantics().node(current).unwrap().actions,
        [SemanticActionKind::LongPress]
    );
    assert_eq!(tree.diagnostics().layouts, before);
    assert_eq!(tree.semantics().revision(), semantics_revision + 1);
    assert!(Arc::ptr_eq(
        &clusters,
        &tree.text_layout(render).unwrap().lines[0].clusters
    ));
    let _ = rt.handle_input(pointer(incular_core::PointerPhase::Up));
    assert!(!rt.dispatch_semantic_action(current, SemanticAction::Activate));
    assert!(rt.dispatch_semantic_action(current, SemanticAction::LongPress));
    assert_eq!(tap.load(Relaxed), 1);
    assert_eq!(long.load(Relaxed), 1);
}

#[test]
fn actual_primary_gestures_follow_the_literal_glyph_under_each_press() {
    use incular_core::{
        InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
        time::{Duration, Instant},
    };

    let counts = [(); 4].map(|_| Arc::new(AtomicUsize::new(0)));
    use incular_widgets::MouseCursor;
    let span = TextSpan::new("plain ")
        .child(
            TextSpan::new("Tap ")
                .on_enter(|_| {})
                .recognizer(action(TextSpanGestureKind::Tap, &counts[0])),
        )
        .child(
            TextSpan::new("Hold ")
                .mouse_cursor(MouseCursor::Crosshair)
                .recognizer(action(TextSpanGestureKind::LongPress, &counts[1])),
        )
        .child(
            TextSpan::new("Double ").recognizer(action(TextSpanGestureKind::DoubleTap, &counts[2])),
        )
        .child(
            TextSpan::new("Other").recognizer(action(TextSpanGestureKind::DoubleTap, &counts[3])),
        );
    let mut rt = Runtime::new(paragraph(span, TextDirection::Ltr)).unwrap();
    let started = Instant::now();
    rt.run_frame_at(viewport(), started).unwrap();
    let tree = rt.tree();
    let label = tree.root().unwrap();
    let (transform, _) = tree.element_geometry(label).unwrap();
    let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
    let point = |byte| {
        let line = &layout.lines[0];
        let [(left, right)] = line.selection_spans(byte, byte + 1)[..] else {
            panic!("fixture needs one glyph");
        };
        transform.transform_point(Offset::new(
            (left + right) / 2.,
            line.top + line.height / 2.,
        ))
    };
    let [plain, tap, hold, double, other] = [1, 6, 10, 15, 22].map(point);
    assert_eq!(tree.mouse_cursor_at(plain), MouseCursor::Defer);
    assert_eq!(tree.mouse_cursor_at(tap), MouseCursor::Click);
    assert_eq!(tree.mouse_cursor_at(hold), MouseCursor::Crosshair);
    let send = |rt: &mut Runtime, pointer, phase, position, millis| {
        let _ = rt.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 1,
                phase,
                position,
                kind: PointerDeviceKind::Mouse,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
            },
            started + Duration::from_millis(millis),
        );
    };
    let click = |rt: &mut Runtime, pointer, position, time| {
        send(rt, pointer, PointerPhase::Down, position, time);
        send(rt, pointer, PointerPhase::Up, position, time + 12);
    };

    click(&mut rt, 1, plain, 10);
    assert_eq!(
        counts.each_ref().map(|count| count.load(Relaxed)),
        [0, 0, 0, 0]
    );
    click(&mut rt, 2, tap, 40);
    send(&mut rt, 3, PointerPhase::Down, hold, 90);
    rt.run_frame_at(viewport(), started + Duration::from_millis(650))
        .unwrap();
    send(&mut rt, 3, PointerPhase::Up, hold, 680);
    assert_eq!(
        counts.each_ref().map(|count| count.load(Relaxed)),
        [1, 1, 0, 0]
    );

    click(&mut rt, 4, double, 750);
    click(&mut rt, 5, other, 815);
    assert_eq!(
        counts.each_ref().map(|count| count.load(Relaxed)),
        [1, 1, 0, 0]
    );
    click(&mut rt, 6, double, 1_200);
    click(&mut rt, 7, double, 1_270);
    assert_eq!(
        counts.each_ref().map(|count| count.load(Relaxed)),
        [1, 1, 1, 0]
    );
}

#[test]
fn ignoring_pointer_masks_span_actions_but_keeps_the_spoken_label() {
    use incular_widgets::IgnorePointer;
    let calls = Arc::new(AtomicUsize::new(0));
    let span = TextSpan::new("care").recognizer(action(TextSpanGestureKind::Tap, &calls));
    let scene = |ignoring| {
        Widget::from(
            IgnorePointer::new(paragraph(span.clone(), TextDirection::Ltr)).ignoring(ignoring),
        )
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime.run_frame(viewport()).unwrap();
    let label = |runtime: &Runtime| {
        runtime
            .tree()
            .semantics()
            .iter()
            .find_map(|(id, node)| {
                (node.label.as_deref() == Some("care")).then_some((
                    id,
                    node.actions.clone(),
                    node.state.blocked_user_actions,
                ))
            })
            .unwrap()
    };
    let (old, actions, blocked) = label(&runtime);
    assert!(blocked.is_empty());
    assert_eq!(actions, [SemanticActionKind::Activate]);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    runtime.run_frame(viewport()).unwrap();
    let (current, actions, blocked) = label(&runtime);
    assert!(blocked.contains(SemanticActionKind::Activate));
    assert!(
        actions.is_empty(),
        "the label is still announced but not actionable"
    );
    assert!(!runtime.dispatch_semantic_action(old, SemanticAction::Activate));
    assert!(!runtime.dispatch_semantic_action(current, SemanticAction::Activate));
    assert_eq!(calls.load(Relaxed), 0);
    runtime.schedule_update(root, scene(false)).unwrap();
    runtime.run_frame(viewport()).unwrap();
    let (restored, actions, blocked) = label(&runtime);
    assert!(blocked.is_empty());
    assert_eq!(actions, [SemanticActionKind::Activate]);
    assert!(runtime.dispatch_semantic_action(restored, SemanticAction::Activate));
    assert_eq!(calls.load(Relaxed), 1);
}

#[test]
fn a_selectable_link_activates_on_click_but_yields_a_mouse_drag_to_text_selection() {
    use incular_config::{Alignment, TargetPlatform};
    use incular_core::{
        InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
        time::{Duration, Instant},
    };
    use incular_text::{TextSelection, TextStyle};
    use incular_widgets::{Align, SelectableRegion, SelectionAreaController};

    let activations = Arc::new(AtomicUsize::new(0));
    let controller = SelectionAreaController::new();
    let span = TextSpan::empty()
        .style(TextStyle::new().font_size(48.))
        .child(TextSpan::new("link").recognizer(action(TextSpanGestureKind::Tap, &activations)))
        .child(TextSpan::new(" other words"));
    let widget = Align::new(
        Alignment::CENTER,
        SelectableRegion::new(paragraph(span, TextDirection::Ltr)).controller(controller.clone()),
    );
    let mut rt = Runtime::new(widget.into()).unwrap();
    rt.set_text_target_platform(TargetPlatform::Android);
    let started = Instant::now();
    rt.run_frame_at(viewport(), started).unwrap();
    let tree = rt.tree();
    let label = tree.element_with_key(&"literal-paragraph".into()).unwrap();
    let (transform, _) = tree.element_geometry(label).unwrap();
    let layout = tree.text_layout(tree.render_id(label).unwrap()).unwrap();
    let at = |byte| {
        let line = &layout.lines[0];
        let [(left, _)] = line.selection_spans(byte, byte + 1)[..] else {
            unreachable!()
        };
        transform.transform_point(Offset::new(left + 1., line.top + line.height / 2.))
    };
    let (from, to) = (at(1), at(10));
    let send = |rt: &mut Runtime, pointer, phase, position, millis| {
        let _ = rt.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 1,
                phase,
                position,
                kind: PointerDeviceKind::Mouse,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
            },
            started + Duration::from_millis(millis),
        );
    };
    send(&mut rt, 1, PointerPhase::Down, from, 10);
    send(&mut rt, 1, PointerPhase::Up, from, 30);
    assert_eq!(activations.load(Relaxed), 1);
    assert!(
        controller.selection().range.is_none(),
        "a link click does not change selection"
    );

    send(&mut rt, 2, PointerPhase::Down, from, 400);
    send(&mut rt, 2, PointerPhase::Move, to, 420);
    send(&mut rt, 2, PointerPhase::Up, to, 440);
    assert_eq!(activations.load(Relaxed), 1);
    assert_eq!(controller.selected_text(), "ink other");
    assert_eq!(
        rt.tree().retained_paragraph_selections(label),
        [TextSelection::new(1, 10)]
    );
}

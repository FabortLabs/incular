//! Passive recognizers split semantics without exposing nonexistent actions.
use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticRole, StringAttribute};
use incular_text::{RichText, TextSpan, TextSpanGesture, TextSpanGestureKind};
use incular_widgets::{GestureDetector, RichParagraph, SizedBox, Widget, WidgetSpan};

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn passive(text: &str, kind: TextSpanGestureKind) -> TextSpan {
    TextSpan::new(text).recognizer(TextSpanGesture::without_handler(kind))
}

fn paragraph(span: TextSpan, placeholder: bool) -> Widget {
    let mut paragraph = RichParagraph::new(RichText::new(span)).text_direction(TextDirection::Ltr);
    if placeholder {
        paragraph = paragraph.child(7, SizedBox::shrink());
    }
    Widget::from(paragraph).with_key("passive paragraph")
}

#[test]
fn three_passive_recognizers_keep_literal_labels_without_claiming_accessibility_actions() {
    let root = TextSpan::new("root")
        .child(passive("one", TextSpanGestureKind::Tap))
        .child(passive("two", TextSpanGestureKind::LongPress))
        .child(passive("three", TextSpanGestureKind::DoubleTap));
    let mut runtime = Runtime::new(paragraph(root, false)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime.run_frame(bounds()).unwrap();
    let graph = runtime.tree().semantics();
    let [root] = graph.roots() else {
        panic!("expected one paragraph")
    };
    let ids = graph.node(*root).unwrap().children.clone();
    assert_eq!(ids.len(), 4);
    for (id, label) in ids.into_iter().zip(["root", "one", "two", "three"]) {
        let node = runtime.tree().semantics().node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some(label));
        assert_eq!(node.role, SemanticRole::Text);
        assert!(node.actions.is_empty());
        assert!(!runtime.dispatch_semantic_action(id, SemanticAction::Activate));
        assert!(!runtime.dispatch_semantic_action(id, SemanticAction::LongPress));
    }
}

#[test]
fn inherited_locale_and_spellout_survive_passive_fragments_and_a_zero_size_inline_widget() {
    for locale in [true, false] {
        let root = TextSpan::new("root");
        let root = if locale {
            root.locale("es-MX".parse().unwrap())
        } else {
            root.spell_out(true)
        };
        let root = root
            .child(passive("one", TextSpanGestureKind::Tap))
            .child(WidgetSpan::new(7))
            .child(passive("three", TextSpanGestureKind::DoubleTap));
        let mut runtime = Runtime::new(paragraph(root, true)).unwrap();
        runtime.set_platform_semantics_enabled(true);
        runtime.run_frame(bounds()).unwrap();
        let graph = runtime.tree().semantics();
        let [root] = graph.roots() else {
            panic!("expected one paragraph")
        };
        let ids = &graph.node(*root).unwrap().children;
        let children: Vec<_> = ids
            .iter()
            .filter_map(|id| graph.node(*id))
            .filter(|node| node.label.is_some())
            .collect();
        assert_eq!(children.len(), 3);
        for (node, label) in children.into_iter().zip(["root", "one", "three"]) {
            let units = label.encode_utf16().count();
            let expected = if locale {
                StringAttribute::locale(0..units, "es-MX")
            } else {
                StringAttribute::spell_out(0..units)
            };
            assert_eq!(node.label.as_deref(), Some(label));
            assert_eq!(
                node.state.text_attributes.as_ref().unwrap().label,
                [expected]
            );
            assert!(node.actions.is_empty());
        }
    }
}

#[test]
fn a_passive_tap_recognizer_leaves_its_ancestors_tap_available() {
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let child = paragraph(passive("one", TextSpanGestureKind::Tap), false);
    let outer = GestureDetector::new(child).on_tap({
        let count = count.clone();
        move || count.set(count.get() + 1)
    });
    let mut runtime = Runtime::new(outer.into()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let tree = runtime.tree();
    let id = tree.element_with_key(&"passive paragraph".into()).unwrap();
    let render = tree.render_id(id).unwrap();
    let layout = tree.text_layout(render).unwrap();
    let [(left, right)] = layout.lines[0].selection_spans(0, 1)[..] else {
        panic!("an actual laid-out grapheme is required")
    };
    let rect = tree.element_bounds(id).unwrap();
    let position = rect.origin + Offset::new((left + right) / 2., layout.lines[0].height / 2.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    assert_eq!(count.get(), 1);
}

#[test]
fn hyperlink_taps_go_only_to_the_run_hit_by_the_pointer() {
    use std::sync::{Arc, Mutex};

    let taps = Arc::new(Mutex::new(Vec::new()));
    let link = |text, tag| {
        let taps = taps.clone();
        TextSpan::new(text).recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, move || {
            taps.lock().unwrap().push(tag);
        }))
    };
    let span = TextSpan::new("")
        .child(link("xxxxxxxx", "left"))
        .child(TextSpan::new("yyyyyyyy"))
        .child(link("zzzzzzzzz", "right"));
    let mut runtime =
        Runtime::new(incular_widgets::Center::new(paragraph(span, false)).into()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let id = runtime
        .tree()
        .element_with_key(&"passive paragraph".into())
        .unwrap();
    let rect = runtime.tree().element_bounds(id).unwrap();
    let tap = |runtime: &mut Runtime, x| {
        let position = rect.origin + Offset::new(x, 2.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
        }
    };
    assert!(taps.lock().unwrap().is_empty());
    for (x, expected) in [(2., "left"), (30., "left"), (rect.size.width - 2., "right")] {
        tap(&mut runtime, x);
        assert_eq!(
            std::mem::take(&mut *taps.lock().unwrap()),
            [expected],
            "tap at paragraph x={x}"
        );
    }
    let render = runtime.tree().render_id(id).unwrap();
    let line = &runtime.tree().text_layout(render).unwrap().lines[0];
    let [(left, right)] = line.selection_spans(10, 11)[..] else {
        panic!("the center plain run must have a measurable glyph");
    };
    tap(&mut runtime, (left + right) / 2.);
    tap(&mut runtime, rect.size.width + 2.);
    assert!(taps.lock().unwrap().is_empty());
}

#[test]
fn rich_text_semantic_ids_keep_surviving_spans_and_retire_removed_spans() {
    use incular_semantics::SemanticNodeId;
    use incular_widgets::{Directionality, Text};
    use std::collections::BTreeMap;

    let run = |text| {
        TextSpan::new(text).recognizer(TextSpanGesture::new(TextSpanGestureKind::Tap, || {}))
    };
    let scene = |last| {
        let mut span = run("Hallo ").child(run("Welt "));
        if last {
            span = span.child(run("!!!"));
        }
        Directionality::new(
            TextDirection::Ltr,
            Widget::from(Text::rich(span)).with_key("semantic text"),
        )
        .into()
    };
    let snapshot = |runtime: &Runtime| {
        let graph = runtime.tree().semantics();
        let [root] = graph.roots() else {
            panic!("one retained rich-text semantic root is required");
        };
        let children = graph
            .node(*root)
            .unwrap()
            .children
            .iter()
            .map(|&id| (graph.node(id).unwrap().label.clone().unwrap(), id))
            .collect::<BTreeMap<String, SemanticNodeId>>();
        (*root, children)
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime.run_frame(bounds()).unwrap();
    let widget_root = runtime.tree().root().unwrap();
    let text = runtime
        .tree()
        .element_with_key(&"semantic text".into())
        .unwrap();
    let render = runtime.tree().render_id(text).unwrap();
    let first = snapshot(&runtime);
    assert_eq!(first.1.len(), 3);
    let mut projection = incular_accessibility::AccessKitProjection::new();
    projection.activate();
    assert!(projection.sync(runtime.tree().semantics(), 3.).is_some());
    assert_eq!(projection.native_node_id(first.0), Some(1));
    for (label, native_id) in [("Hallo ", 2), ("Welt ", 3), ("!!!", 4)] {
        assert_eq!(projection.native_node_id(first.1[label]), Some(native_id));
    }

    assert!(runtime.tree_mut().mark_needs_semantics_update(render));
    runtime.run_frame(bounds()).unwrap();
    assert_eq!(snapshot(&runtime), first);
    assert!(projection.sync(runtime.tree().semantics(), 3.).is_none());

    runtime.schedule_update(widget_root, scene(false)).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let removed = snapshot(&runtime);
    assert_eq!(removed.0, first.0);
    assert_eq!(removed.1.len(), 2);
    assert!(!removed.1.contains_key("!!!"));
    assert!(runtime.tree().semantics().node(first.1["!!!"]).is_none());
    assert!(projection.sync(runtime.tree().semantics(), 3.).is_some());
    assert_eq!(projection.native_node_id(first.1["!!!"]), None);
    for key in ["Hallo ", "Welt "] {
        assert_eq!(removed.1[key], first.1[key]);
    }

    runtime.schedule_update(widget_root, scene(true)).unwrap();
    runtime.run_frame(bounds()).unwrap();
    let returned = snapshot(&runtime);
    assert_eq!(returned.0, first.0);
    assert_eq!(returned.1.len(), 3);
    for key in ["Hallo ", "Welt "] {
        assert_eq!(returned.1[key], first.1[key]);
    }
    assert_ne!(returned.1["!!!"], first.1["!!!"]);
    assert!(projection.sync(runtime.tree().semantics(), 3.).is_some());
    assert_eq!(projection.native_node_id(returned.0), Some(1));
    assert_eq!(projection.native_node_id(returned.1["Hallo "]), Some(2));
    assert_eq!(projection.native_node_id(returned.1["Welt "]), Some(3));
    let reissued = projection.native_node_id(returned.1["!!!"]).unwrap();
    assert_ne!(reissued, 4);
}

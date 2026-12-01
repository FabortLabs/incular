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

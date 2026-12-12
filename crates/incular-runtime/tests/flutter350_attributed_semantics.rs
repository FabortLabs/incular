use incular_accessibility::MobileAccessibilityProjection;
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_semantics::{AttributedString, SemanticTextAttributes, StringAttribute};
use incular_widgets::{
    Directionality, MergeSemantics, Padding, Placeholder, Semantics, SizedBox, Widget,
};

fn annotated(value: &str, attribute: StringAttribute) -> AttributedString {
    AttributedString::try_with_attributes(value, [attribute]).unwrap()
}

#[test]
fn typed_label_value_and_hint_keep_attributes_in_each_retained_mobile_field() {
    let label = StringAttribute::spell_out(0..5);
    let value = StringAttribute::locale(0..5, "en-MX");
    let hint = StringAttribute::spell_out(1..2);
    let props = Semantics::new(Placeholder::new())
        .label("initial label")
        .value("initial value")
        .hint("initial hint")
        .attributed_label(annotated("label", label.clone()))
        .attributed_value(annotated("value", value.clone()))
        .attributed_hint(annotated("hint", hint.clone()));
    let explicit = props.explicit().unwrap();
    assert_eq!(explicit.label.as_deref(), Some("label"));
    assert_eq!(explicit.value.as_deref(), Some("value"));
    assert_eq!(explicit.description.as_deref(), Some("hint"));
    let expected = SemanticTextAttributes {
        label: vec![label],
        value: vec![value],
        hint: vec![hint],
        ..Default::default()
    };
    assert_eq!(explicit.state.text_attributes.as_deref(), Some(&expected));
    let intermediate = props.clone().label("plain label").explicit().unwrap();
    let attrs = intermediate.state.text_attributes.as_ref().unwrap();
    assert!(attrs.label.is_empty());
    assert_eq!(attrs.value, expected.value);
    assert_eq!(attrs.hint, expected.hint);
    let replacement = String::from("plain from a borrowed String");
    let typed = Semantics::builder()
        .label(&replacement)
        .value(annotated("label", StringAttribute::spell_out(0..5)))
        .build();
    let typed = typed.explicit().unwrap();
    assert_eq!(typed.label.as_deref(), Some(replacement.as_str()));
    assert_eq!(
        typed.state.text_attributes.as_ref().unwrap().value,
        [StringAttribute::spell_out(0..5)]
    );

    let mut runtime = Runtime::new(props.clone().into()).unwrap();
    let constraints = Constraints::tight(Size::new(100., 100.));
    runtime.run_frame(constraints).unwrap();
    let mut mobile = MobileAccessibilityProjection::new();
    let initial = mobile.sync(runtime.tree().semantics()).unwrap();
    let native = initial
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("label"))
        .unwrap();
    assert_eq!(native.semantic.value.as_deref(), Some("value"));
    assert_eq!(native.semantic.description.as_deref(), Some("hint"));
    assert_eq!(
        native.semantic.state.text_attributes.as_deref(),
        Some(&expected)
    );

    let root = runtime.tree().root().unwrap();
    let plain = props
        .label("plain label")
        .value("plain value")
        .hint("plain hint");
    let explicit = plain.explicit().unwrap();
    assert!(explicit.state.text_attributes.is_none());
    runtime.tree_mut().update(root, plain.into()).unwrap();
    runtime.run_frame(constraints).unwrap();
    let update = mobile.sync(runtime.tree().semantics()).unwrap();
    assert_eq!(update.nodes.len(), 1);
    assert_eq!(update.nodes[0].native_id, native.native_id);
    assert_eq!(
        update.nodes[0].semantic.label.as_deref(),
        Some("plain label")
    );
    assert_eq!(
        update.nodes[0].semantic.value.as_deref(),
        Some("plain value")
    );
    assert_eq!(
        update.nodes[0].semantic.description.as_deref(),
        Some("plain hint")
    );
    assert!(update.nodes[0].semantic.state.text_attributes.is_none());
}

#[test]
fn merged_label_offsets_count_newlines_direction_marks_and_utf16() {
    let scene = |direction| -> Widget {
        let inner = Semantics::new(SizedBox::square(10.))
            .attributed_label(annotated("مرحبا", StringAttribute::locale(0..2, "ar")))
            .text_direction(direction)
            .container(true);
        Directionality::new(
            TextDirection::Ltr,
            MergeSemantics::new(Semantics::new(Padding::zero(inner)).label("😀")),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(TextDirection::Rtl)).unwrap();
    let constraints = Constraints::tight(Size::new(100., 100.));
    runtime.run_frame(constraints).unwrap();
    let mut mobile = MobileAccessibilityProjection::new();
    let initial = mobile.sync(runtime.tree().semantics()).unwrap();
    assert_eq!(initial.nodes.len(), 1);
    let node = &initial.nodes[0];
    assert_eq!(
        node.semantic.label.as_deref(),
        Some("😀\n\u{202b}مرحبا\u{202c}")
    );
    assert_eq!(
        node.semantic.state.text_attributes.as_ref().unwrap().label,
        [StringAttribute::locale(4..6, "ar")]
    );

    let root = runtime.tree().root().unwrap();
    runtime
        .tree_mut()
        .update(root, scene(TextDirection::Ltr))
        .unwrap();
    runtime.run_frame(constraints).unwrap();
    let update = mobile.sync(runtime.tree().semantics()).unwrap();
    assert_eq!(update.nodes.len(), 1);
    assert_eq!(update.nodes[0].native_id, node.native_id);
    assert_eq!(update.nodes[0].semantic.label.as_deref(), Some("😀\nمرحبا"));
    assert_eq!(
        update.nodes[0]
            .semantic
            .state
            .text_attributes
            .as_ref()
            .unwrap()
            .label,
        [StringAttribute::locale(3..5, "ar")]
    );
}

#[test]
fn attributed_alternate_values_keep_their_own_utf16_spans_and_clear_on_plain_update() {
    let up = StringAttribute::spell_out(0..2);
    let down = StringAttribute::locale(0..2, "he");
    let props = Semantics::new(Placeholder::new())
        .attributed_increased_value(annotated("😀 up", up.clone()))
        .attributed_decreased_value(annotated("אב down", down.clone()));
    let view = |semantics| Directionality::new(TextDirection::Rtl, semantics).into();
    let bounds = Constraints::tight(Size::new(800., 600.));
    for increased in [false, true] {
        let plain = Semantics::new(Placeholder::new());
        let instance = if increased {
            plain.attributed_increased_value(annotated("test value", up.clone()))
        } else {
            plain.attributed_decreased_value(annotated("test value", down.clone()))
        };
        let mut runtime = Runtime::new(view(instance)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let tree = runtime.tree().semantics();
        let [id] = tree.roots() else {
            panic!("one standalone alternate value");
        };
        let node = tree.node(*id).unwrap();
        let attrs = node.state.text_attributes.as_ref().unwrap();
        assert!(node.label.is_none() && node.value.is_none());
        assert_eq!(node.state.text_direction, Some(TextDirection::Rtl));
        if increased {
            assert_eq!(node.state.increased_value.as_deref(), Some("test value"));
            assert_eq!(attrs.increased_value, std::slice::from_ref(&up));
            assert!(attrs.decreased_value.is_empty());
        } else {
            assert_eq!(node.state.decreased_value.as_deref(), Some("test value"));
            assert_eq!(attrs.decreased_value, std::slice::from_ref(&down));
            assert!(attrs.increased_value.is_empty());
        }
    }

    let mut runtime = Runtime::new(view(props.clone())).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut retained = None;

    for (semantics, values, spans) in [
        (
            props.clone(),
            ["😀 up", "אב down"],
            [vec![up], vec![down.clone()]],
        ),
        (
            props.clone().increased_value("up"),
            ["up", "אב down"],
            [vec![], vec![down]],
        ),
        (
            props.increased_value("up").decreased_value("down"),
            ["up", "down"],
            [vec![], vec![]],
        ),
    ] {
        runtime.schedule_update(root, view(semantics)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let tree = runtime.tree().semantics();
        let [id] = tree.roots() else {
            panic!("only the alternate-value annotation");
        };
        assert_eq!(*id, *retained.get_or_insert(*id));
        let node = tree.node(*id).unwrap();
        assert!(node.label.is_none() && node.value.is_none());
        assert_eq!(node.state.text_direction, Some(TextDirection::Rtl));
        assert_eq!(node.state.increased_value.as_deref(), Some(values[0]));
        assert_eq!(node.state.decreased_value.as_deref(), Some(values[1]));
        if spans.iter().all(Vec::is_empty) {
            assert!(node.state.text_attributes.is_none());
        } else {
            let attributes = node.state.text_attributes.as_ref().unwrap();
            assert_eq!(attributes.increased_value, spans[0]);
            assert_eq!(attributes.decreased_value, spans[1]);
            assert!(attributes.label.is_empty() && attributes.value.is_empty());
        }
    }
}

#[test]
fn nested_semantics_merges_label_and_hint_with_independent_offsets() {
    fn annot(child: impl Into<Widget>) -> Semantics {
        Semantics::new(child)
            .attributed_label(annotated("label", StringAttribute::spell_out(0..5)))
            .attributed_hint(annotated("hint", StringAttribute::spell_out(1..2)))
    }
    let mut runtime = Runtime::new(
        Directionality::new(TextDirection::Ltr, annot(annot(Placeholder::new()))).into(),
    )
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let mut mobile = MobileAccessibilityProjection::new();
    let update = mobile.sync(runtime.tree().semantics()).unwrap();
    assert_eq!(update.nodes.len(), 1);
    let semantic = &update.nodes[0].semantic;
    assert_eq!(semantic.label.as_deref(), Some("label\nlabel"));
    assert_eq!(semantic.description.as_deref(), Some("hint\nhint"));
    let attributes = semantic.state.text_attributes.as_ref().unwrap();
    assert_eq!(
        attributes.label,
        [
            StringAttribute::spell_out(0..5),
            StringAttribute::spell_out(6..11)
        ]
    );
    assert_eq!(
        attributes.hint,
        [
            StringAttribute::spell_out(1..2),
            StringAttribute::spell_out(6..7)
        ]
    );
}

#[test]
fn nested_semantics_counts_unattributed_labels_in_later_speech_offsets() {
    let inner = Semantics::new(Placeholder::new())
        .attributed_label(annotated("label3", StringAttribute::spell_out(1..3)));
    let parent = Semantics::new(Semantics::new(inner).label("label2"))
        .attributed_label(annotated("label1", StringAttribute::spell_out(0..5)));
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, parent).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let mut mobile = MobileAccessibilityProjection::new();
    let update = mobile.sync(runtime.tree().semantics()).unwrap();
    assert_eq!(update.nodes.len(), 1);
    let semantic = &update.nodes[0].semantic;
    assert_eq!(semantic.label.as_deref(), Some("label1\nlabel2\nlabel3"));
    let attributes = semantic.state.text_attributes.as_ref().unwrap();
    assert_eq!(
        attributes.label,
        [
            StringAttribute::spell_out(0..5),
            StringAttribute::spell_out(15..17)
        ]
    );
}

#[test]
fn nested_semantics_recomputes_spans_without_absorbing_an_explicit_boundary() {
    let scene = |plain, boundary| {
        let mut inner = Semantics::new(Placeholder::new())
            .attributed_label(annotated("last", StringAttribute::spell_out(0..4)));
        if boundary {
            inner = inner.container(true);
        }
        Directionality::new(
            TextDirection::Ltr,
            Semantics::new(Semantics::new(inner).label(plain)).label("first"),
        )
        .into()
    };
    let constraints = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene("x", false)).unwrap();
    let mut mobile = MobileAccessibilityProjection::new();
    for (plain, expected, start) in [
        ("x", "first\nx\nlast", 8),
        ("😀 wide", "first\n😀 wide\nlast", 14),
    ] {
        let root = runtime.tree().root().unwrap();
        runtime
            .tree_mut()
            .update(root, scene(plain, false))
            .unwrap();
        runtime.run_frame(constraints).unwrap();
        let update = mobile.sync(runtime.tree().semantics()).unwrap();
        assert_eq!(update.nodes.len(), 1);
        let data = &update.nodes[0].semantic;
        assert_eq!(data.label.as_deref(), Some(expected));
        assert_eq!(
            data.state.text_attributes.as_ref().unwrap().label,
            [StringAttribute::spell_out(start..start + 4)]
        );
    }
    let root = runtime.tree().root().unwrap();
    runtime.tree_mut().update(root, scene("x", true)).unwrap();
    runtime.run_frame(constraints).unwrap();
    let update = mobile.sync(runtime.tree().semantics()).unwrap();
    assert_eq!(update.nodes.len(), 2);
    let parent = update
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("first\nx"))
        .unwrap();
    assert!(parent.semantic.state.text_attributes.is_none());
    let child = update
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("last"))
        .unwrap();
    assert_eq!(
        child.semantic.state.text_attributes.as_ref().unwrap().label,
        [StringAttribute::spell_out(0..4)]
    );
}

#[test]
fn attributed_widget_diagnostic_and_published_update_match_flutter() {
    let annotation = Semantics::new(Placeholder::new())
        .attributed_label(annotated("label", StringAttribute::spell_out(0..5)))
        .attributed_value(annotated("value", StringAttribute::locale(0..5, "en-MX")))
        .attributed_hint(annotated("hint", StringAttribute::spell_out(1..2)));
    assert_eq!(
        annotation.to_string(),
        concat!(
            "Semantics(container: false, properties: SemanticsProperties, ",
            "attributedLabel: \"label\" [SpellOutStringAttribute(TextRange(start: 0, end: 5))], ",
            "attributedValue: \"value\" [LocaleStringAttribute(TextRange(start: 0, end: 5), en-MX)], ",
            "attributedHint: \"hint\" [SpellOutStringAttribute(TextRange(start: 1, end: 2))])",
        ),
    );
    let constraints = Constraints::tight(Size::new(800., 600.));
    let scene = |child: Widget| {
        Directionality::new(
            TextDirection::Ltr,
            Semantics::new(child)
                .container(true)
                .explicit_child_nodes(true),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(Placeholder::new().into())).unwrap();
    runtime.run_frame(constraints).unwrap();
    let mut projection = MobileAccessibilityProjection::new();
    let initial = projection.sync(runtime.tree().semantics()).unwrap();
    let [root_before] = initial.nodes.as_slice() else {
        panic!("only the view's semantic root is present initially");
    };
    let application = runtime.tree().root().unwrap();
    runtime
        .schedule_update(application, scene(annotation.into()))
        .unwrap();
    runtime.run_frame(constraints).unwrap();
    let update = projection.sync(runtime.tree().semantics()).unwrap();
    let [root_id] = update.roots.as_slice() else {
        panic!("single semantic root");
    };
    assert_eq!(*root_id, root_before.native_id);
    assert_eq!(update.nodes.len(), 2);
    let root = update
        .nodes
        .iter()
        .find(|node| node.native_id == *root_id)
        .unwrap();
    let [child_id] = root.children.as_slice() else {
        panic!("one child in traversal order");
    };
    let child = update
        .nodes
        .iter()
        .find(|node| node.native_id == *child_id)
        .unwrap();
    assert!(child.children.is_empty());
    assert_eq!(child.semantic.label.as_deref(), Some("label"));
    assert_eq!(child.semantic.value.as_deref(), Some("value"));
    assert_eq!(child.semantic.description.as_deref(), Some("hint"));
    let attributes = child.semantic.state.text_attributes.as_ref().unwrap();
    assert_eq!(attributes.label, [StringAttribute::spell_out(0..5)]);
    assert_eq!(attributes.value, [StringAttribute::locale(0..5, "en-MX")]);
    assert_eq!(attributes.hint, [StringAttribute::spell_out(1..2)]);
}

#[test]
fn diagnostics_distinguish_explicit_attribution_from_plain_replacement() {
    let announcement = Semantics::new(Placeholder::new())
        .attributed_label(AttributedString::new("line 1\nline 2"))
        .attributed_hint(annotated("🦄", StringAttribute::spell_out(0..2)));
    assert!(format!("{announcement:?}").contains("attributedLabel: \"line 1\\nline 2\""));
    let updated = announcement.label("plain");
    assert!(updated.to_string().contains("label: \"plain\""));
    assert!(!updated.to_string().contains("attributedLabel"));
    assert!(updated.to_string().contains("attributedHint: \"🦄\""));
    assert_eq!(
        updated
            .explicit()
            .unwrap()
            .state
            .text_attributes
            .as_ref()
            .unwrap()
            .hint,
        [StringAttribute::spell_out(0..2)]
    );
}

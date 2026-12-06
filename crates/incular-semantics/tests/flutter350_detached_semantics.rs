use incular_core::{Offset, Rect, Size, Transform};
use incular_semantics::{
    AttributedString, DetachedSemanticNode, DetachedSemantics, SemanticsConfiguration,
    StringAttribute,
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

#[test]
fn a_null_transform_does_not_break_the_ownerless_semantics_dump() {
    let mut draft = DetachedSemantics::new();
    let first = draft
        .insert(DetachedSemanticNode::new(rect(0., 0., 5., 5.)))
        .unwrap();
    let second = draft
        .insert(DetachedSemanticNode::new(rect(5., 0., 5., 5.)))
        .unwrap();
    let root = draft
        .insert(DetachedSemanticNode::new(rect(0., 0., 10., 5.)).with_children([first, second]))
        .unwrap();
    for id in [first, second, root] {
        assert!(draft.node(id).unwrap().transform.is_none());
    }
    assert_eq!(
        draft.to_string_deep(root).unwrap(),
        concat!(
            "SemanticsNode#3\n",
            " │ STALE\n",
            " │ owner: null\n",
            " │ Rect.fromLTRB(0.0, 0.0, 10.0, 5.0)\n",
            " │\n",
            " ├─SemanticsNode#1\n",
            " │   STALE\n",
            " │   owner: null\n",
            " │   Rect.fromLTRB(0.0, 0.0, 5.0, 5.0)\n",
            " │\n",
            " └─SemanticsNode#2\n",
            "     STALE\n",
            "     owner: null\n",
            "     Rect.fromLTRB(5.0, 0.0, 10.0, 5.0)\n",
        ),
    );
}

#[test]
fn plain_and_attributed_fields_replace_each_other_on_independent_drafts() {
    let mut config = SemanticsConfiguration::new();
    let mut draft = DetachedSemantics::new();
    let mut history = Vec::new();
    let mut expected_fields = [String::new(), String::new(), String::new()];
    for (field, name) in ["label", "value", "hint"].into_iter().enumerate() {
        for step in 1..=3 {
            let text = format!("{name}{step}");
            let attributed = step == 2;
            if attributed {
                let value = AttributedString::try_with_attributes(
                    &text,
                    [StringAttribute::spell_out(0..1)],
                )
                .unwrap();
                match field {
                    0 => config.set_attributed_label(value),
                    1 => config.set_attributed_value(value),
                    _ => config.set_attributed_hint(value),
                }
            } else {
                match field {
                    0 => config.set_label(&text),
                    1 => config.set_value(&text),
                    _ => config.set_hint(&text),
                }
            }
            let (plain, value) = match field {
                0 => (config.label(), config.attributed_label()),
                1 => (config.value(), config.attributed_value()),
                _ => (config.hint(), config.attributed_hint()),
            };
            assert_eq!(plain, text);
            assert_eq!(value.as_str(), text);
            if attributed {
                assert_eq!(value.attributes(), [StringAttribute::spell_out(0..1)]);
            } else {
                assert!(value.attributes().is_empty());
            }

            let expected_attributes = if attributed {
                " [SpellOutStringAttribute(TextRange(start: 0, end: 1))]"
            } else {
                ""
            };
            expected_fields[field] = format!(", {name}: \"{text}\"{expected_attributes}");
            let id = draft
                .insert(DetachedSemanticNode::new(rect(0., 0., 0., 0.)).with_configuration(&config))
                .unwrap();
            let expected = format!(
                "SemanticsNode#{}(STALE, owner: null, Rect.fromLTRB(0.0, 0.0, 0.0, 0.0), invisible{})",
                field * 3 + step,
                expected_fields.concat(),
            );
            assert_eq!(draft.describe(id), Some(expected.clone()));
            history.push((id, expected));
        }
    }
    for (id, text) in history {
        assert_eq!(draft.describe(id), Some(text));
    }
}

#[test]
fn nodes_cannot_have_foreign_or_multiple_parents_in_a_draft() {
    let mut draft = DetachedSemantics::new();
    let mut foreign = DetachedSemantics::new();
    let mut node = DetachedSemanticNode::new(rect(0., 0., 1., 1.));
    node.transform = Some(Transform::translation(Offset::new(2., 3.)));
    let foreign_id = foreign.insert(node.clone()).unwrap();
    let child = draft.insert(node.clone()).unwrap();
    assert!(draft.describe(foreign_id).is_none());
    assert!(
        draft
            .insert(node.clone().with_children([foreign_id]))
            .is_none()
    );
    assert!(
        draft
            .insert(node.clone().with_children([child, child]))
            .is_none()
    );
    let root = draft.insert(node.clone().with_children([child])).unwrap();
    assert!(draft.insert(node.with_children([child])).is_none());
    assert!(
        draft
            .to_string_deep(root)
            .unwrap()
            .contains("Rect.fromLTRB(2.0, 3.0, 3.0, 4.0)")
    );
}

#[test]
fn portable_publication_accepts_the_same_configuration_without_leaking_stale_spans() {
    use std::sync::Arc;

    use incular_core::ArenaId;
    use incular_semantics::{
        Role, SemanticNode, SemanticNodeId, SemanticState, SemanticTextAttributes, SemanticsTree,
    };

    let spelling = StringAttribute::spell_out(0..1);
    let mut node = SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role: Role::Text,
        label: None,
        value: None,
        description: None,
        bounds: rect(0., 0., 40., 20.),
        state: SemanticState {
            increased_value: Some("next".into()),
            text_attributes: Some(Arc::new(SemanticTextAttributes {
                increased_value: vec![spelling.clone()],
                ..SemanticTextAttributes::default()
            })),
            ..SemanticState::default()
        },
        actions: Vec::new(),
        children: Vec::new(),
    };
    let mut text = SemanticsConfiguration::new();
    text.set_attributed_label(
        AttributedString::try_with_attributes("read", [spelling.clone()]).unwrap(),
    );
    text.set_value("value");
    text.set_hint("hint");
    text.apply_to_node(&mut node);
    let mut tree = SemanticsTree::new();
    let id = tree.insert(node);
    tree.set_root(Some(id));
    let before = tree.node(id).unwrap();
    assert_eq!(before.label.as_deref(), Some("read"));
    assert_eq!(before.value.as_deref(), Some("value"));
    assert_eq!(before.description.as_deref(), Some("hint"));
    assert_eq!(
        before.state.text_attributes.as_deref().unwrap().label,
        std::slice::from_ref(&spelling)
    );
    let mut after = before.clone();
    text.set_label("plain replacement");
    text.apply_to_node(&mut after);
    assert!(tree.update(id, after));
    let after = tree.node(id).unwrap();
    assert_eq!(after.label.as_deref(), Some("plain replacement"));
    assert_eq!(after.value.as_deref(), Some("value"));
    assert_eq!(after.description.as_deref(), Some("hint"));
    let attrs = after.state.text_attributes.as_deref().unwrap();
    assert!(attrs.label.is_empty());
    assert_eq!(attrs.increased_value, [spelling]);
}

#[test]
fn fresh_translated_and_scaled_nodes_keep_their_original_geometry_for_publication() {
    let mut draft = DetachedSemantics::new();
    let fresh = draft
        .insert(DetachedSemanticNode::new(rect(0., 0., 0., 0.)))
        .unwrap();
    assert_eq!(
        draft.to_string_deep(fresh).unwrap(),
        "SemanticsNode#1\n   Rect.fromLTRB(0.0, 0.0, 0.0, 0.0)\n   invisible\n"
    );

    let mut translated = DetachedSemanticNode::new(rect(50., 10., 20., 30.));
    translated.transform = Some(Transform::translation(Offset::new(10., 10.)));
    let translated = draft.insert(translated).unwrap();
    assert_eq!(
        draft.to_string_deep(translated).unwrap(),
        "SemanticsNode#2\n   STALE\n   owner: null\n   Rect.fromLTRB(60.0, 20.0, 80.0, 50.0)\n"
    );
    assert_eq!(
        draft.node(translated).unwrap().local_geometry_description(),
        "Rect.fromLTRB(50.0, 10.0, 70.0, 40.0), [1.0,0.0,0.0,10.0; 0.0,1.0,0.0,10.0; 0.0,0.0,1.0,0.0; 0.0,0.0,0.0,1.0]"
    );

    let mut scaled = DetachedSemanticNode::new(rect(50., 10., 20., 30.));
    scaled.transform = Some(Transform::scale(10.));
    let scaled = draft.insert(scaled).unwrap();
    assert_eq!(
        draft.to_string_deep(scaled).unwrap(),
        "SemanticsNode#3\n   STALE\n   owner: null\n   Rect.fromLTRB(50.0, 10.0, 70.0, 40.0) scaled by 10.0x\n"
    );
    assert_eq!(
        draft.node(scaled).unwrap().local_geometry_description(),
        "Rect.fromLTRB(50.0, 10.0, 70.0, 40.0), [10.0,0.0,0.0,0.0; 0.0,10.0,0.0,0.0; 0.0,0.0,1.0,0.0; 0.0,0.0,0.0,1.0]"
    );
}

#[test]
fn default_hidden_and_live_debug_properties_match_the_pinned_semantics_inventory() {
    use incular_core::DiagnosticLevel;
    use incular_semantics::{
        CheckedState, OrdinalSortKey, SemanticActionKind, SemanticAnnotationFlag, SemanticState,
        TextDirection,
    };

    let mut draft = DetachedSemantics::new();
    let default = draft
        .insert(DetachedSemanticNode::new(rect(0., 0., 0., 0.)))
        .unwrap();
    assert_eq!(
        draft.to_string_deep(default).unwrap(),
        "SemanticsNode#1\n   Rect.fromLTRB(0.0, 0.0, 0.0, 0.0)\n   invisible\n"
    );
    assert_eq!(
        draft
            .to_string_deep_with_level(default, DiagnosticLevel::Hidden)
            .unwrap(),
        concat!(
            "SemanticsNode#1\n",
            "   owner: null\n",
            "   isMergedIntoParent: false\n",
            "   mergeAllDescendantsIntoThisNode: false\n",
            "   Rect.fromLTRB(0.0, 0.0, 0.0, 0.0)\n",
            "   tags: null\n",
            "   actions: []\n",
            "   customActions: []\n",
            "   flags: []\n",
            "   invisible\n",
            "   isHidden: false\n",
            "   identifier: \"\"\n",
            "   traversalParentIdentifier: null\n",
            "   traversalChildIdentifier: null\n",
            "   label: \"\"\n",
            "   value: \"\"\n",
            "   increasedValue: \"\"\n",
            "   decreasedValue: \"\"\n",
            "   hint: \"\"\n",
            "   tooltip: \"\"\n",
            "   textDirection: null\n",
            "   sortKey: null\n",
            "   platformViewId: null\n",
            "   maxValueLength: null\n",
            "   currentValueLength: null\n",
            "   scrollChildren: null\n",
            "   scrollIndex: null\n",
            "   scrollExtentMin: null\n",
            "   scrollPosition: null\n",
            "   scrollExtentMax: null\n",
            "   indexInParent: null\n",
            "   headingLevel: 0\n",
            "   minValue: null\n",
            "   maxValue: null\n",
        ),
    );

    let mut config = SemanticsConfiguration::new();
    config.set_label("Use all the properties");
    let mut state = SemanticState {
        checked: Some(CheckedState::Unchecked),
        selected: true,
        has_selected_state: true,
        container: true,
        text_direction: Some(TextDirection::Rtl),
        sort_key: Some(OrdinalSortKey::new(1.)),
        ..SemanticState::default()
    };
    state
        .annotation_flags
        .set(SemanticAnnotationFlag::Button, true);
    let mut translated = DetachedSemanticNode::new(rect(50., 10., 20., 30.))
        .with_configuration(&config)
        .with_semantic_state(
            state,
            [
                SemanticActionKind::ScrollUp,
                SemanticActionKind::LongPress,
                SemanticActionKind::ShowOnScreen,
            ],
            true,
        );
    translated.transform = Some(Transform::translation(Offset::new(10., 10.)));
    let translated = draft.insert(translated).unwrap();
    let mut dump = draft.to_string_deep(translated).unwrap();
    let prefix = "OrdinalSortKey#";
    let start = dump.find(prefix).unwrap() + prefix.len();
    let hash_len = dump[start..].find('(').unwrap();
    assert_eq!(hash_len, 5);
    assert!(
        dump[start..start + hash_len]
            .bytes()
            .all(|c| c.is_ascii_hexdigit())
    );
    dump.replace_range(start..start + hash_len, "00000");
    assert_eq!(
        dump,
        concat!(
            "SemanticsNode#2\n",
            "   STALE\n",
            "   owner: null\n",
            "   merge boundary ⛔️\n",
            "   Rect.fromLTRB(60.0, 20.0, 80.0, 50.0)\n",
            "   actions: longPress, scrollUp, showOnScreen\n",
            "   flags: hasCheckedState, isSelected, isButton, hasSelectedState\n",
            "   label: \"Use all the properties\"\n",
            "   textDirection: rtl\n",
            "   sortKey: OrdinalSortKey#00000(order: 1.0)\n",
        ),
    );
    assert_eq!(
        draft.data_description(translated).unwrap(),
        concat!(
            "SemanticsData(Rect.fromLTRB(50.0, 10.0, 70.0, 40.0), ",
            "[1.0,0.0,0.0,10.0; 0.0,1.0,0.0,10.0; 0.0,0.0,1.0,0.0; 0.0,0.0,0.0,1.0], ",
            "actions: [longPress, scrollUp, showOnScreen], ",
            "flags: [hasCheckedState, isSelected, isButton, hasSelectedState], ",
            "label: \"Use all the properties\", textDirection: rtl)",
        ),
    );

    let mut scaled = DetachedSemanticNode::new(rect(50., 10., 20., 30.));
    scaled.transform = Some(Transform::scale(10.));
    let scaled = draft.insert(scaled).unwrap();
    assert_eq!(
        draft.to_string_deep(scaled).unwrap(),
        "SemanticsNode#3\n   STALE\n   owner: null\n   Rect.fromLTRB(50.0, 10.0, 70.0, 40.0) scaled by 10.0x\n"
    );
    assert_eq!(
        draft.data_description(scaled).unwrap(),
        concat!(
            "SemanticsData(Rect.fromLTRB(50.0, 10.0, 70.0, 40.0), ",
            "[10.0,0.0,0.0,0.0; 0.0,10.0,0.0,0.0; 0.0,0.0,1.0,0.0; 0.0,0.0,0.0,1.0])",
        ),
    );
}

#[test]
fn detached_diagnostics_preserve_explicit_optional_field_metadata() {
    use incular_semantics::SemanticState;

    let mut draft = DetachedSemantics::new();
    for required in [None, Some(false), Some(true)] {
        let mut state = SemanticState::default();
        state.set_required_state(required);
        let id = draft
            .insert(
                DetachedSemanticNode::new(rect(1., 2., 3., 4.)).with_semantic_state(
                    state,
                    [],
                    false,
                ),
            )
            .unwrap();
        let data = draft.data_description(id).unwrap();
        assert_eq!(data.contains("hasRequiredState"), required.is_some());
        assert_eq!(data.contains("isRequired"), required == Some(true));
    }
}

use accesskit::{
    Action, ActionData, ActionRequest, NodeId, Role as AccessKitRole, TextPosition,
    TextSelection as AccessKitSelection, Toggled, TreeId, TreeUpdate,
};
use incular_accessibility::{
    AccessKitProjection, AccessKitUpdateKind, MobileAccessibilityEvent,
    MobileAccessibilityEventKind, MobileAccessibilityProjection, SemanticAction,
    SemanticActionKind, SemanticActionRequest, SemanticNode, SemanticNodeId, SemanticSortDirection,
    SemanticState, SemanticTableInfo, SemanticsTree,
};
use incular_core::{ArenaId, Offset, Rect, Size, TextDirection, Transform};
use incular_semantics::{
    Role, SemanticCharacter, SemanticText, SemanticTextLine, SemanticTextLines, SemanticTextRun,
    SemanticTextSource,
};

fn node(role: Role) -> SemanticNode {
    SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role,
        label: None,
        value: None,
        description: None,
        bounds: Rect::from_origin_size(Offset::new(2.0, 3.0), Size::new(20.0, 10.0)),
        state: SemanticState::default(),
        actions: vec![],
        children: vec![],
    }
}

/// The value of one node, laid out in a line.
struct OneLine(SemanticNodeId);

impl SemanticTextLines for OneLine {
    fn lines(&self, _: &str) -> Vec<SemanticTextLine> {
        vec![SemanticTextLine {
            identity: None,
            start: 0,
            top: 0.,
        }]
    }

    fn runs(&self, text: &str, _: std::ops::Range<usize>) -> Vec<SemanticTextRun> {
        vec![SemanticTextRun {
            range: 0..text.len(),
            bounds: Rect::default(),
            direction: TextDirection::Ltr,
            starts_line: true,
            characters: text
                .chars()
                .map(|character| SemanticCharacter {
                    length: character.len_utf8() as u8,
                    position: 0.,
                    width: 0.,
                })
                .collect(),
            word_starts: vec![0],
        }]
    }
}

impl SemanticTextSource for OneLine {
    fn visit_semantic_texts(&self, visit: &mut dyn FnMut(SemanticText<'_>)) {
        visit(SemanticText {
            node: self.0,
            layout: std::sync::Arc::new(()),
            transform: Transform::IDENTITY,
            selection: None,
            lines: self,
        });
    }
}

fn full(projection: &mut AccessKitProjection, tree: &SemanticsTree) -> TreeUpdate {
    projection.activate();
    projection
        .sync(tree, 2.0)
        .expect("full update")
        .into_accesskit()
}

#[test]
fn checkable_states_preserve_mixed_and_absent_values() {
    use incular_semantics::CheckedState;
    for (state, expected) in [
        (None, None),
        (Some(CheckedState::Unchecked), Some(Toggled::False)),
        (Some(CheckedState::Checked), Some(Toggled::True)),
        (Some(CheckedState::Indeterminate), Some(Toggled::Mixed)),
    ] {
        let mut tree = SemanticsTree::new();
        let mut checkbox = node(Role::Checkbox);
        checkbox.state.checked = state;
        let id = tree.insert(checkbox);
        tree.set_root(Some(id));
        let mut projection = AccessKitProjection::new();
        let update = full(&mut projection, &tree);
        let native = NodeId(projection.native_node_id(id).unwrap());
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == native)
                .unwrap()
                .1
                .toggled(),
            expected
        );
        let mut mobile = MobileAccessibilityProjection::new();
        mobile.activate();
        let update = mobile.sync(&tree).expect("mobile update");
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|node| node.semantic.id == id)
                .unwrap()
                .semantic
                .state
                .checked,
            state
        );
    }
}

/// Desktop screen readers have no gesture to dismiss something, so a dialog
/// needs a button or a key that closes it.
#[test]
fn a_desktop_dialog_offers_no_dismiss_gesture() {
    let mut tree = SemanticsTree::new();
    let mut dialog = node(Role::AlertDialog);
    dialog.label = Some("Delete?".into());
    dialog.actions = vec![SemanticActionKind::Dismiss];
    let id = tree.insert(dialog);
    tree.set_root(Some(id));
    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    let native = NodeId(projection.native_node_id(id).expect("mapped"));
    let node = &update.nodes.iter().find(|(id, _)| *id == native).unwrap().1;
    assert_eq!(node.role(), AccessKitRole::AlertDialog);
    assert!(!node.supports_action(Action::Click));
}

#[test]
fn button_role_name_action_and_bounds_are_projected() {
    let mut tree = SemanticsTree::new();
    let mut button = node(Role::Button);
    button.label = Some("Save".into());
    button.state.enabled = true;
    button.actions = vec![SemanticActionKind::Focus, SemanticActionKind::Activate];
    let id = tree.insert(button);
    tree.set_root(Some(id));
    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    let native = NodeId(projection.native_node_id(id).expect("mapped"));
    let node = &update.nodes.iter().find(|(id, _)| *id == native).unwrap().1;
    assert_eq!(node.role(), AccessKitRole::Button);
    assert_eq!(node.label(), Some("Save"));
    assert!(node.supports_action(Action::Click));
    assert_eq!(node.bounds().unwrap().x1, 44.0);
}

#[test]
fn state_text_collection_and_scroll_properties_are_projected() {
    let mut tree = SemanticsTree::new();
    let mut input = node(Role::TextArea);
    input.value = Some("héllo".into());
    input.state.enabled = true;
    input.state.editable = true;
    input.state.read_only = true;
    input.state.checked = Some(true.into());
    input.state.selection = Some(incular_accessibility::TextSelection { base: 1, extent: 3 });
    input.actions = vec![
        SemanticActionKind::SetText,
        SemanticActionKind::SetSelection,
    ];
    let input_id = tree.insert(input);
    let mut list = node(Role::ListItem);
    list.state.selected = true;
    list.state.item_index = Some(4);
    list.state.set_size = Some(12);
    let list_id = tree.insert(list);
    let mut scroll = node(Role::ScrollView);
    scroll.value = Some("8/50".into());
    scroll.actions = vec![
        SemanticActionKind::ScrollForward,
        SemanticActionKind::ScrollBackward,
    ];
    let scroll_id = tree.insert(scroll);
    let mut root = node(Role::GenericContainer);
    root.children = vec![input_id, list_id, scroll_id];
    let root_id = tree.insert(root);
    tree.set_root(Some(root_id));
    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    let get = |id| {
        update
            .nodes
            .iter()
            .find(|(native, _)| native.0 == projection.native_node_id(id).unwrap())
            .map(|(_, node)| node)
            .unwrap()
    };
    let input = get(input_id);
    assert_eq!(input.role(), AccessKitRole::MultilineTextInput);
    assert_eq!(input.value(), Some("héllo"));
    assert!(input.is_read_only());
    assert_eq!(input.toggled(), Some(Toggled::True));
    assert!(input.supports_action(Action::SetValue));
    let list = get(list_id);
    assert_eq!(list.is_selected(), Some(true));
    assert_eq!(list.position_in_set(), Some(5));
    assert_eq!(list.size_of_set(), Some(12));
    let scroll = get(scroll_id);
    assert_eq!(scroll.scroll_y(), Some(8.0));
    assert_eq!(scroll.scroll_y_max(), Some(50.0));
    assert!(scroll.supports_action(Action::ScrollDown));
}

#[test]
fn static_content_controls_and_modal_roles_have_documented_native_mappings() {
    let mut tree = SemanticsTree::new();
    let mut button = node(Role::Button);
    button.label = Some("Unavailable".into());
    button.state.enabled = false;
    button.actions = vec![SemanticActionKind::Activate];
    let button = tree.insert(button);
    let mut text = node(Role::Text);
    text.label = Some("Read this static text".into());
    let text = tree.insert(text);
    let mut heading = node(Role::Heading);
    heading.label = Some("Preferences".into());
    let heading = tree.insert(heading);
    let mut image = node(Role::Image);
    image.label = Some("Company logo".into());
    let image = tree.insert(image);
    let mut dialog = node(Role::Dialog);
    dialog.label = Some("Confirm deletion".into());
    let dialog = tree.insert(dialog);
    let mut root = node(Role::GenericContainer);
    root.children = vec![button, text, heading, image, dialog];
    let root = tree.insert(root);
    tree.set_root(Some(root));

    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    let get = |semantic| {
        update
            .nodes
            .iter()
            .find(|(native, _)| native.0 == projection.native_node_id(semantic).unwrap())
            .map(|(_, node)| node)
            .unwrap()
    };
    assert!(get(button).is_disabled());
    assert_eq!(get(text).role(), AccessKitRole::Label);
    assert_eq!(get(text).value(), Some("Read this static text"));
    assert_eq!(get(heading).role(), AccessKitRole::Heading);
    assert_eq!(get(image).role(), AccessKitRole::Image);
    assert_eq!(get(image).label(), Some("Company logo"));
    assert_eq!(get(dialog).role(), AccessKitRole::Dialog);
}

#[test]
fn unchanged_tree_emits_no_update_but_label_focus_and_removal_are_incremental() {
    let mut tree = SemanticsTree::new();
    let mut button = node(Role::Button);
    button.label = Some("Save".into());
    button.state.enabled = true;
    button.actions = vec![SemanticActionKind::Focus, SemanticActionKind::Activate];
    let id = tree.insert(button);
    tree.set_root(Some(id));
    let mut projection = AccessKitProjection::new();
    let _ = full(&mut projection, &tree);
    assert!(projection.sync(&tree, 2.0).is_none());
    let mut changed = tree.node(id).unwrap().clone();
    changed.label = Some("Saved".into());
    tree.update(id, changed);
    let update = projection.sync(&tree, 2.0).unwrap();
    assert_eq!(update.kind(), AccessKitUpdateKind::Incremental);
    assert_eq!(update.into_accesskit().nodes.len(), 1);
    let mut focused = tree.node(id).unwrap().clone();
    focused.state.focused = true;
    tree.update(id, focused);
    assert!(projection.sync(&tree, 2.0).is_some());
    tree.remove(id);
    assert!(projection.sync(&tree, 2.0).is_some());
    assert!(projection.diagnostics().nodes_removed >= 1);
}

#[test]
fn stale_native_action_cannot_reach_a_reused_semantic_slot() {
    let mut tree = SemanticsTree::new();
    let mut first = node(Role::Button);
    first.state.enabled = true;
    first.actions = vec![SemanticActionKind::Activate];
    let first = tree.insert(first);
    tree.set_root(Some(first));
    let mut projection = AccessKitProjection::new();
    let _ = full(&mut projection, &tree);
    let stale_native = NodeId(projection.native_node_id(first).unwrap());
    tree.remove(first);
    let replacement = tree.insert(node(Role::Button));
    tree.set_root(Some(replacement));
    let _ = projection.sync(&tree, 1.0);
    let request = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: stale_native,
        data: None,
    };
    assert!(projection.translate_action(&request).is_none());
    assert_eq!(projection.diagnostics().stale_actions_rejected, 1);
    assert_ne!(projection.native_node_id(replacement), Some(stale_native.0));
}

#[test]
fn native_actions_translate_to_existing_semantic_actions() {
    let mut tree = SemanticsTree::new();
    let mut field = node(Role::TextField);
    field.value = Some("héllo".into());
    field.state.enabled = true;
    field.state.editable = true;
    field.actions = vec![
        SemanticActionKind::Focus,
        SemanticActionKind::SetText,
        SemanticActionKind::SetSelection,
    ];
    let id = tree.insert(field);
    tree.set_root(Some(id));
    let mut projection = AccessKitProjection::new();
    let update = projection
        .sync_with_text(&tree, &OneLine(id), 2.0)
        .unwrap()
        .into_accesskit();
    let run = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == AccessKitRole::TextRun)
        .unwrap()
        .0;
    let native = NodeId(projection.native_node_id(id).unwrap());
    let set_text = ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: native,
        data: Some(ActionData::Value("edited".into())),
    };
    assert_eq!(
        projection.translate_action(&set_text),
        Some(SemanticActionRequest {
            node: id,
            action: SemanticAction::SetText("edited".into())
        })
    );
    let selection = ActionRequest {
        action: Action::SetTextSelection,
        target_tree: TreeId::ROOT,
        target_node: native,
        data: Some(ActionData::SetTextSelection(AccessKitSelection {
            anchor: TextPosition {
                node: run,
                character_index: 1,
            },
            focus: TextPosition {
                node: run,
                character_index: 3,
            },
        })),
    };
    assert_eq!(
        projection.translate_action(&selection),
        Some(SemanticActionRequest {
            node: id,
            action: SemanticAction::SetSelection { base: 1, extent: 4 }
        })
    );

    let mut scroll_tree = SemanticsTree::new();
    let mut scroll = node(Role::ScrollView);
    scroll.actions = vec![
        SemanticActionKind::ScrollForward,
        SemanticActionKind::ScrollBackward,
    ];
    let scroll_id = scroll_tree.insert(scroll);
    scroll_tree.set_root(Some(scroll_id));
    let mut scroll_projection = AccessKitProjection::new();
    let _ = full(&mut scroll_projection, &scroll_tree);
    let request = ActionRequest {
        action: Action::ScrollDown,
        target_tree: TreeId::ROOT,
        target_node: NodeId(scroll_projection.native_node_id(scroll_id).unwrap()),
        data: None,
    };
    assert_eq!(
        scroll_projection.translate_action(&request),
        Some(SemanticActionRequest {
            node: scroll_id,
            action: SemanticAction::ScrollForward
        })
    );
}

#[test]
fn mobile_projection_is_incremental_and_rejects_unsupported_actions() {
    let mut tree = SemanticsTree::new();
    let mut button = node(Role::Button);
    button.label = Some("Open".into());
    button.actions = vec![SemanticActionKind::Activate];
    let button_id = tree.insert(button);
    tree.set_root(Some(button_id));

    let mut projection = MobileAccessibilityProjection::new();
    let first = projection.sync(&tree).expect("initial mobile tree");
    assert_eq!(first.nodes.len(), 1);
    assert_eq!(
        first.events[0].kind,
        MobileAccessibilityEventKind::ContentChanged
    );
    let native = projection.native_node_id(button_id).expect("native id");
    assert!(
        projection
            .translate_action(native, SemanticAction::Activate)
            .is_some()
    );
    assert!(
        projection
            .translate_action(native, SemanticAction::SetText("no".into()))
            .is_none()
    );
    assert!(projection.sync(&tree).is_none());

    let mut changed = tree.node(button_id).expect("button").clone();
    changed.label = Some("Opened".into());
    tree.update(button_id, changed);
    let incremental = projection.sync(&tree).expect("incremental mobile tree");
    assert_eq!(incremental.nodes.len(), 1);
    assert!(
        incremental
            .events
            .iter()
            .any(|event| event.kind == MobileAccessibilityEventKind::ContentChanged)
    );

    tree.remove(button_id);
    tree.set_root(None);
    let removed = projection.sync(&tree).expect("removal update");
    assert_eq!(removed.removed, vec![native]);
    assert!(projection.semantic_node_id(native).is_none());
}

/// Flutter leaves `enabled` unspecified by default; only an explicit `false`
/// may project a disabled control (semantics-002).
#[test]
fn unspecified_enabled_state_is_not_projected_as_disabled() {
    let mut tree = SemanticsTree::new();
    let mut button = node(Role::Button);
    button.label = Some("Save".into());
    button.actions = vec![SemanticActionKind::Activate];
    let button = tree.insert(button);
    tree.set_root(Some(button));

    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    let native = projection.native_node_id(button).unwrap();
    let (_, native_node) = update
        .nodes
        .iter()
        .find(|(id, _)| id.0 == native)
        .expect("button node");
    assert!(!native_node.is_disabled());
}

/// semantics-009: `semantics/semantics.dart:2125`. The mobile projection
/// carries the increased and decreased values of an adjustable node. AccessKit
/// has no property for them, so the desktop tree does not carry them.
#[test]
fn increased_and_decreased_values_reach_the_mobile_projection() {
    let mut tree = SemanticsTree::new();
    let mut slider = node(Role::Slider);
    slider.state.increased_value = Some("51%".to_owned());
    slider.state.decreased_value = Some("49%".to_owned());
    tree.insert(slider);
    let mut mobile = MobileAccessibilityProjection::new();
    mobile.activate();
    let update = mobile.sync(&tree).expect("mobile update");
    let carried = &update.nodes[0].semantic.state;
    assert_eq!(carried.increased_value.as_deref(), Some("51%"));
    assert_eq!(carried.decreased_value.as_deref(), Some("49%"));
}

/// semantics-009: Flutter's Android and iOS bridges set an adjusted node's
/// value to its `increasedValue` or `decreasedValue` as soon as the screen
/// reader increments or decrements it.
#[test]
fn adjusting_a_node_shows_its_adjusted_value_before_the_next_sync() {
    let mut tree = SemanticsTree::new();
    let mut slider = node(Role::Slider);
    slider.value = Some("50%".to_owned());
    slider.state.increased_value = Some("51%".to_owned());
    slider.state.decreased_value = Some("49%".to_owned());
    slider.actions = vec![SemanticActionKind::Increment, SemanticActionKind::Decrement];
    let id = tree.insert(slider);
    let mut mobile = MobileAccessibilityProjection::new();
    mobile.activate();
    let revision = mobile.sync(&tree).expect("first update").revision;
    let native = mobile.native_node_id(id).expect("native id");
    assert!(mobile.take_optimistic_update().is_none());

    assert!(
        mobile
            .translate_action(native, SemanticAction::Increment)
            .is_some()
    );
    let update = mobile.take_optimistic_update().expect("optimistic update");
    assert_eq!(update.revision, revision);
    assert_eq!(update.nodes.len(), 1);
    assert_eq!(update.nodes[0].semantic.value.as_deref(), Some("51%"));
    assert_eq!(
        update.events,
        [MobileAccessibilityEvent {
            native_id: native,
            kind: MobileAccessibilityEventKind::ValueChanged,
        }]
    );
    assert!(mobile.take_optimistic_update().is_none(), "taken once");

    // The app confirms the value: the next sync has nothing new to say.
    let mut confirmed = tree.node(id).expect("slider").clone();
    confirmed.value = Some("51%".to_owned());
    confirmed.state.increased_value = Some("52%".to_owned());
    confirmed.state.decreased_value = Some("50%".to_owned());
    assert!(tree.update(id, confirmed));
    let update = mobile.sync(&tree).expect("state changed");
    assert!(
        !update
            .events
            .iter()
            .any(|event| event.kind == MobileAccessibilityEventKind::ValueChanged)
    );

    // A node without a decreased value keeps its value.
    let mut bare = tree.node(id).expect("slider").clone();
    bare.state.decreased_value = None;
    assert!(tree.update(id, bare));
    mobile.sync(&tree);
    mobile.translate_action(native, SemanticAction::Decrement);
    assert!(mobile.take_optimistic_update().is_none());
}

#[test]
fn scoped_pronunciation_locale_updates_and_clears_on_same_native_node() {
    let mut tree = SemanticsTree::new();
    let mut label = node(Role::Text);
    label.state.locale = Some("zh-Hant-TW".into());
    let id = tree.insert(label);
    tree.set_root(Some(id));
    let mut projection = AccessKitProjection::new();
    let initial = full(&mut projection, &tree);
    let native = projection.native_node_id(id).unwrap();
    let language = |update: TreeUpdate| {
        update
            .nodes
            .into_iter()
            .find(|(node_id, _)| node_id.0 == native)
            .unwrap()
            .1
            .language()
            .map(str::to_owned)
    };
    assert_eq!(language(initial).as_deref(), Some("zh-Hant-TW"));
    for locale in [Some("es"), None] {
        let mut changed = tree.node(id).unwrap().clone();
        changed.state.locale = locale.map(Into::into);
        tree.update(id, changed);
        let update = projection.sync(&tree, 2.0).unwrap();
        assert_eq!(update.kind(), AccessKitUpdateKind::Incremental);
        assert_eq!(language(update.into_accesskit()).as_deref(), locale);
    }
}

#[test]
fn alert_dialog_alert_status_and_form_keep_distinct_native_roles() {
    let mut tree = SemanticsTree::new();
    let roles = [
        (Role::AlertDialog, AccessKitRole::AlertDialog),
        (Role::Alert, AccessKitRole::Alert),
        (Role::Status, AccessKitRole::Status),
        (Role::Form, AccessKitRole::Form),
    ];
    let ids = roles.map(|(role, _)| tree.insert(node(role)));
    let mut root = node(Role::GenericContainer);
    root.children = ids.to_vec();
    let root = tree.insert(root);
    tree.set_root(Some(root));

    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    for (id, (_, expected)) in ids.into_iter().zip(roles) {
        let native = projection.native_node_id(id).unwrap();
        let (_, node) = update.nodes.iter().find(|(id, _)| id.0 == native).unwrap();
        assert_eq!(node.role(), expected);
    }
}

#[test]
fn native_input_kind_keeps_specific_editable_fields_without_overriding_passwords() {
    use incular_semantics::SemanticsInputType;
    let mut tree = SemanticsTree::new();
    let cases = [
        (SemanticsInputType::Text, false, AccessKitRole::TextInput),
        (
            SemanticsInputType::Phone,
            false,
            AccessKitRole::PhoneNumberInput,
        ),
        (SemanticsInputType::Email, false, AccessKitRole::EmailInput),
        (SemanticsInputType::Url, false, AccessKitRole::UrlInput),
        (
            SemanticsInputType::Search,
            false,
            AccessKitRole::SearchInput,
        ),
        (
            SemanticsInputType::Phone,
            true,
            AccessKitRole::PasswordInput,
        ),
    ];
    let ids = cases.map(|(input, obscured, _)| {
        let mut field = node(Role::TextField);
        field.state.input_type = input;
        field.state.obscured = obscured;
        tree.insert(field)
    });
    let mut root = node(Role::GenericContainer);
    root.children = ids.to_vec();
    let root = tree.insert(root);
    tree.set_root(Some(root));

    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    for (id, (_, _, expected)) in ids.into_iter().zip(cases) {
        let native = projection.native_node_id(id).unwrap();
        let (_, node) = update.nodes.iter().find(|(id, _)| id.0 == native).unwrap();
        assert_eq!(node.role(), expected);
    }
}

#[test]
fn a_table_reports_its_size_order_and_the_place_of_its_cells() {
    let mut tree = SemanticsTree::new();
    let mut header = node(Role::ColumnHeader);
    header.state.table = Some(Box::new(SemanticTableInfo {
        sort: Some(SemanticSortDirection::Descending),
        ..SemanticTableInfo::cell(0, 1)
    }));
    let header_id = tree.insert(header);
    let mut cell = node(Role::Cell);
    cell.state.table = Some(Box::new(SemanticTableInfo::cell(700, 1)));
    let cell_id = tree.insert(cell);
    let mut table = node(Role::Table);
    table.state.table = Some(Box::new(SemanticTableInfo::size(1001, 3)));
    table.children = vec![header_id, cell_id];
    let table_id = tree.insert(table);
    tree.set_root(Some(table_id));
    let mut projection = AccessKitProjection::new();
    let update = full(&mut projection, &tree);
    let get = |id| {
        let native = projection.native_node_id(id).unwrap();
        let found = update.nodes.iter().find(|(node, _)| node.0 == native);
        &found.unwrap().1
    };
    assert_eq!(get(table_id).row_count(), Some(1001));
    assert_eq!(get(table_id).column_count(), Some(3));
    assert_eq!(get(cell_id).row_index(), Some(700));
    assert_eq!(get(cell_id).column_index(), Some(1));
    assert_eq!(
        get(header_id).sort_direction(),
        Some(accesskit::SortDirection::Descending)
    );
}

use std::{cell::RefCell, rc::Rc};

use incular_core::{ArenaId, Offset, Rect, Size};
use incular_semantics::{
    CheckedState, CustomSemanticsAction, Role, SemanticAction, SemanticActionKind, SemanticNode,
    SemanticNodeId, SemanticState, SemanticsActionCallback, SemanticsConfiguration, SemanticsTree,
};

#[test]
fn configuration_preserves_independent_states_and_exact_callback_identity() {
    let mut config = SemanticsConfiguration::new();
    let custom = CustomSemanticsAction::new("test").get_identifier();
    let actions = [
        SemanticAction::ShowOnScreen,
        SemanticAction::ScrollDown,
        SemanticAction::ScrollUp,
        SemanticAction::ScrollLeft,
        SemanticAction::ScrollRight,
        SemanticAction::ScrollToOffset {
            x: 10.125,
            y: -3.875,
        },
        SemanticAction::LongPress,
        SemanticAction::Decrement,
        SemanticAction::Increment,
        SemanticAction::MoveCursorForwardByCharacter {
            extend_selection: true,
        },
        SemanticAction::MoveCursorBackwardByCharacter {
            extend_selection: false,
        },
        SemanticAction::Activate,
    ];

    assert!(!config.is_semantic_boundary());
    assert!(!config.is_button());
    assert!(!config.is_link());
    assert!(!config.is_merging_semantics_of_descendants());
    assert_eq!(config.is_enabled(), None);
    assert_eq!(config.is_checked(), None);
    assert!(!config.is_selected());
    assert!(!config.is_blocking_semantics_of_previously_painted_nodes());
    assert_eq!(config.is_focused(), None);
    assert!(!config.is_text_field());
    for action in &actions {
        assert!(config.action_callback(action.kind()).is_none());
    }
    assert!(config.custom_action_callback(custom).is_none());

    config.set_semantic_boundary(true);
    config.set_button(true);
    config.set_link(true);
    config.set_merging_semantics_of_descendants(true);
    config.set_enabled(Some(true));
    config.set_checked(Some(CheckedState::Checked));
    config.set_selected(true);
    config.set_blocking_semantics_of_previously_painted_nodes(true);
    config.set_focused(Some(true));
    config.set_text_field(true);

    let observed = Rc::new(RefCell::new(Vec::new()));
    let bind = || -> SemanticsActionCallback {
        let observed = observed.clone();
        Rc::new(move |action| observed.borrow_mut().push(action.clone()))
    };
    let callbacks = actions
        .iter()
        .map(|action| {
            let callback = bind();
            config.set_action_callback(action.kind(), Some(callback.clone()));
            callback
        })
        .collect::<Vec<_>>();
    let custom_callback = bind();
    config.set_custom_action_callback(custom, Some(custom_callback.clone()));

    assert!(config.is_semantic_boundary());
    assert!(config.is_button());
    assert!(config.is_link());
    assert!(config.is_merging_semantics_of_descendants());
    assert_eq!(config.is_enabled(), Some(true));
    assert_eq!(config.is_checked(), Some(CheckedState::Checked));
    assert!(config.is_selected());
    assert!(config.is_blocking_semantics_of_previously_painted_nodes());
    assert_eq!(config.is_focused(), Some(true));
    assert!(config.is_text_field());
    for (action, callback) in actions.iter().zip(&callbacks) {
        assert!(Rc::ptr_eq(
            config.action_callback(action.kind()).unwrap(),
            callback,
        ));
        assert!(config.dispatch_action(action));
    }
    assert!(Rc::ptr_eq(
        config.custom_action_callback(custom).unwrap(),
        &custom_callback
    ));
    assert!(config.dispatch_action(&SemanticAction::Custom(custom)));
    assert_eq!(
        observed.take(),
        actions
            .iter()
            .cloned()
            .chain([SemanticAction::Custom(custom)])
            .collect::<Vec<_>>()
    );

    let mut portable = SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role: Role::Group,
        label: None,
        value: None,
        description: None,
        bounds: Rect::from_origin_size(Offset::ZERO, Size::new(100., 20.)),
        state: SemanticState::default(),
        actions: Vec::new(),
        children: Vec::new(),
    };
    config.apply_behavior_to_node(&mut portable);
    let mut tree = SemanticsTree::new();
    let id = tree.insert(portable);
    tree.set_root(Some(id));
    let node = tree.node(id).unwrap();
    assert!(node.state.container);
    assert_eq!(node.state.checked, Some(CheckedState::Checked));
    assert_eq!(node.state.input_focus_state(), Some(true));
    assert_eq!(node.state.custom_actions.as_ref(), [custom]);
    for action in &actions {
        assert!(node.supports_action(action.kind()));
    }
    assert!(node.supports_action(SemanticActionKind::Custom));

    let mut copy = config.clone();
    copy.set_action_callback(SemanticActionKind::Activate, None);
    copy.set_custom_action_callback(custom, None);
    copy.set_link(false);
    assert!(copy.is_button() && copy.is_text_field() && !copy.is_link());
    assert!(config.is_link());
    assert!(!copy.dispatch_action(&SemanticAction::Activate));
    assert!(!copy.dispatch_action(&SemanticAction::Custom(custom)));
    assert!(Rc::ptr_eq(
        copy.action_callback(SemanticActionKind::ScrollToOffset)
            .unwrap(),
        config
            .action_callback(SemanticActionKind::ScrollToOffset)
            .unwrap()
    ));
    assert!(config.dispatch_action(&SemanticAction::Activate));
}

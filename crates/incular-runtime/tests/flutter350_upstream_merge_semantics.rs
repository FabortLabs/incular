use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticAnnotationFlag};
use incular_widgets::{
    Directionality, Focus, FocusNode, GestureDetector, MergeSemantics, Row, Semantics, Text, Widget,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn rows() -> Row {
    Row::new(["test1", "test2"].map(|text| Semantics::new(Text::new(text)).container(true)))
}

fn directional(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(WINDOW)).unwrap();
}

#[test]
fn merge_semantics_combines_then_releases_two_real_semantic_containers() {
    let scene = |merged| {
        let child = if merged {
            Widget::from(MergeSemantics::new(rows()))
        } else {
            rows().into()
        };
        directional(child)
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let mut previous = None;
    for (frame_no, merged) in [false, true, false].into_iter().enumerate() {
        if frame_no > 0 {
            runtime.schedule_update(root, scene(merged)).unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        let expected: &[&str] = if merged {
            &["test1\ntest2"]
        } else {
            &["test1", "test2"]
        };
        let nodes = tree
            .roots()
            .iter()
            .map(|id| {
                let node = tree.node(*id).unwrap();
                assert!(node.children.is_empty());
                assert!(node.actions.is_empty());
                assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
                node.label.as_deref().unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(nodes.as_slice(), expected);
        assert_eq!(tree.iter().count(), expected.len());
        if frame_no == 0 {
            previous = Some(tree.roots().to_vec());
        } else if frame_no == 2 {
            assert_ne!(tree.roots(), previous.unwrap().as_slice());
            break;
        }
    }
}

#[test]
fn merge_semantics_keeps_its_fused_selected_state_and_both_labels() {
    let mut runtime = Runtime::new(directional(MergeSemantics::new(
        Semantics::new(rows()).selected(true),
    )))
    .unwrap();
    frame(&mut runtime);
    let tree = runtime.tree().semantics();
    let node = tree.node(tree.root().unwrap()).unwrap();
    assert_eq!(tree.iter().count(), 1);
    assert!(node.children.is_empty());
    assert!(node.actions.is_empty());
    assert_eq!(node.label.as_deref(), Some("test1\ntest2"));
    assert_eq!(node.state.declared_selected(), Some(true));
}

#[test]
fn merge_semantics_carries_the_link_uri_and_inner_control_contract() {
    const URI: &str = "https://flutter.com";
    let focus = FocusNode::new();
    let taps = Rc::new(Cell::new(0));
    let on_tap = Rc::clone(&taps);
    let content = MergeSemantics::new(
        Semantics::new(
            Semantics::new(
                Focus::new(
                    GestureDetector::new(Text::new("test1"))
                        .on_tap(move || on_tap.set(on_tap.get() + 1)),
                )
                .node(focus.clone()),
            )
            .button(true)
            .enabled(true)
            .focusable(true),
        )
        .link(true)
        .link_url(URI),
    );
    let mut runtime = Runtime::new(directional(content)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    frame(&mut runtime);
    let tree = runtime.tree().semantics();
    let id = tree.root().unwrap();
    let node = tree.node(id).unwrap();
    assert_eq!(tree.iter().count(), 1);
    assert!(node.children.is_empty());
    assert_eq!(node.label.as_deref(), Some("test1"));
    assert_eq!(node.state.link_url.as_deref(), Some(URI));
    for flag in [SemanticAnnotationFlag::Button, SemanticAnnotationFlag::Link] {
        assert_eq!(node.state.annotation_flags.get(flag), Some(true));
    }
    assert!(node.state.has_enabled_state && node.state.enabled);
    assert!(node.state.focusable && !node.state.focused);
    assert_eq!(node.actions.len(), 2);
    assert!(node.actions.contains(&SemanticActionKind::Activate));
    assert!(node.actions.contains(&SemanticActionKind::Focus));
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Activate));
    assert_eq!(taps.get(), 1);
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::Focus));
    frame(&mut runtime);
    assert!(focus.has_primary_focus());
    assert!(runtime.tree().semantics().node(id).unwrap().state.focused);

    runtime.set_text_shortcut_platform(TextShortcutPlatform::Ios);
    frame(&mut runtime);
    let node = runtime.tree().semantics().node(id).unwrap();
    assert!(node.state.focusable && node.state.focused);
    assert_eq!(node.actions.as_slice(), [SemanticActionKind::Activate]);
    assert!(!runtime.dispatch_semantic_action(id, SemanticAction::Focus));
}

#[test]
fn merged_disclosure_dispatches_to_the_current_descendant_callback() {
    use incular_widgets::SizedBox;
    use std::cell::RefCell;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |expanded: Option<bool>, version, blocked| {
        let label =
            Widget::from(Semantics::new(SizedBox::from_size(Size::new(20., 20.))).label("options"));
        let child =
            Semantics::new(SizedBox::from_size(Size::new(20., 20.))).block_user_actions(blocked);
        let control = match expanded {
            Some(false) => {
                let calls = Rc::clone(&calls);
                child
                    .expanded(false)
                    .on_expand(move || calls.borrow_mut().push((version, "expand")))
            }
            Some(true) => {
                let calls = Rc::clone(&calls);
                child
                    .expanded(true)
                    .on_collapse(move || calls.borrow_mut().push((version, "collapse")))
            }
            None => child,
        };
        directional(MergeSemantics::new(Row::new([label, control.into()])))
    };

    let mut runtime = Runtime::new(scene(Some(false), 1, false)).unwrap();
    frame(&mut runtime);
    let sem_id = runtime.tree().semantics().root().unwrap();
    let root = runtime.tree().root().unwrap();
    let initial_revision = runtime.tree().semantics().revision();
    for (expanded, version, blocked) in [
        (Some(false), 1, false),
        (Some(false), 2, false),
        (Some(false), 3, true),
        (Some(true), 4, false),
        (None, 5, false),
    ] {
        if version != 1 {
            runtime
                .schedule_update(root, scene(expanded, version, blocked))
                .unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        assert_eq!(tree.roots(), &[sem_id]);
        if version == 2 {
            assert_eq!(tree.revision(), initial_revision);
        }
        let node = tree.node(sem_id).unwrap();
        assert_eq!(node.label.as_deref(), Some("options"));
        assert_eq!(node.state.expanded, expanded);
        assert!(node.children.is_empty());
        assert_eq!(
            node.actions.contains(&SemanticActionKind::Expand),
            expanded == Some(false) && !blocked
        );
        assert_eq!(
            node.actions.contains(&SemanticActionKind::Collapse),
            expanded == Some(true) && !blocked
        );
        assert_eq!(
            runtime.dispatch_semantic_action(sem_id, SemanticAction::Expand),
            expanded == Some(false) && !blocked
        );
        assert_eq!(
            runtime.dispatch_semantic_action(sem_id, SemanticAction::Collapse),
            expanded == Some(true) && !blocked
        );
    }
    assert_eq!(
        *calls.borrow(),
        [(1, "expand"), (2, "expand"), (4, "collapse")]
    );
}

#[test]
fn merged_clipboard_uses_only_current_explicit_handlers() {
    use incular_widgets::SizedBox;
    use std::cell::RefCell;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |version, registered: bool, blocked| {
        let mut control = Semantics::new(SizedBox::from_size(Size::new(25., 20.)))
            .label("editable region")
            .block_user_actions(blocked);
        if registered {
            let copy = Rc::clone(&calls);
            let cut = Rc::clone(&calls);
            let paste = Rc::clone(&calls);
            control = control
                .on_copy(move || copy.borrow_mut().push((version, "copy")))
                .on_cut(move || cut.borrow_mut().push((version, "cut")))
                .on_paste(move || paste.borrow_mut().push((version, "paste")));
        }
        let label = Semantics::new(SizedBox::from_size(Size::new(25., 20.))).label("selection");
        directional(MergeSemantics::new(Row::new([
            Widget::from(label),
            Widget::from(control),
        ])))
    };

    let mut runtime = Runtime::new(scene(1, true, false)).unwrap();
    frame(&mut runtime);
    let id = runtime.tree().semantics().root().unwrap();
    let root = runtime.tree().root().unwrap();
    let initial_revision = runtime.tree().semantics().revision();
    for (version, registered, blocked) in [
        (1, true, false),
        (2, true, false),
        (3, true, true),
        (4, false, false),
    ] {
        if version != 1 {
            runtime
                .schedule_update(root, scene(version, registered, blocked))
                .unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        assert_eq!(tree.roots(), &[id]);
        if version == 2 {
            assert_eq!(tree.revision(), initial_revision);
        }
        let node = tree.node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some("selection\neditable region"));
        for action in [
            SemanticAction::Copy,
            SemanticAction::Cut,
            SemanticAction::Paste,
        ] {
            assert_eq!(
                runtime
                    .tree()
                    .semantics()
                    .node(id)
                    .unwrap()
                    .actions
                    .contains(&action.kind()),
                registered && !blocked
            );
            assert_eq!(
                runtime.dispatch_semantic_action(id, action),
                registered && !blocked
            );
        }
    }
    assert_eq!(
        *calls.borrow(),
        [
            (1, "copy"),
            (1, "cut"),
            (1, "paste"),
            (2, "copy"),
            (2, "cut"),
            (2, "paste")
        ]
    );
}

#[test]
fn merged_slider_announces_and_changes_the_live_range_value() {
    use incular_semantics::{AttributedString, SemanticRole, StringAttribute};
    use incular_widgets::SizedBox;

    let spoken = |value, range| {
        AttributedString::try_with_attributes(
            format!("{value}%"),
            [StringAttribute::spell_out(range)],
        )
        .unwrap()
    };
    let level = Rc::new(Cell::new(40_i32));
    let scene = |blocked| {
        let value = level.get();
        let increase = level.clone();
        let decrease = level.clone();
        let label = Semantics::new(SizedBox::from_size(Size::new(25., 20.))).label("Volume");
        let slider = Semantics::new(SizedBox::from_size(Size::new(25., 20.)))
            .slider(true)
            .attributed_value(spoken(value, 0..2))
            .attributed_increased_value(spoken(value + 10, 1..2))
            .attributed_decreased_value(spoken(value - 10, 0..1))
            .block_user_actions(blocked)
            .on_increase(move || increase.set(increase.get() + 10))
            .on_decrease(move || decrease.set(decrease.get() - 10));
        directional(MergeSemantics::new(Row::new([
            Widget::from(label),
            Widget::from(slider),
        ])))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let id = runtime.tree().semantics().root().unwrap();
    let root = runtime.tree().root().unwrap();
    for (version, (value, blocked, request)) in [
        (40, false, SemanticAction::Increment),
        (50, false, SemanticAction::Decrement),
        (40, true, SemanticAction::Increment),
    ]
    .into_iter()
    .enumerate()
    {
        if version != 0 {
            runtime.schedule_update(root, scene(blocked)).unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        assert_eq!(tree.roots(), &[id]);
        let node = tree.node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some("Volume"));
        assert_eq!(node.value.as_deref(), Some(format!("{value}%").as_str()));
        assert_eq!(node.role, SemanticRole::Slider);
        assert_eq!(
            node.state.increased_value.as_deref(),
            Some(format!("{}%", value + 10).as_str())
        );
        assert_eq!(
            node.state.decreased_value.as_deref(),
            Some(format!("{}%", value - 10).as_str())
        );
        let attributes = node.state.text_attributes.as_ref().unwrap();
        assert_eq!(attributes.value, [StringAttribute::spell_out(0..2)]);
        assert_eq!(
            attributes.increased_value,
            [StringAttribute::spell_out(1..2)]
        );
        assert_eq!(
            attributes.decreased_value,
            [StringAttribute::spell_out(0..1)]
        );
        assert_eq!(
            node.actions.contains(&SemanticActionKind::Increment),
            !blocked
        );
        assert_eq!(
            node.actions.contains(&SemanticActionKind::Decrement),
            !blocked
        );
        assert_eq!(runtime.dispatch_semantic_action(id, request), !blocked);
    }
    assert_eq!(level.get(), 40);
}

#[test]
fn merged_screen_reader_focus_notifies_the_current_descendant() {
    use incular_widgets::SizedBox;
    use std::cell::RefCell;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let taps = Rc::new(RefCell::new(Vec::new()));
    let scene = |version, registered, blocked, outer_blocked| {
        let mut control = Semantics::new(SizedBox::from_size(Size::new(25., 20.)))
            .label("control")
            .block_user_actions(blocked);
        if registered {
            let gain = calls.clone();
            let lose = calls.clone();
            control = control
                .on_did_gain_accessibility_focus(move || gain.borrow_mut().push((version, "gain")))
                .on_did_lose_accessibility_focus(move || lose.borrow_mut().push((version, "lose")));
        }
        let tapped = taps.clone();
        let label = Semantics::new(SizedBox::from_size(Size::new(25., 20.)))
            .label("group")
            .on_tap(move || tapped.borrow_mut().push(version));
        let merged = MergeSemantics::new(Row::new([Widget::from(label), Widget::from(control)]));
        directional(Semantics::new(merged).block_user_actions(outer_blocked))
    };
    let mut runtime = Runtime::new(scene(1, true, false, false)).unwrap();
    frame(&mut runtime);
    let id = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("group\ncontrol"))
        .unwrap()
        .0;
    let root = runtime.tree().root().unwrap();
    let revision = runtime.tree().semantics().revision();
    for (version, registered, blocked, outer_blocked) in [
        (1, true, false, false),
        (2, true, false, false),
        (3, true, true, false),
        (4, true, false, true),
        (5, false, false, false),
    ] {
        if version > 1 {
            runtime
                .schedule_update(root, scene(version, registered, blocked, outer_blocked))
                .unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        if version == 2 {
            assert_eq!(tree.revision(), revision);
        }
        let node = tree.node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some("group\ncontrol"));
        assert!(!node.state.focused);
        for action in [
            SemanticAction::DidGainAccessibilityFocus,
            SemanticAction::DidLoseAccessibilityFocus,
        ] {
            assert_eq!(
                runtime
                    .tree()
                    .semantics()
                    .node(id)
                    .unwrap()
                    .actions
                    .contains(&action.kind()),
                registered
            );
            assert_eq!(runtime.dispatch_semantic_action(id, action), registered);
            assert!(!runtime.tree().semantics().node(id).unwrap().state.focused);
        }
        assert_eq!(
            runtime.dispatch_semantic_action(id, SemanticAction::Activate),
            !outer_blocked
        );
    }
    assert_eq!(*taps.borrow(), [1, 2, 3, 5]);
    assert_eq!(
        *calls.borrow(),
        [
            (1, "gain"),
            (1, "lose"),
            (2, "gain"),
            (2, "lose"),
            (3, "gain"),
            (3, "lose"),
            (4, "gain"),
            (4, "lose")
        ]
    );
}

#[test]
fn merged_explicit_input_focus_reaches_the_live_callback_unless_blocked() {
    use incular_widgets::{Column, Focus, FocusNode, SizedBox};
    use std::cell::RefCell;

    let focus = FocusNode::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |version, registered, blocked| {
        let mut control = Semantics::new(SizedBox::from_size(Size::new(25., 20.)))
            .label("control")
            .focusable(true)
            .block_user_actions(blocked);
        if registered {
            let focus = focus.clone();
            let calls = calls.clone();
            control = control.on_focus(move || {
                calls.borrow_mut().push(version);
                focus.request_focus();
            });
        }
        let label = Semantics::new(SizedBox::from_size(Size::new(25., 20.))).label("group");
        let group = MergeSemantics::new(Row::new([Widget::from(label), Widget::from(control)]));
        let target = Focus::new(SizedBox::from_size(Size::new(25., 20.))).node(focus.clone());
        directional(Column::new([Widget::from(group), Widget::from(target)]))
    };

    let mut runtime = Runtime::new(scene(1, true, false)).unwrap();
    frame(&mut runtime);
    let id = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("group\ncontrol"))
        .unwrap()
        .0;
    let root = runtime.tree().root().unwrap();
    assert!(!focus.has_primary_focus());
    for (version, registered, blocked) in [
        (1, true, false),
        (2, true, false),
        (3, true, true),
        (4, false, false),
    ] {
        if version > 1 {
            runtime
                .schedule_update(root, scene(version, registered, blocked))
                .unwrap();
            frame(&mut runtime);
        }
        let node = runtime.tree().semantics().node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some("group\ncontrol"));
        assert_eq!(
            node.actions.contains(&SemanticAction::Focus.kind()),
            registered && !blocked
        );
        assert_eq!(
            runtime.dispatch_semantic_action(id, SemanticAction::Focus),
            registered && !blocked
        );
        frame(&mut runtime);
        assert!(focus.has_primary_focus());
    }
    assert_eq!(*calls.borrow(), [1, 2]);
}

#[test]
fn merged_explicit_show_on_screen_does_not_require_a_viewport() {
    use incular_widgets::SizedBox;
    use std::cell::RefCell;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |version, blocked, present| {
        let mut control = Semantics::new(SizedBox::from_size(Size::new(25., 20.)))
            .label("custom reveal")
            .block_user_actions(blocked);
        if present {
            let called = calls.clone();
            control = control.on_show_on_screen(move || called.borrow_mut().push(version));
        }
        let label = Semantics::new(SizedBox::from_size(Size::new(25., 20.))).label("group");
        directional(MergeSemantics::new(Row::new([
            Widget::from(label),
            Widget::from(control),
        ])))
    };
    let mut runtime = Runtime::new(scene(1, false, true)).unwrap();
    frame(&mut runtime);
    let id = runtime.tree().semantics().root().unwrap();
    let root = runtime.tree().root().unwrap();
    for (version, blocked, present) in [
        (1, false, true),
        (2, false, true),
        (3, true, true),
        (4, false, false),
    ] {
        if version > 1 {
            runtime
                .schedule_update(root, scene(version, blocked, present))
                .unwrap();
            frame(&mut runtime);
        }
        let node = runtime.tree().semantics().node(id).unwrap();
        assert_eq!(node.label.as_deref(), Some("group\ncustom reveal"));
        assert_eq!(
            node.actions.contains(&SemanticAction::ShowOnScreen.kind()),
            present && !blocked,
        );
        assert_eq!(
            runtime.dispatch_semantic_action(id, SemanticAction::ShowOnScreen),
            present && !blocked
        );
    }
    assert_eq!(*calls.borrow(), [1, 2]);
}

#[test]
fn merged_text_editing_and_scroll_dispatch_payloads_to_current_handlers() {
    use incular_widgets::SizedBox;
    use std::cell::RefCell;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |version, registered, blocked| {
        let mut control = Semantics::new(SizedBox::from_size(Size::new(25., 20.)))
            .label("custom editor")
            .block_user_actions(blocked);
        if registered {
            let observe = || {
                let calls = calls.clone();
                move |action| calls.borrow_mut().push((version, action))
            };
            let text = observe();
            let selection = observe();
            let next_character = observe();
            let previous_character = observe();
            let next_word = observe();
            let previous_word = observe();
            let scroll = observe();
            control = control
                .on_set_text(move |value| text(SemanticAction::SetText(value)))
                .on_set_selection(move |value| {
                    selection(SemanticAction::SetSelection {
                        base: value.base,
                        extent: value.extent,
                    })
                })
                .on_move_cursor_forward_by_character(move |extend_selection| {
                    next_character(SemanticAction::MoveCursorForwardByCharacter {
                        extend_selection,
                    })
                })
                .on_move_cursor_backward_by_character(move |extend_selection| {
                    previous_character(SemanticAction::MoveCursorBackwardByCharacter {
                        extend_selection,
                    })
                })
                .on_move_cursor_forward_by_word(move |extend_selection| {
                    next_word(SemanticAction::MoveCursorForwardByWord { extend_selection })
                })
                .on_move_cursor_backward_by_word(move |extend_selection| {
                    previous_word(SemanticAction::MoveCursorBackwardByWord { extend_selection })
                })
                .on_scroll_to_offset(move |x, y| scroll(SemanticAction::ScrollToOffset { x, y }));
        }

        directional(MergeSemantics::new(Row::new([
            Widget::from(Semantics::new(SizedBox::from_size(Size::new(25., 20.))).label("group")),
            Widget::from(control),
        ])))
    };
    let command_list = [
        SemanticAction::SetText("a🦀b".into()),
        // The pinned Dart probe uses base 3 because its offsets are UTF-16.
        SemanticAction::SetSelection { base: 5, extent: 1 },
        SemanticAction::MoveCursorForwardByCharacter {
            extend_selection: true,
        },
        SemanticAction::MoveCursorBackwardByCharacter {
            extend_selection: false,
        },
        SemanticAction::MoveCursorForwardByWord {
            extend_selection: false,
        },
        SemanticAction::MoveCursorBackwardByWord {
            extend_selection: true,
        },
        SemanticAction::ScrollToOffset {
            x: 123.000000001,
            y: -37.123456789,
        },
    ];
    let mut runtime = Runtime::new(scene(1, true, false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let id = runtime.tree().semantics().root().unwrap();
    let before_revision = runtime.tree().semantics().revision();
    let before_focus = runtime.focused_element();

    for (version, registered, blocked) in [
        (1, true, false),
        (2, true, false),
        (3, true, true),
        (4, false, false),
    ] {
        if version != 1 {
            runtime
                .schedule_update(root, scene(version, registered, blocked))
                .unwrap();
            frame(&mut runtime);
        }
        let tree = runtime.tree().semantics();
        assert_eq!(tree.roots(), &[id]);
        if version == 2 {
            assert_eq!(tree.revision(), before_revision);
        }
        let node = tree.node(id).unwrap();
        assert!(node.children.is_empty());
        assert_eq!(node.label.as_deref(), Some("group\ncustom editor"));
        for action in command_list.iter().cloned() {
            assert_eq!(
                runtime
                    .tree()
                    .semantics()
                    .node(id)
                    .unwrap()
                    .actions
                    .contains(&action.kind()),
                registered && !blocked,
                "{action:?}"
            );
            assert_eq!(
                runtime.dispatch_semantic_action(id, action),
                registered && !blocked
            );
        }
        assert!(
            !runtime.dispatch_semantic_action(
                id,
                SemanticAction::ScrollToOffset { x: f64::NAN, y: 0. }
            )
        );
        assert_eq!(runtime.focused_element(), before_focus);
    }
    let expected: Vec<_> = [1, 2]
        .into_iter()
        .flat_map(|version| {
            command_list
                .iter()
                .cloned()
                .map(move |action| (version, action))
        })
        .collect();
    assert_eq!(*calls.borrow(), expected);
}

#[test]
fn merging_a_password_editor_never_publishes_its_unmasked_value() {
    use incular_semantics::Role;
    use incular_text::TextEditingController;
    use incular_widgets::{EditableText, SizedBox};

    let controller = TextEditingController::with_text("secret");
    let mut runtime = Runtime::new(directional(MergeSemantics::new(Row::new([
        Widget::from(Semantics::new(SizedBox::square(20.)).label("password")),
        Widget::from(
            EditableText::new(controller)
                .size(Size::new(140., 20.))
                .obscure_text(true)
                .autofocus(true),
        ),
    ]))))
    .unwrap();
    frame(&mut runtime);
    let tree = runtime.tree().semantics();
    let node = tree.node(tree.root().unwrap()).unwrap();
    assert_eq!(node.role, Role::TextField);
    assert_eq!(node.label.as_deref(), Some("password"));
    assert!(node.state.obscured);
    assert_eq!(node.value.as_deref(), Some("••••••"));
}

#[test]
fn a_merge_does_not_route_an_ambiguous_edit_to_either_of_two_fields() {
    use incular_text::TextEditingController;
    use incular_widgets::EditableText;

    let first = TextEditingController::with_text("one");
    let second = TextEditingController::with_text("two");
    let mut runtime = Runtime::new(directional(MergeSemantics::new(Row::new([
        Widget::from(
            EditableText::new(first.clone())
                .size(Size::new(140., 20.))
                .autofocus(true),
        ),
        Widget::from(EditableText::new(second.clone()).size(Size::new(140., 20.))),
    ]))))
    .unwrap();
    frame(&mut runtime);
    let tree = runtime.tree().semantics();
    let id = tree.root().unwrap();
    let node = tree.node(id).unwrap();
    assert!(!node.actions.contains(&SemanticActionKind::SetText));
    assert!(!runtime.dispatch_semantic_action(id, SemanticAction::SetText("unexpected".into())));
    assert_eq!(first.text(), "one");
    assert_eq!(second.text(), "two");
}

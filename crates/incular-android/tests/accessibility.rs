//! What a screen reader is told about a semantic tree. Kotlin only copies it.

use incular_accessibility::{
    CheckedState, CustomSemanticsAction, Role, SemanticAction, SemanticActionKind,
    SemanticAnnotationFlag, SemanticNode, SemanticNodeId, SemanticScrollAxis,
    SemanticScrollMetrics, SemanticState, SemanticTableInfo, SemanticsTree, StringAttribute,
    TextSelection,
};
use incular_android::accessibility::{
    AccessibilityBridge, ActionArguments, Checked, Collection, CollectionItem, ContentChange,
    NodeFlags, Performed, ROOT, SpeechSpan, SpeechSpanKind, ValueRange, VirtualEvent,
    VirtualEventKind, VirtualNode, VisibleItems, action, encode_events,
};
use incular_core::{ArenaId, Offset, Rect, Size};

fn node(role: Role) -> SemanticNode {
    SemanticNode {
        id: SemanticNodeId(ArenaId::from_parts(0, 0)),
        role,
        label: None,
        value: None,
        description: None,
        bounds: Rect::from_origin_size(Offset::new(10., 20.), Size::new(100., 30.)),
        state: SemanticState::default(),
        actions: vec![],
        children: vec![],
    }
}

fn text(label: &str) -> SemanticNode {
    SemanticNode {
        label: Some(label.into()),
        ..node(Role::Text)
    }
}

/// A tree and the bridge that follows it, at two pixels per logical pixel.
struct Page {
    tree: SemanticsTree,
    root: SemanticNodeId,
    bridge: AccessibilityBridge,
}

impl Page {
    fn new(children: impl IntoIterator<Item = SemanticNode>) -> (Self, Vec<SemanticNodeId>) {
        let mut tree = SemanticsTree::new();
        let ids: Vec<_> = children
            .into_iter()
            .map(|child| tree.insert(child))
            .collect();
        let root = tree.insert(SemanticNode {
            children: ids.clone(),
            bounds: Rect::from_origin_size(Offset::ZERO, Size::new(200., 400.)),
            ..node(Role::GenericContainer)
        });
        tree.set_root(Some(root));
        let mut bridge = AccessibilityBridge::new();
        bridge.set_enabled(true);
        bridge.set_metrics([400, 800], 2.);
        let mut page = Self { tree, root, bridge };
        page.sync();
        (page, ids)
    }

    fn single(child: SemanticNode) -> (Self, SemanticNodeId, i32) {
        let (mut page, ids) = Self::new([child]);
        let id = page.id(ids[0]);
        (page, ids[0], id)
    }

    fn sync(&mut self) -> Vec<VirtualEvent> {
        let projection = self.bridge.projection().expect("the bridge is on");
        match projection.sync(&self.tree) {
            Some(update) => self.bridge.apply(update),
            None => Vec::new(),
        }
    }

    fn id(&mut self, node: SemanticNodeId) -> i32 {
        let native = self.bridge.projection().unwrap().native_node_id(node);
        i32::try_from(native.expect("a published node")).unwrap()
    }

    fn change(
        &mut self,
        id: SemanticNodeId,
        change: impl FnOnce(&mut SemanticNode),
    ) -> Vec<VirtualEventKind> {
        let mut node = self.tree.node(id).unwrap().clone();
        change(&mut node);
        self.tree.update(id, node);
        let events = self.sync();
        // Every update tells Android to forget what it knew.
        assert!(events.contains(&VirtualEvent {
            node: ROOT,
            kind: VirtualEventKind::ContentChanged(ContentChange::Subtree),
        }));
        events
            .into_iter()
            .filter(|event| event.node != ROOT)
            .map(|event| event.kind)
            .collect()
    }

    fn act(&mut self, id: i32, action: i32) -> Performed {
        self.bridge.perform(id, action, &ActionArguments::default())
    }

    fn described(&mut self, id: i32) -> VirtualNode {
        self.bridge.describe(id).expect("a virtual view")
    }
}

fn describe(node: SemanticNode) -> VirtualNode {
    let (mut page, _, id) = Page::single(node);
    page.described(id)
}

fn action_ids(node: &VirtualNode) -> Vec<i32> {
    node.actions.iter().map(|action| action.id).collect()
}

fn spoken(text: Option<&incular_android::accessibility::SpokenText>) -> Option<&str> {
    text.map(|spoken| spoken.text.as_str())
}

#[test]
fn views_hang_together_and_hide_what_is_off_screen() {
    let mut hidden = text("Later");
    hidden.state.hidden = true;
    let (mut page, ids) = Page::new([text("One"), text("Two"), hidden]);
    let [one, two, _] = [0, 1, 2].map(|index| page.id(ids[index]));
    let root = page.id(page.root);

    let host = page.described(ROOT);
    assert_eq!(host.parent, None);
    assert_eq!(host.children, [root]);
    assert_eq!(host.bounds, [0, 0, 400, 800]);
    assert_eq!(page.described(root).parent, Some(ROOT));
    assert_eq!(page.described(root).children, [one, two]);

    let second = page.described(two);
    assert_eq!(second.parent, Some(root));
    assert_eq!(second.traversal_after, Some(one));
    assert_eq!(second.bounds, [20, 40, 220, 100]);
    assert_eq!(second.parent_bounds, [0, 0, 400, 800]);
    assert_eq!(spoken(second.description.as_ref()), Some("Two"));
    assert!(page.bridge.describe(99).is_none());
}

#[test]
fn a_view_is_announced_as_the_android_widget_it_works_like() {
    let with_state = |role, change: fn(&mut SemanticState)| {
        let mut node = node(role);
        change(&mut node.state);
        node
    };
    let cases = [
        (node(Role::Button), "android.widget.Button"),
        (node(Role::Link), "android.widget.Button"),
        (
            with_state(Role::Link, |state| {
                state.link_url = Some("https://incular.dev".into());
            }),
            "android.view.View",
        ),
        (node(Role::Image), "android.widget.ImageView"),
        (node(Role::TextField), "android.widget.EditText"),
        (
            with_state(Role::TextField, |state| state.read_only = true),
            "android.view.View",
        ),
        (
            with_state(Role::Checkbox, |state| {
                state.checked = Some(CheckedState::Checked);
            }),
            "android.widget.CheckBox",
        ),
        (
            with_state(Role::Radio, |state| {
                state.checked = Some(CheckedState::Checked);
            }),
            "android.widget.RadioButton",
        ),
        (
            with_state(Role::Switch, |state| {
                state.checked = Some(CheckedState::Checked);
            }),
            "android.widget.Switch",
        ),
        (
            with_state(Role::GenericContainer, |state| state.toggled = Some(true)),
            "android.widget.Switch",
        ),
        (node(Role::Slider), "android.widget.SeekBar"),
        (node(Role::ProgressBar), "android.widget.ProgressBar"),
        (node(Role::Menu), "android.widget.Spinner"),
        (node(Role::MenuItem), "android.view.MenuItem"),
        (node(Role::List), "android.widget.ListView"),
        (node(Role::RadioGroup), "android.widget.RadioGroup"),
        (text("Plain"), "android.view.View"),
    ];
    for (node, class) in cases {
        let role = node.role;
        assert_eq!(describe(node).class_name, class, "{role:?}");
    }
}

#[test]
fn states_become_android_properties() {
    let mut toggle = text("Wifi");
    toggle.state.toggled = Some(true);
    toggle.state.enabled = false;
    toggle.state.has_enabled_state = true;
    toggle.state.selected = true;
    let toggle = describe(toggle);
    assert_eq!(toggle.checked, Some(Checked::On));
    assert!(!toggle.flags.contains(NodeFlags::ENABLED));
    assert!(toggle.flags.contains(NodeFlags::SELECTED));

    let mut partial = node(Role::Checkbox);
    partial.state.checked = Some(CheckedState::Indeterminate);
    assert_eq!(describe(partial).checked, Some(Checked::Partly));

    let mut title = text("Settings");
    title.role = Role::Heading;
    title.state.live_region = true;
    title.state.identifier = Some("title".into());
    let title = describe(title);
    assert!(
        title
            .flags
            .contains(NodeFlags::HEADING | NodeFlags::LIVE_REGION)
    );
    assert_eq!(title.identifier.as_deref(), Some("title"));

    let mut section = text("More");
    section.state.expanded = Some(false);
    section.actions = vec![SemanticActionKind::Expand];
    let section = describe(section);
    assert_eq!(section.expanded, Some(false));
    assert!(action_ids(&section).contains(&action::EXPAND));
}

#[test]
fn only_views_with_something_to_say_or_do_take_the_focus() {
    let focusable = |node| describe(node).flags.contains(NodeFlags::FOCUSABLE);
    assert!(focusable(text("Hello")));
    assert!(!focusable(node(Role::GenericContainer)));
    let mut scroller = node(Role::ScrollView);
    scroller.actions = vec![SemanticActionKind::ScrollUp];
    assert!(!focusable(scroller), "a bare scroller is passed over");
    let mut tapped = node(Role::GenericContainer);
    tapped.actions = vec![SemanticActionKind::Activate];
    assert!(focusable(tapped));
    let mut page = text("Page");
    page.state
        .annotation_flags
        .set(SemanticAnnotationFlag::ScopesRoute, true);
    let page = describe(page);
    assert!(!page.flags.contains(NodeFlags::FOCUSABLE));
    assert!(!page.flags.contains(NodeFlags::IMPORTANT));
    assert_eq!(page.description, None);
}

#[test]
fn what_a_view_says_joins_its_value_label_and_hint() {
    let mut volume = text("Volume");
    volume.value = Some("50%".into());
    volume.description = Some("Swipe to change".into());
    volume.state.tooltip = Some("Loudness".into());
    let volume = describe(volume);
    assert_eq!(
        spoken(volume.description.as_ref()),
        Some("50%, Volume, Swipe to change")
    );
    assert_eq!(volume.tooltip.as_deref(), Some("Loudness"));

    let mut icon = node(Role::Image);
    icon.state.tooltip = Some("Search".into());
    assert_eq!(spoken(describe(icon).description.as_ref()), Some("Search"));
}

#[test]
fn speech_instructions_move_with_the_joined_text() {
    let mut code = text("AB");
    code.value = Some("é1".into());
    code.state.locale = Some("fr".into());
    code.state.text_attributes = Some(
        incular_accessibility::SemanticTextAttributes {
            label: vec![StringAttribute::SpellOut { range: 0..2 }],
            ..Default::default()
        }
        .into(),
    );
    let (mut page, _, id) = Page::single(code);
    let locale = |range| SpeechSpan {
        range,
        kind: SpeechSpanKind::Locale("fr".into()),
    };
    let description = page.described(id).description.unwrap();
    assert_eq!(description.text, "é1, AB");
    assert_eq!(
        description.spans,
        [
            locale(0..2),
            SpeechSpan {
                range: 4..6,
                kind: SpeechSpanKind::SpellOut
            },
            locale(4..6),
        ]
    );

    let (mut page, _, id) = Page::single(text("Hello"));
    page.bridge.set_locale("de-DE".into());
    assert_eq!(
        page.described(id).description.unwrap().spans[0].kind,
        SpeechSpanKind::Locale("de-DE".into()),
        "a view that names no language has the app's"
    );
}

#[test]
fn a_dialog_offers_the_dismiss_gesture_if_it_can_close() {
    let dialog = |actions| SemanticNode {
        label: Some("Delete?".into()),
        actions,
        ..node(Role::AlertDialog)
    };
    let (mut page, semantic, id) = Page::single(dialog(vec![SemanticActionKind::Dismiss]));
    let described = page.described(id);
    assert!(action_ids(&described).contains(&action::DISMISS));
    assert!(described.flags.contains(NodeFlags::DISMISSABLE));
    let request = page.act(id, action::DISMISS).request.expect("a request");
    assert_eq!(
        (request.node, request.action),
        (semantic, SemanticAction::Dismiss)
    );
    let described = describe(dialog(vec![]));
    assert!(!action_ids(&described).contains(&action::DISMISS));
}

#[test]
fn a_slider_tells_its_range() {
    let range = |value: Option<&str>, role| {
        let mut slider = node(role);
        slider.value = value.map(str::to_owned);
        slider.state.numeric_min = Some(10.);
        slider.state.numeric_max = Some(20.);
        describe(slider).range
    };
    let known = |current| {
        Some(ValueRange::Known {
            minimum: 10.,
            maximum: 20.,
            current,
        })
    };
    assert_eq!(range(Some("12.5"), Role::Slider), known(12.5));
    assert_eq!(range(Some("50%"), Role::Slider), known(15.));
    assert_eq!(range(Some("loud"), Role::Slider), Some(ValueRange::Unknown));
    assert_eq!(range(None, Role::ProgressBar), None);
    assert_eq!(range(Some("12"), Role::Text), None);
}

fn field(value: &str, base: usize, extent: usize) -> SemanticNode {
    let mut field = text("Name");
    field.role = Role::TextField;
    field.value = Some(value.into());
    field.description = Some("Your name".into());
    field.state.selection = Some(TextSelection { base, extent });
    field.state.focusable = true;
    field.actions = vec![
        SemanticActionKind::SetSelection,
        SemanticActionKind::SetText,
        SemanticActionKind::MoveCursorForwardByCharacter,
        SemanticActionKind::MoveCursorBackwardByCharacter,
        SemanticActionKind::MoveCursorForwardByWord,
        SemanticActionKind::MoveCursorBackwardByWord,
    ];
    field
}

fn focused(mut node: SemanticNode) -> SemanticNode {
    node.state.focused = true;
    node
}

#[test]
fn a_field_has_a_text_a_hint_and_a_selection() {
    let mut limited = field("😀b", 4, 5);
    limited.state.max_value_length = Some(10);
    limited.state.current_value_length = Some(2);
    let described = describe(limited);
    assert_eq!(spoken(described.text.as_ref()), Some("😀b"));
    assert_eq!(spoken(described.hint.as_ref()), Some("Name, Your name"));
    assert_eq!(described.description, None);
    assert_eq!(described.text_selection, Some([2, 3]));
    assert_eq!(
        described.movement_granularities,
        action::BY_CHARACTER | action::BY_WORD
    );
    assert_eq!(described.maximum_text_length, Some(11));
    assert!(described.flags.contains(NodeFlags::EDITABLE));
}

#[test]
fn a_password_shows_only_its_length() {
    let mut password = field("sé😀", 3, 7);
    password.state.obscured = true;
    let (mut page, node, id) = Page::single(password);
    let described = page.described(id);
    assert_eq!(spoken(described.text.as_ref()), Some("••••"));
    assert_eq!(described.text_selection, Some([2, 4]));
    assert!(described.flags.contains(NodeFlags::PASSWORD));

    let arguments = ActionArguments {
        selection: Some([1, 2]),
        ..ActionArguments::default()
    };
    let request = page
        .bridge
        .perform(id, action::SET_SELECTION, &arguments)
        .request
        .unwrap();
    assert_eq!(request.node, node);
    assert_eq!(
        request.action,
        SemanticAction::SetSelection { base: 1, extent: 3 },
        "the field counts its own bytes, not the bullets'"
    );
}

#[test]
fn typing_reports_the_part_that_changed() {
    let (mut page, node, id) = Page::single(focused(field("hello", 5, 5)));
    let events = page.change(node, |node| {
        node.value = Some("help".into());
        node.state.selection = Some(TextSelection { base: 4, extent: 4 });
    });
    assert_eq!(
        events,
        [
            VirtualEventKind::TextChanged {
                before: "hello".into(),
                after: "help".into(),
                from: 3,
                removed: 2,
                added: 1,
            },
            VirtualEventKind::TextSelectionChanged {
                text: "help".into(),
                base: 4,
                extent: 4,
            },
        ]
    );
    assert_eq!(page.bridge.find_focus(true), Some(id));

    let arguments = ActionArguments {
        text: Some("new".into()),
        ..ActionArguments::default()
    };
    let performed = page.bridge.perform(id, action::SET_TEXT, &arguments);
    assert_eq!(
        performed.request.unwrap().action,
        SemanticAction::SetText("new".into())
    );
    let events = page.change(node, |node| node.value = Some("new".into()));
    assert_eq!(events, [], "the reader wrote it, so it hears nothing back");
}

#[test]
fn the_caret_moves_before_the_field_answers() {
    let text = "one two three\nfour";
    let cases = [
        (action::BY_CHARACTER, true, 5, 6),
        (action::BY_CHARACTER, false, 5, 4),
        // As in Flutter, the end of the next word, not of this one.
        (action::BY_WORD, true, 1, 7),
        (action::BY_WORD, false, 6, 4),
        (action::BY_LINE, true, 2, 13),
        (action::BY_LINE, false, 16, 13),
        (action::BY_PARAGRAPH, true, 2, 18),
        (action::BY_PARAGRAPH, false, 2, 0),
    ];
    for (granularity, forward, from, to) in cases {
        let (mut page, _, id) = Page::single(field(text, from, from));
        let arguments = ActionArguments {
            granularity,
            ..ActionArguments::default()
        };
        let action = if forward {
            action::NEXT_AT_GRANULARITY
        } else {
            action::PREVIOUS_AT_GRANULARITY
        };
        let performed = page.bridge.perform(id, action, &arguments);
        assert!(performed.handled);
        assert_eq!(
            performed.events,
            [VirtualEvent {
                node: id,
                kind: VirtualEventKind::TextSelectionChanged {
                    text: text.into(),
                    base: to,
                    extent: to,
                },
            }],
            "granularity {granularity}, forward {forward}"
        );
    }
}

#[test]
fn a_scroller_moves_in_the_direction_it_can() {
    for (kinds, forward, backward) in [
        (
            [SemanticActionKind::ScrollUp, SemanticActionKind::ScrollDown],
            SemanticAction::ScrollUp,
            SemanticAction::ScrollDown,
        ),
        (
            [
                SemanticActionKind::ScrollLeft,
                SemanticActionKind::ScrollRight,
            ],
            SemanticAction::ScrollLeft,
            SemanticAction::ScrollRight,
        ),
    ] {
        let mut scroller = node(Role::ScrollView);
        scroller.actions = kinds.to_vec();
        let (mut page, _, id) = Page::single(scroller);
        assert!(page.described(id).flags.contains(NodeFlags::SCROLLABLE));
        let next = page.act(id, action::SCROLL_FORWARD).request.unwrap();
        assert_eq!(next.action, forward);
        let previous = page.act(id, action::SCROLL_BACKWARD).request.unwrap();
        assert_eq!(previous.action, backward);
    }
}

#[test]
fn adjusting_a_slider_shows_its_next_value_at_once() {
    let mut slider = node(Role::Slider);
    slider.value = Some("50%".into());
    slider.state.increased_value = Some("60%".into());
    slider.actions = vec![SemanticActionKind::Increment];
    let (mut page, _, id) = Page::single(slider);
    assert!(
        page.act(id, action::CLICK).handled,
        "TalkBack only visits sliders it can click"
    );
    let performed = page.act(id, action::SCROLL_FORWARD);
    assert_eq!(performed.request.unwrap().action, SemanticAction::Increment);
    assert_eq!(
        performed.events[0].kind,
        VirtualEventKind::Selected { label: None }
    );
    let described = page.described(id);
    assert_eq!(spoken(described.description.as_ref()), Some("60%"));
    assert!(!page.act(id, action::SCROLL_BACKWARD).handled);
}

#[test]
fn custom_actions_and_hints_are_named() {
    let archive = CustomSemanticsAction::new("Archive").get_identifier();
    let hint = CustomSemanticsAction::overriding_action(SemanticActionKind::Activate, "open it")
        .get_identifier();
    let mut row = text("Mail");
    row.actions = vec![SemanticActionKind::Activate, SemanticActionKind::Custom];
    row.state.custom_actions = vec![archive, hint].into();
    let (mut page, _, id) = Page::single(row);
    let actions = page.described(id).actions;
    let click = actions.iter().find(|action| action.id == action::CLICK);
    assert_eq!(click.unwrap().label.as_deref(), Some("open it"));
    let named = actions
        .iter()
        .find(|action| action.label.as_deref() == Some("Archive"))
        .unwrap()
        .id;
    let request = page.act(id, named).request.unwrap();
    assert_eq!(request.action, SemanticAction::Custom(archive));
}

#[test]
fn the_reader_focus_is_told_to_the_app_and_leaves_with_its_view() {
    let (mut page, ids) = Page::new([text("One"), text("Two")]);
    let one = page.id(ids[0]);
    let performed = page.act(one, action::ACCESSIBILITY_FOCUS);
    assert!(performed.handled);
    assert_eq!(
        performed.events[0].kind,
        VirtualEventKind::AccessibilityFocused
    );
    assert_eq!(page.bridge.find_focus(false), Some(one));
    let described = page.described(one);
    assert!(described.flags.contains(NodeFlags::ACCESSIBILITY_FOCUSED));
    assert!(action_ids(&described).contains(&action::CLEAR_ACCESSIBILITY_FOCUS));

    let root = page.root;
    page.tree.remove(ids[0]);
    let mut node = page.tree.node(root).unwrap().clone();
    node.children = vec![ids[1]];
    page.tree.update(root, node);
    let events = page.sync();
    assert_eq!(events[0].node, one);
    assert_eq!(events[0].kind, VirtualEventKind::AccessibilityFocusCleared);
    assert_eq!(page.bridge.find_focus(false), None);
}

#[test]
fn changes_the_user_cannot_see_are_reported() {
    let mut toggle = text("Wifi");
    toggle.state.toggled = Some(false);
    let (mut page, node, id) = Page::single(toggle);
    assert_eq!(
        page.change(node, |node| node.state.toggled = Some(true)),
        [VirtualEventKind::ContentChanged(ContentChange::Checked)]
    );
    page.act(id, action::ACCESSIBILITY_FOCUS);
    assert_eq!(
        page.change(node, |node| node.state.selected = true),
        [VirtualEventKind::Selected {
            label: Some("Wifi".into())
        }]
    );

    let mut status = text("0 new");
    status.state.live_region = true;
    let (mut page, node, _) = Page::single(status);
    assert_eq!(
        page.change(node, |node| node.label = Some("1 new".into())),
        [VirtualEventKind::ContentChanged(ContentChange::Subtree)]
    );
    assert_eq!(
        page.change(node, |node| node.bounds.origin.y += 5.),
        [],
        "a move is no news"
    );
}

#[test]
fn a_list_reports_where_it_is() {
    let list = |offset, maximum| {
        let mut list = node(Role::ScrollView);
        list.actions = vec![SemanticActionKind::ScrollUp];
        list.state.has_implicit_scrolling = true;
        list.state.scroll_metrics = Some(SemanticScrollMetrics {
            axis: SemanticScrollAxis::Vertical,
            reverse: false,
            offset,
            minimum: 0.,
            maximum,
            child_count: Some(100),
            first_visible_index: Some(7),
        });
        list
    };
    let mut tree = SemanticsTree::new();
    let rows = ["a", "b"].map(|label| tree.insert(text(label)));
    let id = tree.insert(SemanticNode {
        children: rows.to_vec(),
        ..list(0., 5000.)
    });
    tree.set_root(Some(id));
    let mut bridge = AccessibilityBridge::new();
    bridge.set_enabled(true);
    let mut page = Page {
        tree,
        root: id,
        bridge,
    };
    page.sync();
    let native = page.id(id);
    let second = page.id(rows[1]);
    assert_eq!(
        page.described(native).class_name,
        "android.widget.ScrollView"
    );
    assert_eq!(
        page.described(native).collection,
        Some(Collection {
            rows: 100,
            columns: 1
        })
    );
    assert_eq!(
        page.described(second).collection_item,
        Some(CollectionItem {
            row: 1,
            column: 0,
            heading: false
        })
    );

    let items = Some(VisibleItems {
        count: 100,
        first: 7,
        last: 8,
    });
    for (offset, maximum, expected) in [
        (400., 5000., (400, 5000)),
        (80_000., f64::INFINITY, (70_000, 100_000)),
    ] {
        let metrics = list(offset, maximum).state.scroll_metrics;
        let events = page.change(id, |node| node.state.scroll_metrics = metrics);
        assert_eq!(
            events,
            [VirtualEventKind::Scrolled {
                horizontal: false,
                position: expected.0,
                maximum: expected.1,
                items,
            }]
        );
    }
}

#[test]
fn a_new_page_is_announced_by_its_name() {
    let route = |name: Option<&str>| {
        let mut route = node(Role::GenericContainer);
        let flags = &mut route.state.annotation_flags;
        flags.set(SemanticAnnotationFlag::ScopesRoute, true);
        if let Some(name) = name {
            flags.set(SemanticAnnotationFlag::NamesRoute, true);
            route.label = Some(name.into());
        }
        route
    };
    let (mut page, _) = Page::new([route(Some("Home"))]);
    for (name, title) in [(Some("Details"), "Details"), (None, " ")] {
        let added = page.tree.insert(route(name));
        let root = page.root;
        let mut node = page.tree.node(root).unwrap().clone();
        node.children.push(added);
        page.tree.update(root, node);
        let events = page.sync();
        let id = page.id(added);
        assert!(events.contains(&VirtualEvent {
            node: id,
            kind: VirtualEventKind::PaneTitle(title.into()),
        }));
    }
    let events = page.sync();
    assert_eq!(events, []);
}

#[test]
fn an_exploring_finger_enters_and_leaves_views() {
    let (mut page, ids) = Page::new([text("One"), text("Two")]);
    let [one, two] = [0, 1].map(|index| page.id(ids[index]));
    let event = |node, kind| VirtualEvent { node, kind };
    assert_eq!(
        page.bridge.hover(Some(ids[0])),
        [event(one, VirtualEventKind::HoverEntered)]
    );
    assert_eq!(page.bridge.hover(Some(ids[0])), []);
    assert_eq!(
        page.bridge.hover(Some(ids[1])),
        [
            event(two, VirtualEventKind::HoverEntered),
            event(one, VirtualEventKind::HoverExited),
        ]
    );
    page.described(one);
    assert!(page.bridge.is_in_use());
    assert_eq!(
        page.bridge.stop_reading(),
        [event(two, VirtualEventKind::HoverExited)]
    );
    assert!(!page.bridge.is_in_use());
}

#[test]
fn nothing_is_described_while_nobody_listens() {
    let (mut page, _, id) = Page::single(text("One"));
    page.bridge.set_enabled(false);
    assert!(page.bridge.projection().is_none());
    assert!(page.bridge.describe(id).is_none());
    assert!(!page.act(id, action::CLICK).handled);
}

#[test]
fn kotlin_reads_numbers_and_utf16_text() {
    let event = VirtualEvent {
        node: 7,
        kind: VirtualEventKind::Announced("é😀".into()),
    };
    let bytes = encode_events(&[event]);
    let int = |at: usize| i32::from_le_bytes(bytes[at * 4..at * 4 + 4].try_into().unwrap());
    // One event: its view, its code, ten numbers, and two texts.
    assert_eq!([int(0), int(1), int(2)], [1, 7, -1]);
    assert_eq!(int(13), 3, "UTF-16 units");
    let units: Vec<u16> = bytes[56..62]
        .chunks(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    assert_eq!(String::from_utf16(&units).unwrap(), "é😀");
    assert_eq!(&bytes[62..], (-1_i32).to_le_bytes());
}

#[test]
fn a_native_view_is_reached_through_its_widget() {
    let mut embedded = node(Role::GenericContainer);
    embedded.state.platform_view_id = Some(7);
    let (mut page, ids) = Page::new([embedded, text("Below")]);
    let [map, below] = [ids[0], ids[1]].map(|id| page.id(id));
    assert_eq!(page.described(map).platform_view, Some(7));
    assert_eq!(page.described(below).platform_view, None);

    // A dialog leaves the page behind it out of the tree.
    page.change(page.root, |root| root.children = vec![ids[1]]);
    page.tree.remove(ids[0]);
    page.sync();
    assert_eq!(page.bridge.take_closed_platform_views(), [7]);
    assert!(page.bridge.take_closed_platform_views().is_empty());
}

#[test]
fn a_table_reports_its_size_and_its_cells_their_place() {
    let mut tree = SemanticsTree::new();
    let mut header = SemanticNode {
        label: Some("Price".into()),
        ..node(Role::ColumnHeader)
    };
    header.state.table = Some(Box::new(SemanticTableInfo::cell(0, 1)));
    let mut cell = SemanticNode {
        label: Some("Price: 4".into()),
        ..node(Role::Cell)
    };
    cell.state.table = Some(Box::new(SemanticTableInfo::cell(700, 1)));
    let cells = [header, cell].map(|node| tree.insert(node));
    let mut table = node(Role::Table);
    table.state.table = Some(Box::new(SemanticTableInfo::size(1001, 3)));
    table.children = cells.to_vec();
    let id = tree.insert(table);
    tree.set_root(Some(id));
    let mut bridge = AccessibilityBridge::new();
    bridge.set_enabled(true);
    let mut page = Page {
        tree,
        root: id,
        bridge,
    };
    page.sync();
    let native = page.id(id);
    assert_eq!(
        page.described(native).collection,
        Some(Collection {
            rows: 1001,
            columns: 3
        })
    );
    for (cell, row, heading) in [(cells[0], 0, true), (cells[1], 700, false)] {
        let native = page.id(cell);
        assert_eq!(
            page.described(native).collection_item,
            Some(CollectionItem {
                row,
                column: 1,
                heading
            })
        );
    }
}

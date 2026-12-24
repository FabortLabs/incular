//! What VoiceOver is told about a semantic tree. UIKit's objects only ask.

use incular_accessibility::{
    CheckedState, CustomSemanticsAction, Role, SemanticAction, SemanticActionKind,
    SemanticAnnotationFlag, SemanticNode, SemanticNodeId, SemanticScrollAxis,
    SemanticScrollMetrics, SemanticState, SemanticsTree, TextSelection,
};
use incular_core::{ArenaId, Offset, Rect, Size};
use incular_ios::accessibility::{
    AccessibilityBridge, ContainerItem, ElementAction, ElementKind, ElementTraits, Notification,
    ROOT, ScrollDirection,
};
use incular_platform::{SemanticsAnnouncement, SemanticsEvent};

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

struct Page {
    tree: SemanticsTree,
    root: SemanticNodeId,
    bridge: AccessibilityBridge,
}

impl Page {
    fn new(children: impl IntoIterator<Item = SemanticNode>) -> (Self, Vec<i32>) {
        let mut tree = SemanticsTree::new();
        let nodes: Vec<_> = children
            .into_iter()
            .map(|child| tree.insert(child))
            .collect();
        let root = tree.insert(SemanticNode {
            children: nodes.clone(),
            ..node(Role::GenericContainer)
        });
        tree.set_root(Some(root));
        let mut bridge = AccessibilityBridge::new();
        bridge.set_enabled(true);
        let mut page = Self { tree, root, bridge };
        page.sync();
        let ids = nodes
            .iter()
            .map(|&node| page.bridge.id(node).unwrap())
            .collect();
        (page, ids)
    }

    fn single(child: SemanticNode) -> (Self, i32) {
        let (page, ids) = Self::new([child]);
        (page, ids[0])
    }

    fn sync(&mut self) -> Vec<Notification> {
        let projection = self.bridge.projection().expect("the bridge is on");
        match projection.sync(&self.tree) {
            Some(update) => self.bridge.apply(update).notifications,
            None => Vec::new(),
        }
    }

    fn change(
        &mut self,
        id: SemanticNodeId,
        change: impl FnOnce(&mut SemanticNode),
    ) -> Vec<Notification> {
        let mut node = self.tree.node(id).unwrap().clone();
        change(&mut node);
        self.tree.update(id, node);
        self.sync()
    }

    fn act(&mut self, id: i32, action: ElementAction) -> (bool, Vec<SemanticAction>) {
        let performed = self.bridge.perform(id, action);
        let actions = performed.requests.into_iter();
        (
            performed.handled,
            actions.map(|request| request.action).collect(),
        )
    }
}

fn traits(node: SemanticNode) -> ElementTraits {
    let (page, id) = Page::single(node);
    page.bridge.traits(id)
}

fn kind(node: SemanticNode) -> ElementKind {
    let (page, id) = Page::single(node);
    page.bridge.kind(id).unwrap()
}

fn switch(on: bool) -> SemanticNode {
    let mut node = node(Role::Switch);
    node.state.toggled = Some(on);
    node
}

#[test]
fn containers_hold_the_element_and_what_is_inside_it() {
    let mut tree = SemanticsTree::new();
    let inner = tree.insert(text("Inner"));
    let card = tree.insert(SemanticNode {
        children: vec![inner],
        ..text("Card")
    });
    let leaf = tree.insert(text("Leaf"));
    let root = tree.insert(SemanticNode {
        children: vec![card, leaf],
        ..node(Role::GenericContainer)
    });
    tree.set_root(Some(root));
    let mut bridge = AccessibilityBridge::new();
    bridge.set_enabled(true);
    let mut page = Page { tree, root, bridge };
    page.sync();
    let [inner, card, leaf, root] =
        [inner, card, leaf, root].map(|node| page.bridge.id(node).unwrap());
    let bridge = &page.bridge;
    assert_eq!(bridge.items(ROOT), [ContainerItem::Container(root)]);
    assert_eq!(
        bridge.items(root),
        [
            ContainerItem::Element(root),
            ContainerItem::Container(card),
            ContainerItem::Element(leaf),
        ]
    );
    assert_eq!(
        bridge.items(card),
        [ContainerItem::Element(card), ContainerItem::Element(inner)]
    );
    assert_eq!(bridge.parent(inner), Some(card));
    assert_eq!(bridge.parent(root), Some(ROOT));
    assert!(!bridge.is_element(root), "nothing to say or do");
    assert!(bridge.is_element(card) && bridge.is_element(inner));
}

#[test]
fn a_node_is_the_uikit_object_it_works_like() {
    assert_eq!(kind(text("Hello")), ElementKind::Plain);
    assert_eq!(kind(switch(true)), ElementKind::Switch);
    let mut checkbox = node(Role::Checkbox);
    checkbox.state.checked = Some(CheckedState::Unchecked);
    assert_eq!(kind(checkbox.clone()), ElementKind::Switch);
    checkbox.role = Role::Radio;
    assert_eq!(kind(checkbox), ElementKind::Plain);
    let mut field = node(Role::TextField);
    assert_eq!(kind(field.clone()), ElementKind::TextField);
    field.state.read_only = true;
    assert_eq!(kind(field), ElementKind::Plain);
    let mut list = node(Role::ScrollView);
    list.state.has_implicit_scrolling = true;
    assert_eq!(kind(list), ElementKind::Scroller);
}

#[test]
fn traits_say_what_an_element_is() {
    assert_eq!(traits(text("Hello")), ElementTraits::STATIC_TEXT);
    assert_eq!(traits(node(Role::Text)), ElementTraits::default());
    assert_eq!(
        traits(text("Go").with_role(Role::Button)),
        ElementTraits::BUTTON
    );
    assert_eq!(traits(node(Role::Image)), ElementTraits::IMAGE);
    assert_eq!(traits(node(Role::Link)), ElementTraits::LINK);
    assert_eq!(
        traits(text("Settings").with_role(Role::Heading)),
        ElementTraits::HEADER
    );
    let mut slider = node(Role::Slider);
    slider.actions = vec![SemanticActionKind::Increment];
    slider.state.enabled = false;
    slider.state.has_enabled_state = true;
    assert_eq!(
        traits(slider),
        ElementTraits::ADJUSTABLE | ElementTraits::NOT_ENABLED
    );
    let mut tab = text("Tab");
    tab.state.selected = true;
    tab.state.live_region = true;
    assert_eq!(
        traits(tab),
        ElementTraits::SELECTED | ElementTraits::UPDATES_FREQUENTLY
    );
}

trait WithRole {
    fn with_role(self, role: Role) -> Self;
}

impl WithRole for SemanticNode {
    fn with_role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }
}

#[test]
fn an_element_says_its_label_value_and_hint() {
    let mut volume = text("Volume");
    volume.value = Some("50%".into());
    volume.description = Some("Swipe up".into());
    volume.state.tooltip = Some("Loudness".into());
    volume.state.identifier = Some("volume".into());
    let (mut page, id) = Page::single(volume);
    page.bridge.set_locale("de-DE".into());
    let bridge = &page.bridge;
    assert_eq!(bridge.label(id).unwrap().text, "Volume\nLoudness");
    assert_eq!(bridge.value(id).unwrap().text, "50%");
    assert_eq!(bridge.hint(id).unwrap().text, "Swipe up");
    assert_eq!(bridge.identifier(id), Some("volume"));
    assert_eq!(bridge.language(id), Some("de-DE"));

    for (on, value) in [(true, "1"), (false, "0")] {
        let (page, id) = Page::single(switch(on));
        assert_eq!(page.bridge.value(id).unwrap().text, value);
        assert_eq!(page.bridge.switch(id), Some((on, true)));
    }
    let mut radio = node(Role::Radio);
    radio.state.checked = Some(CheckedState::Checked);
    let (page, id) = Page::single(radio);
    assert!(page.bridge.value(id).is_none());
}

#[test]
fn a_password_is_only_as_long_as_it_is() {
    let mut password = node(Role::TextField);
    password.value = Some("sé".into());
    password.state.obscured = true;
    password.state.selection = Some(TextSelection { base: 1, extent: 3 });
    let (page, id) = Page::single(password);
    assert_eq!(page.bridge.field_text(id), Some(("••", [1, 2])));
}

#[test]
fn actions_reach_the_app_when_the_node_has_them() {
    let archive = CustomSemanticsAction::new("Archive").get_identifier();
    let hint = CustomSemanticsAction::overriding_action(SemanticActionKind::Activate, "open it")
        .get_identifier();
    let mut row = text("Mail");
    row.actions = vec![
        SemanticActionKind::Activate,
        SemanticActionKind::Custom,
        SemanticActionKind::Dismiss,
        SemanticActionKind::ScrollUp,
    ];
    row.state.custom_actions = vec![archive, hint].into();
    let (mut page, id) = Page::single(row);
    assert_eq!(
        page.bridge.custom_actions(id),
        [(archive, "Archive".to_owned())],
        "iOS cannot rename a standard action"
    );
    for (action, expected) in [
        (ElementAction::Activate, Some(SemanticAction::Activate)),
        (ElementAction::Escape, Some(SemanticAction::Dismiss)),
        (
            ElementAction::Custom(archive),
            Some(SemanticAction::Custom(archive)),
        ),
        // The scroll bar goes down when a finger goes up.
        (
            ElementAction::Scroll(ScrollDirection::Down),
            Some(SemanticAction::ScrollUp),
        ),
        (ElementAction::Scroll(ScrollDirection::Up), None),
        (ElementAction::Increment, None),
    ] {
        let expected = (expected.is_some(), expected.into_iter().collect());
        assert_eq!(page.act(id, action), expected);
    }
}

#[test]
fn a_slider_shows_its_next_value_and_swallows_taps() {
    let mut slider = node(Role::Slider);
    slider.value = Some("50%".into());
    slider.state.increased_value = Some("60%".into());
    slider.actions = vec![SemanticActionKind::Increment];
    let (mut page, id) = Page::single(slider);
    assert_eq!(page.act(id, ElementAction::Activate), (true, vec![]));
    assert_eq!(
        page.act(id, ElementAction::Increment),
        (true, vec![SemanticAction::Increment])
    );
    assert_eq!(page.bridge.value(id).unwrap().text, "60%");
}

#[test]
fn a_list_tells_how_far_it_goes() {
    let mut list = node(Role::ScrollView);
    list.state.has_implicit_scrolling = true;
    list.actions = vec![SemanticActionKind::ScrollUp];
    list.state.scroll_metrics = Some(SemanticScrollMetrics {
        axis: SemanticScrollAxis::Vertical,
        reverse: false,
        offset: 40.,
        minimum: 0.,
        maximum: 500.,
        child_count: None,
        first_visible_index: None,
    });
    let (mut page, id) = Page::single(list);
    let scroll = page.bridge.scroll_geometry(id).unwrap();
    assert_eq!(scroll.content, [100., 530.]);
    assert_eq!(scroll.offset, [0., 40.]);
    assert!(page.bridge.is_scroller_element(id, false));
    assert!(
        !page.bridge.is_scroller_element(id, true),
        "VoiceOver passes a list without a name"
    );
    let node = page.tree.node(page.root).unwrap().children[0];
    let notifications = page.change(node, |node| {
        let metrics = node.state.scroll_metrics.as_mut().unwrap();
        metrics.offset = 80.;
        metrics.maximum = f64::INFINITY;
    });
    assert_eq!(notifications, [Notification::PageScrolled(None)]);
    let scroll = page.bridge.scroll_geometry(id).unwrap();
    assert_eq!(scroll.content, [100., 1110.], "endless, from where it is");
}

#[test]
fn the_reader_keeps_its_place() {
    let (mut page, ids) = Page::new([text("One"), text("Two")]);
    let nodes = page.tree.node(page.root).unwrap().children.clone();
    let shift = |node: &mut SemanticNode| node.bounds.origin.y += 5.;
    assert_eq!(
        page.change(nodes[0], shift),
        [Notification::LayoutChanged(None)],
        "the reader is outside the app"
    );
    page.act(ids[1], ElementAction::GainFocus);
    assert_eq!(
        page.change(nodes[0], shift),
        [Notification::LayoutChanged(None)],
        "naming the focused element would read it again"
    );
    page.tree.remove(nodes[1]);
    let root = page.root;
    let notifications = page.change(root, |root| root.children.truncate(1));
    assert_eq!(notifications, [Notification::LayoutChanged(Some(ids[0]))]);
    page.act(ids[0], ElementAction::LoseFocus);
    assert_eq!(
        page.change(nodes[0], shift),
        [Notification::LayoutChanged(None)]
    );
}

#[test]
fn news_is_announced_politely_and_pages_by_name() {
    let mut status = text("0 new");
    status.state.live_region = true;
    let (mut page, id) = Page::single(status);
    let node = page.tree.node(page.root).unwrap().children[0];
    assert_eq!(
        page.change(node, |node| node.label = Some("1 new".into())),
        [Notification::Announcement {
            text: "1 new".into(),
            polite: true
        }]
    );
    assert_eq!(page.change(node, |node| node.state.selected = true), []);

    let mut details = text("Details");
    let flags = &mut details.state.annotation_flags;
    flags.set(SemanticAnnotationFlag::ScopesRoute, true);
    flags.set(SemanticAnnotationFlag::NamesRoute, true);
    let added = page.tree.insert(details);
    let root = page.root;
    let notifications = page.change(root, |root| root.children.push(added));
    assert_eq!(
        notifications,
        [
            Notification::ScreenChanged(Some("Details".into())),
            Notification::LayoutChanged(None),
        ]
    );
    let route = page.bridge.id(added).unwrap();
    assert!(!page.bridge.is_element(route));

    let announcement = SemanticsEvent::Announce(SemanticsAnnouncement::new(
        0,
        "Saved",
        incular_config::TextDirection::Ltr,
    ));
    assert_eq!(
        page.bridge.report(None, announcement),
        Some(Notification::Announcement {
            text: "Saved".into(),
            polite: false
        })
    );
    assert_eq!(
        page.bridge.report(Some(node), SemanticsEvent::Focus),
        Some(Notification::LayoutChanged(Some(id)))
    );
}

#[test]
fn a_node_scrolled_away_has_no_place_but_can_be_shown() {
    let mut row = text("Row 40").with_role(Role::Heading);
    row.state.hidden = true;
    row.actions = vec![SemanticActionKind::ShowOnScreen];
    let (mut page, id) = Page::single(row);
    assert_eq!(page.bridge.frame(id), None);
    assert!(page.bridge.is_element(id));
    assert!(!page.bridge.responds_to_user(id));
    assert_eq!(
        page.act(id, ElementAction::GainFocus),
        (
            true,
            vec![
                SemanticAction::ShowOnScreen,
                SemanticAction::DidGainAccessibilityFocus
            ]
        )
    );
    page.bridge.set_enabled(false);
    assert_eq!(page.bridge.kind(id), None);
    assert_eq!(page.act(id, ElementAction::GainFocus), (false, vec![]));
}

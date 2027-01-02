//! Screen-reader semantics as a transparent DOM tree over each canvas.
//!
//! Browsers expose only the DOM to assistive technology, and AccessKit has no
//! browser adapter. As in Flutter's web engine, semantics stay off until a
//! screen-reader user activates a visually hidden "Enable accessibility"
//! button. From then on every window's semantic nodes are mirrored as
//! elements with ARIA roles and states, laid out over the canvas at their
//! bounds:
//!
//! - Activating an element (a screen reader's click) and focusing one become
//!   semantic `Activate` and `Focus` actions.
//! - Key presses on an element are forwarded to the canvas, so focus-mode
//!   keyboard use reaches the application as ordinary keys. Enter and Space
//!   on an element that can be activated activate it instead.
//! - The application's focused node takes the page focus, unless a text
//!   field's editor holds it. The editor then goes by the field's name.
//! - A slider that can be adjusted is a range input, and a scrollable node a
//!   scroll container, because readers adjust only those. What a reader does
//!   to them becomes a semantic action, and the application's answer moves
//!   them. Keys and pointers don't reach them.
//! - A change inside a live region is announced; what the region says at
//!   first isn't.
//!
//! Without an explicit opaque semantic hit-test override, mouse and touch
//! input keep reaching the canvas. An explicitly opaque node receives
//! pointer events through its semantic overlay.

use incular_core::compact_sort::CompactSort as _;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use incular_accessibility::{
    CheckedState, MobileAccessibilityNode, MobileAccessibilityUpdate, Role, SemanticAction,
    SemanticActionKind, SemanticNode, SemanticScrollAxis, SemanticState, SemanticsHitTestBehavior,
    StringAttribute,
};
use incular_core::Rect;
use incular_desktop::DesktopSemanticsEvent;
use wasm_bindgen::{JsCast as _, closure::Closure};
use winit::window::WindowId;

const HOST_STYLE: &str = "position:fixed;left:0;top:0;margin:0;padding:0;border:0;\
     pointer-events:none;overflow:hidden;z-index:1;";

const NODE_STYLE: &str = "position:fixed;display:block;margin:0;padding:0;border:0;\
     box-sizing:border-box;overflow:hidden;color:transparent;background:transparent;\
     outline:none;font-size:1px;line-height:1;white-space:pre;";

const PLACEHOLDER_STYLE: &str = "position:fixed;left:0;top:0;width:1px;height:1px;margin:0;\
     padding:0;border:0;overflow:hidden;opacity:0;pointer-events:none;";

/// Marks every element this module owns.
const OWNER_ATTRIBUTE: &str = "data-incular-semantics";

/// On live regions.
const LIVE_ATTRIBUTE: &str = "data-incular-live";

/// The application's own name of a node, for tests that drive the page.
const IDENTIFIER_ATTRIBUTE: &str = "data-incular-identifier";

/// The text box role of a text input node, which only the innermost of
/// nested text input nodes keeps.
const TEXT_INPUT_ATTRIBUTE: &str = "data-incular-text-input";

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
    static EVENTS: RefCell<Vec<(WindowId, DesktopSemanticsEvent)>> = const { RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct Page {
    windows: HashMap<WindowId, WindowSemantics>,
    placeholder: Option<web_sys::HtmlElement>,
    enabled: bool,
}

struct WindowSemantics {
    canvas: web_sys::HtmlCanvasElement,
    /// Created when semantics are enabled.
    host: Option<Host>,
    nodes: HashMap<u64, NodeElement>,
    roots: Vec<u64>,
    named_nodes: HashSet<u64>,
    embedded_views: HashSet<u64>,
    aria_owners: HashSet<u64>,
    /// Nodes with an identifier, and those that name others by theirs.
    identifiers: HashMap<u64, String>,
    controllers: HashMap<u64, std::sync::Arc<[String]>>,
    dialogs: HashSet<u64>,
}

/// The element around a window's nodes. It listens for all of them, so a node
/// that scrolls into view costs no closures.
struct Host {
    element: web_sys::HtmlElement,
    _listeners: HostListeners,
}

struct HostListeners {
    _click: Closure<dyn FnMut(web_sys::Event)>,
    _focus: Closure<dyn FnMut(web_sys::Event)>,
    _key: Closure<dyn FnMut(web_sys::KeyboardEvent)>,
    _input: Closure<dyn FnMut(web_sys::Event)>,
    _scroll: Closure<dyn FnMut(web_sys::Event)>,
}

struct NodeElement {
    element: web_sys::HtmlElement,
    /// The children the element has, in order.
    children: Vec<u64>,
    tag: &'static str,
    /// The bounds the element's style was last written with.
    bounds: Rect,
    accepts_pointer_events: bool,
    actions: Vec<SemanticActionKind>,
    /// Kept so the element receives the page focus for this node.
    focus_target: bool,
    traversal_links: Option<std::sync::Arc<incular_accessibility::SemanticTraversalLinks>>,
    platform_view_id: Option<u64>,
    adjusts: Option<Adjusts>,
    /// Whether a reader finds something at the node itself.
    says_something: bool,
    /// The node is the one that is being edited.
    edited: bool,
}

/// What a reader can change through the element itself.
enum Adjusts {
    /// The value the range input shows.
    Slider(f64),
    Scroll(Scroller),
}

struct Scroller {
    axis: SemanticScrollAxis,
    minimum: f64,
    /// Where the element is scrolled to, from `minimum`.
    shown: f64,
    /// Makes the element as long to scroll as what it stands for.
    spacer: web_sys::HtmlElement,
    extent: f64,
}

/// Starts presenting semantics for a window's canvas once enabled.
pub(crate) fn register(window: WindowId, canvas: web_sys::HtmlCanvasElement) {
    crate::announcements::prepare();
    let enabled = PAGE.with_borrow_mut(|page| {
        page.windows.insert(
            window,
            WindowSemantics {
                canvas,
                host: None,
                nodes: HashMap::new(),
                roots: Vec::new(),
                named_nodes: HashSet::new(),
                embedded_views: HashSet::new(),
                aria_owners: HashSet::new(),
                identifiers: HashMap::new(),
                controllers: HashMap::new(),
                dialogs: HashSet::new(),
            },
        );
        page.enabled
    });
    if enabled {
        push(window, DesktopSemanticsEvent::Enable);
    } else {
        ensure_placeholder();
    }
}

/// Removes a closed window's semantic elements.
pub(crate) fn unregister(window: WindowId) {
    let removed = PAGE.with_borrow_mut(|page| page.windows.remove(&window));
    if let Some(host) = removed.and_then(|semantics| semantics.host) {
        host.element.remove();
    }
}

pub(crate) fn take_events() -> Vec<(WindowId, DesktopSemanticsEvent)> {
    EVENTS.with_borrow_mut(std::mem::take)
}

/// Whether `target` is one of the semantic elements, whose focus the window
/// keeps as its own.
pub(crate) fn is_semantics_element(target: &web_sys::EventTarget) -> bool {
    target
        .dyn_ref::<web_sys::Element>()
        .is_some_and(|element| element.has_attribute(OWNER_ATTRIBUTE))
}

/// Whether a reader has asked for semantics.
pub(crate) fn is_enabled() -> bool {
    PAGE.with_borrow(|page| page.enabled)
}

fn push(window: WindowId, event: DesktopSemanticsEvent) {
    EVENTS.with_borrow_mut(|events| events.push((window, event)));
    crate::wake_host();
}

fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|window| window.document())
}

fn ensure_placeholder() {
    if PAGE.with_borrow(|page| page.placeholder.is_some() || page.enabled) {
        return;
    }
    let Some(document) = document() else {
        return;
    };
    let Some(button) = document
        .create_element("button")
        .ok()
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let _ = button.set_attribute("style", PLACEHOLDER_STYLE);
    let _ = button.set_attribute("aria-label", "Enable accessibility");
    let _ = button.set_attribute(OWNER_ATTRIBUTE, "placeholder");
    // Keyboard users reach the application through the canvas; only screen
    // readers, which browse the document, should meet this button.
    let _ = button.set_attribute("tabindex", "-1");
    let enable = Closure::<dyn FnMut(web_sys::Event)>::new(|event: web_sys::Event| {
        event.prevent_default();
        enable_all();
    });
    let _ = button.add_event_listener_with_callback("click", enable.as_ref().unchecked_ref());
    enable.forget();
    if let Some(body) = document.body() {
        // First in the document, so a screen reader reaches it first.
        let _ = body.insert_before(&button, body.first_child().as_ref());
    }
    PAGE.with_borrow_mut(|page| page.placeholder = Some(button));
}

fn enable_all() {
    let (windows, placeholder) = PAGE.with_borrow_mut(|page| {
        page.enabled = true;
        (
            page.windows.keys().copied().collect::<Vec<_>>(),
            page.placeholder.take(),
        )
    });
    if let Some(placeholder) = placeholder {
        placeholder.remove();
    }
    for window in windows {
        push(window, DesktopSemanticsEvent::Enable);
    }
}

/// Mirrors one window's semantic update into its elements.
pub(crate) fn publish(window: WindowId, update: MobileAccessibilityUpdate) {
    let Some(document) = document() else {
        return;
    };
    let focus = PAGE.with_borrow_mut(|page| {
        let semantics = page.windows.get_mut(&window)?;
        if semantics.host.is_none() {
            semantics.host = create_host(&document, window);
        }
        let host = semantics.host.as_ref()?.element.clone();
        place_host(&host, &semantics.canvas);
        // Scrolling moves many nodes and changes few. A moved node keeps its
        // attributes and children.
        let mut changed = Vec::new();
        let mut created = HashSet::new();
        let mut reworded = Vec::new();
        for (node, only_moved) in update.nodes_and_moves() {
            if !(only_moved && move_node(semantics, node)) {
                let applied = apply_node(&document, window, semantics, node);
                if applied.created {
                    created.insert(node.native_id);
                }
                if let Some(text) = applied.reworded {
                    reworded.push((node.native_id, text));
                }
                changed.push(node);
            }
        }
        for native_id in &update.removed {
            semantics.named_nodes.remove(native_id);
            semantics.embedded_views.remove(native_id);
            semantics.identifiers.remove(native_id);
            semantics.controllers.remove(native_id);
            semantics.dialogs.remove(native_id);
            if let Some(node) = semantics.nodes.remove(native_id) {
                node.element.remove();
            }
        }
        // Children are ordered after every changed node exists. A node no
        // longer listed by its parent leaves it.
        for node in &changed {
            let Some(parent) = semantics.nodes.get(&node.native_id) else {
                continue;
            };
            if parent.children == node.children {
                continue;
            }
            let children = arrange(
                &parent.element,
                &semantics.nodes,
                &created,
                &parent.children,
                &node.children,
            );
            if let Some(parent) = semantics.nodes.get_mut(&node.native_id) {
                parent.children = children;
            }
        }
        // Roots are supplied in framework order, not native ID order.
        // In particular, reordering named siblings must not change their
        // physical parent or leave aria-owns in the old order.
        if semantics.roots != update.roots || update.roots.iter().any(|id| created.contains(id)) {
            semantics.roots = arrange(
                &host,
                &semantics.nodes,
                &created,
                &semantics.roots,
                &update.roots,
            );
        }
        refresh_named_traversal(window, semantics);
        if !changed.is_empty() || !update.removed.is_empty() {
            announce_innermost_text_inputs(&host);
            refresh_controls(window, semantics);
            refresh_modality(semantics);
            crate::text_input::name_editor(window, edited_field(semantics));
        }
        let news = live_news(semantics, &created, &reworded);
        let focused = semantics
            .nodes
            .values()
            .find(|node| node.focus_target)
            .map(|node| node.element.clone());
        Some((focused, semantics.canvas.clone(), news))
    });
    let Some((focused, canvas, news)) = focus else {
        return;
    };
    crate::announcements::announce(&news, incular_platform::Assertiveness::Polite);
    sync_focus(&document, focused, &canvas);
}

/// Gives `parent` the elements of `next` in that order, moving as few as it
/// can, and returns those of them that exist. `current` are those it had.
fn arrange(
    parent: &web_sys::HtmlElement,
    nodes: &HashMap<u64, NodeElement>,
    created: &HashSet<u64>,
    current: &[u64],
    next: &[u64],
) -> Vec<u64> {
    let next: Vec<u64> = next
        .iter()
        .copied()
        .filter(|id| nodes.contains_key(id))
        .collect();
    let listed: HashSet<u64> = next.iter().copied().collect();
    let mut kept = Vec::with_capacity(current.len());
    for id in current {
        // A new element has the ID of one that was removed before.
        let Some(node) = nodes.get(id).filter(|_| !created.contains(id)) else {
            continue;
        };
        if listed.contains(id) {
            kept.push(*id);
        } else if node.element.parent_element().as_ref() == Some(parent) {
            // It did not go to another parent.
            node.element.remove();
        }
    }
    for (id, before) in crate::child_order::insertions(&kept, &next) {
        let before = before.and_then(|id| nodes.get(&id));
        let before = before.map(|node| node.element.unchecked_ref::<web_sys::Node>());
        let _ = parent.insert_before(&nodes[&id].element, before);
    }
    next
}

/// Wraps the host in a `transform`, which makes it the containing block of
/// its fixed-position descendants: node bounds are window coordinates.
fn create_host(document: &web_sys::Document, window: WindowId) -> Option<Host> {
    let host = document
        .create_element("div")
        .ok()?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()?;
    let _ = host.set_attribute(OWNER_ATTRIBUTE, "host");
    let _ = host.set_attribute("style", HOST_STYLE);
    document.body()?.append_child(&host).ok()?;
    let listeners = HostListeners::attach(&host, window);
    Some(Host {
        element: host,
        _listeners: listeners,
    })
}

impl HostListeners {
    fn attach(host: &web_sys::HtmlElement, window: WindowId) -> Self {
        let click = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            let Some(native_id) = event_node(&event) else {
                return;
            };
            // A link that should open elsewhere is up to the browser.
            if opens_elsewhere(&event) {
                return;
            }
            event.prevent_default();
            event.stop_propagation();
            // Activating a text field focuses it.
            if !request(window, native_id, SemanticAction::Activate) {
                request(window, native_id, SemanticAction::Focus);
            }
        });
        let _ = host.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        let focus = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            if let Some(native_id) = event_node(&event) {
                request(window, native_id, SemanticAction::Focus);
            }
        });
        // Focus does not bubble, but an ancestor can capture it.
        let _ = host.add_event_listener_with_callback_and_bool(
            "focus",
            focus.as_ref().unchecked_ref(),
            true,
        );
        let key = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |event: web_sys::KeyboardEvent| {
                if let Some(native_id) = event_node(&event) {
                    forward_key(window, native_id, &event);
                }
            },
        );
        for kind in ["keydown", "keyup"] {
            let _ = host.add_event_listener_with_callback(kind, key.as_ref().unchecked_ref());
        }
        let input = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            if let Some(native_id) = event_node(&event) {
                event.stop_propagation();
                adjust_slider(window, native_id);
            }
        });
        let _ = host.add_event_listener_with_callback("input", input.as_ref().unchecked_ref());
        let scroll = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            if let Some(native_id) = event_node(&event) {
                adjust_scroll(window, native_id);
            }
        });
        // Scrolling does not bubble either.
        let _ = host.add_event_listener_with_callback_and_bool(
            "scroll",
            scroll.as_ref().unchecked_ref(),
            true,
        );
        Self {
            _click: click,
            _focus: focus,
            _key: key,
            _input: input,
            _scroll: scroll,
        }
    }
}

/// The node whose own element an event was dispatched to.
fn event_node(event: &web_sys::Event) -> Option<u64> {
    event
        .target()?
        .dyn_ref::<web_sys::Element>()?
        .get_attribute(OWNER_ATTRIBUTE)?
        .parse()
        .ok()
}

pub(crate) fn refresh_canvas_placement(window: WindowId) {
    let placement = PAGE.with_borrow(|page| {
        let semantics = page.windows.get(&window)?;
        Some((
            semantics.host.as_ref()?.element.clone(),
            semantics.canvas.clone(),
        ))
    });
    if let Some((host, canvas)) = placement {
        place_host(&host, &canvas);
    }
}

fn place_host(host: &web_sys::HtmlElement, canvas: &web_sys::HtmlCanvasElement) {
    let rect = canvas.get_bounding_client_rect();
    let style = host.style();
    let _ = style.set_property(
        "transform",
        &format!("translate({}px,{}px)", rect.left(), rect.top()),
    );
    let _ = style.set_property("width", &format!("{}px", rect.width()));
    let _ = style.set_property("height", &format!("{}px", rect.height()));
}

/// The framework already rejects unresolved names and cycles. Keep each
/// surviving node under its physical DOM parent, and express the independent
/// reading relationship with ARIA after this update's nodes are attached.
fn refresh_named_traversal(window: WindowId, semantics: &mut WindowSemantics) {
    if semantics.named_nodes.is_empty()
        && semantics.embedded_views.is_empty()
        && semantics.aria_owners.is_empty()
    {
        return;
    }
    let mut targets = HashMap::<&str, Option<u64>>::new();
    let mut sources = Vec::new();
    for &id in &semantics.named_nodes {
        let node = &semantics.nodes[&id];
        let Some(links) = &node.traversal_links else {
            continue;
        };
        if let Some(name) = links.parent_identifier.as_deref() {
            targets
                .entry(name)
                .and_modify(|owner| *owner = None)
                .or_insert(Some(id));
        }
        if let Some(name) = links.child_identifier.as_deref() {
            sources.push((id, name, &node.element));
        }
    }
    sources.compact_sort_by(|(left_id, _, left), (right_id, _, right)| {
        use std::cmp::Ordering;
        use web_sys::Node;
        let position = left.compare_document_position(right);
        if position & Node::DOCUMENT_POSITION_DISCONNECTED != 0 {
            left_id.cmp(right_id)
        } else if position & Node::DOCUMENT_POSITION_FOLLOWING != 0 {
            Ordering::Less
        } else if position & Node::DOCUMENT_POSITION_PRECEDING != 0 {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    let mut owners = HashMap::<u64, String>::new();
    for (child, name, _) in sources {
        if let Some(parent) = targets
            .get(name)
            .copied()
            .flatten()
            .filter(|&id| id != child)
        {
            let children = owners.entry(parent).or_default();
            if !children.is_empty() {
                children.push(' ');
            }
            children.push_str(&semantic_dom_id(window, child));
        }
    }
    for &id in &semantics.embedded_views {
        let Some(platform_view_id) = semantics.nodes[&id].platform_view_id else {
            continue;
        };
        let children = owners.entry(id).or_default();
        if !children.is_empty() {
            children.push(' ');
        }
        // Keep the live browser node inside its canvas placement slot. ARIA
        // expresses the separate accessibility ownership and reading order.
        children.push_str(&crate::dom_views::semantic_slot_id(platform_view_id));
    }
    for parent in semantics.aria_owners.drain() {
        if !owners.contains_key(&parent)
            && let Some(node) = semantics.nodes.get(&parent)
        {
            let _ = node.element.remove_attribute("aria-owns");
        }
    }
    for (parent, children) in owners {
        if let Some(node) = semantics.nodes.get(&parent) {
            set_or_remove(&node.element, "aria-owns", Some(&children));
            semantics.aria_owners.insert(parent);
        }
    }
}

fn semantic_dom_id(window: WindowId, native_id: u64) -> String {
    format!("incular-a11y-{}-{native_id}", u64::from(window))
}

/// Rewrites the place of a node nothing else changed about. Returns whether
/// it has an element.
fn move_node(semantics: &mut WindowSemantics, node: &MobileAccessibilityNode) -> bool {
    let Some(existing) = semantics.nodes.get_mut(&node.native_id) else {
        return false;
    };
    let from = std::mem::replace(&mut existing.bounds, node.semantic.bounds);
    write_bounds(&existing.element, from, existing.bounds);
    true
}

fn write_bounds(element: &web_sys::HtmlElement, from: Rect, to: Rect) {
    let style = element.style();
    for (name, from, to) in [
        ("left", from.origin.x, to.origin.x),
        ("top", from.origin.y, to.origin.y),
        ("width", from.size.width.max(0.0), to.size.width.max(0.0)),
        ("height", from.size.height.max(0.0), to.size.height.max(0.0)),
    ] {
        if from != to {
            let _ = style.set_property(name, &format!("{to}px"));
        }
    }
}

#[derive(Default)]
struct Applied {
    /// The node has a new element, without a place yet.
    created: bool,
    /// What the node says now, if it said something else before.
    reworded: Option<String>,
}

fn apply_node(
    document: &web_sys::Document,
    window: WindowId,
    semantics: &mut WindowSemantics,
    node: &MobileAccessibilityNode,
) -> Applied {
    let semantic = &node.semantic;
    let (mut tag, mut role) = element_kind(semantic.role, semantic.label.is_some());
    let slides = semantic.role == Role::Slider
        && node.children.is_empty()
        && (semantic.supports_action(SemanticActionKind::Increment)
            || semantic.supports_action(SemanticActionKind::Decrement));
    let href = semantic
        .state
        .link_url
        .as_deref()
        .filter(|url| semantic.role == Role::Link && crate::semantic_values::is_safe_link(url));
    // The elements have these roles by themselves.
    if slides {
        (tag, role) = ("input", None);
    } else if href.is_some() {
        (tag, role) = ("a", None);
    }
    let bounds = semantic.bounds;
    let accepts_pointer_events =
        semantic.state.hit_test_behavior == SemanticsHitTestBehavior::Opaque;
    let existing = semantics
        .nodes
        .get(&node.native_id)
        .filter(|existing| existing.tag == tag)
        .map(|existing| {
            (
                existing.element.clone(),
                existing.bounds != bounds
                    || existing.accepts_pointer_events != accepts_pointer_events,
            )
        });
    let (element, needs_style) = match existing {
        Some(pair) => pair,
        None => {
            let Some(element) = create_node_element(document, window, node.native_id, tag) else {
                return Applied::default();
            };
            // A node whose kind changed keeps its place and children.
            if let Some(old) = semantics.nodes.get(&node.native_id) {
                let _ = old.element.replace_with_with_node_1(&element);
                while let Some(child) = old.element.first_child() {
                    let _ = element.append_child(&child);
                }
            }
            (element, true)
        }
    };
    if needs_style {
        let pointer_events = if accepts_pointer_events {
            "all"
        } else {
            "none"
        };
        let _ = element.set_attribute(
            "style",
            &format!(
                "{NODE_STYLE}{}left:{}px;top:{}px;width:{}px;height:{}px;pointer-events:{pointer_events};",
                // Nothing hides the knob of a range input in every browser.
                if slides { "opacity:0;" } else { "" },
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width.max(0.0),
                bounds.size.height.max(0.0)
            ),
        );
    }
    // An element made for a changed kind took over the children of the last.
    let previous = semantics.nodes.remove(&node.native_id);
    let created = previous.is_none();
    let (children, adjusted) =
        previous.map_or_else(Default::default, |old| (old.children, old.adjusts));
    let state = &semantic.state;
    let role = role.or(state.platform_view_id.is_some().then_some("group"));
    set_or_remove(&element, "role", role);
    set_or_remove(
        &element,
        "data-incular-embedded-view",
        state.platform_view_id.map(|id| id.to_string()).as_deref(),
    );
    let leaf_text = node.children.is_empty() && matches!(semantic.role, Role::Text | Role::Heading);
    let text = if leaf_text {
        semantic.label.as_deref()
    } else if is_text_input(semantic.role) {
        semantic.value.as_deref()
    } else {
        None
    };
    // Text content would replace child elements, so only leaves carry it.
    let mut is_reworded = false;
    if node.children.is_empty() {
        let current = element.text_content().unwrap_or_default();
        let next = text.unwrap_or_default();
        if current != next {
            element.set_text_content(Some(next));
            is_reworded = leaf_text;
        }
    }
    is_reworded |= set_or_remove(
        &element,
        "aria-label",
        semantic.label.as_deref().filter(|_| !leaf_text),
    );
    set_or_remove(
        &element,
        "aria-description",
        semantic.description.as_deref(),
    );
    let interactive = state.focusable
        || semantic.supports_action(SemanticActionKind::Focus)
        || semantic.actions.contains(&SemanticActionKind::Activate);
    set_flag(
        &element,
        "aria-disabled",
        (interactive || is_text_input(semantic.role)) && !state.enabled,
    );
    set_or_remove(
        &element,
        TEXT_INPUT_ATTRIBUTE,
        role.filter(|_| is_text_input(semantic.role)),
    );
    let checked = match state.checked {
        Some(CheckedState::Unchecked) => Some("false"),
        Some(CheckedState::Checked) => Some("true"),
        Some(CheckedState::Indeterminate) => Some("mixed"),
        // A switch can declare its on/off state without a checked field.
        // Other roles retain their own state and existing checked mapping.
        None if semantic.role == Role::Switch => {
            state.toggled.map(|on| if on { "true" } else { "false" })
        }
        None => None,
    };
    set_or_remove(&element, "aria-checked", checked);
    set_or_remove(
        &element,
        "aria-expanded",
        state
            .expanded
            .map(|expanded| expanded.to_string())
            .as_deref(),
    );
    set_or_remove(
        &element,
        "aria-selected",
        state
            .declared_selected()
            .filter(|_| {
                matches!(
                    semantic.role,
                    Role::Tab | Role::ListItem | Role::Cell | Role::ColumnHeader | Role::TreeItem
                )
            })
            .map(|selected| if selected { "true" } else { "false" }),
    );
    set_flag(
        &element,
        "aria-readonly",
        state.read_only && is_text_input(semantic.role),
    );
    set_flag(&element, "aria-multiline", state.multiline);
    set_or_remove(
        &element,
        "aria-required",
        state
            .required_state()
            .map(|required| if required { "true" } else { "false" }),
    );
    set_flag(&element, "aria-invalid", state.is_invalid());
    set_flag(&element, "aria-busy", state.busy);
    let number = |value: Option<f64>| value.filter(|_| !slides).map(|value| value.to_string());
    set_or_remove(
        &element,
        "aria-valuenow",
        number(state.numeric_value).as_deref(),
    );
    set_or_remove(
        &element,
        "aria-valuemin",
        number(state.numeric_min).as_deref(),
    );
    set_or_remove(
        &element,
        "aria-valuemax",
        number(state.numeric_max).as_deref(),
    );
    set_or_remove(
        &element,
        "aria-valuetext",
        semantic.value.as_deref().filter(|_| {
            matches!(
                semantic.role,
                Role::Slider | Role::ProgressBar | Role::Meter
            )
        }),
    );
    set_or_remove(
        &element,
        "aria-level",
        state
            .heading_level
            .map(u16::from)
            .or(state.level)
            .map(|level| level.to_string())
            .as_deref(),
    );
    set_or_remove(
        &element,
        "aria-posinset",
        state
            .item_index
            .map(|index| (index + 1).to_string())
            .as_deref(),
    );
    set_or_remove(
        &element,
        "aria-setsize",
        state.set_size.map(|size| size.to_string()).as_deref(),
    );
    let table = state.table.as_deref().copied().unwrap_or_default();
    let place = |index: Option<usize>| index.map(|index| (index + 1).to_string());
    let count = |count: Option<usize>| count.map(|count| count.to_string());
    for (attribute, value) in [
        ("aria-rowcount", count(table.rows)),
        ("aria-colcount", count(table.columns)),
        ("aria-rowindex", place(table.row)),
        ("aria-colindex", place(table.column)),
    ] {
        set_or_remove(&element, attribute, value.as_deref());
    }
    set_or_remove(
        &element,
        "aria-sort",
        table.sort.map(|sort| match sort {
            incular_accessibility::SemanticSortDirection::Ascending => "ascending",
            incular_accessibility::SemanticSortDirection::Descending => "descending",
        }),
    );
    set_or_remove(&element, "href", href);
    set_or_remove(&element, "lang", language(semantic));
    set_or_remove(&element, IDENTIFIER_ATTRIBUTE, state.identifier.as_deref());
    // A status or an alert is a live region without being told.
    set_flag(
        &element,
        LIVE_ATTRIBUTE,
        state.live_region && !matches!(semantic.role, Role::Alert | Role::Status),
    );
    let adjusts = if slides {
        Some(show_slider(&element, state))
    } else {
        show_scroll(document, &element, semantic, adjusted).map(Adjusts::Scroll)
    };
    // The browser would put range inputs, links and scroll containers among
    // the stops of the Tab key, which belongs to the application.
    set_or_remove(
        &element,
        "tabindex",
        (interactive || adjusts.is_some() || href.is_some()).then_some("-1"),
    );
    match &state.identifier {
        Some(identifier) => {
            semantics
                .identifiers
                .insert(node.native_id, identifier.clone());
        }
        None => {
            semantics.identifiers.remove(&node.native_id);
        }
    }
    match &state.controls_nodes {
        Some(nodes) => {
            semantics.controllers.insert(node.native_id, nodes.clone());
        }
        None => {
            if semantics.controllers.remove(&node.native_id).is_some() {
                set_or_remove(&element, "aria-controls", None);
            }
        }
    }
    if matches!(semantic.role, Role::Dialog | Role::AlertDialog) {
        semantics.dialogs.insert(node.native_id);
    } else if semantics.dialogs.remove(&node.native_id) {
        set_or_remove(&element, "aria-modal", None);
    }
    if state.traversal_links.is_some() {
        semantics.named_nodes.insert(node.native_id);
    } else {
        semantics.named_nodes.remove(&node.native_id);
    }
    if state.platform_view_id.is_some() {
        semantics.embedded_views.insert(node.native_id);
    } else {
        semantics.embedded_views.remove(&node.native_id);
    }
    let mut actions = semantic.actions.clone();
    if state.implicit_focus {
        actions.push(SemanticActionKind::Focus);
    }
    semantics.nodes.insert(
        node.native_id,
        NodeElement {
            element,
            tag,
            bounds,
            accepts_pointer_events,
            actions,
            focus_target: state.focused && !state.editable,
            traversal_links: state.traversal_links.clone(),
            platform_view_id: state.platform_view_id,
            children,
            adjusts,
            says_something: semantic.label.is_some()
                || semantic.value.is_some()
                || interactive && !semantic.actions.contains(&SemanticActionKind::Dismiss),
            edited: state.focused && is_text_input(semantic.role),
        },
    );
    Applied {
        created,
        reworded: semantic.label.as_ref().filter(|_| is_reworded).cloned(),
    }
}

fn create_node_element(
    document: &web_sys::Document,
    window: WindowId,
    native_id: u64,
    tag: &str,
) -> Option<web_sys::HtmlElement> {
    let element = document
        .create_element(tag)
        .ok()?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()?;
    let _ = element.set_attribute(OWNER_ATTRIBUTE, &native_id.to_string());
    let _ = element.set_attribute("id", &semantic_dom_id(window, native_id));
    if tag == "input" {
        let _ = element.set_attribute("type", "range");
    }
    Some(element)
}

/// A text field's outer semantic nodes wrap its editable one. Only that
/// innermost node is announced as a text box; the others are its labelled
/// groups.
fn announce_innermost_text_inputs(host: &web_sys::HtmlElement) {
    let selector = format!("[{TEXT_INPUT_ATTRIBUTE}]");
    let Ok(inputs) = host.query_selector_all(&selector) else {
        return;
    };
    for index in 0..inputs.length() {
        let Some(input) = inputs
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
        else {
            continue;
        };
        let wraps_input = input.query_selector(&selector).ok().flatten().is_some();
        let role = if wraps_input {
            Some("group".to_owned())
        } else {
            input.get_attribute(TEXT_INPUT_ATTRIBUTE)
        };
        if let Some(role) = role
            && input.get_attribute("role").as_deref() != Some(role.as_str())
        {
            let _ = input.set_attribute("role", &role);
        }
    }
}

/// Names what each node controls, where it is in the page.
fn refresh_controls(window: WindowId, semantics: &WindowSemantics) {
    for (id, names) in &semantics.controllers {
        let Some(node) = semantics.nodes.get(id) else {
            continue;
        };
        let mut controlled = String::new();
        for name in names.iter() {
            let target = semantics
                .identifiers
                .iter()
                .filter(|(_, identifier)| *identifier == name)
                .map(|(target, _)| *target)
                .min();
            if let Some(target) = target {
                if !controlled.is_empty() {
                    controlled.push(' ');
                }
                controlled.push_str(&semantic_dom_id(window, target));
            }
        }
        set_or_remove(
            &node.element,
            "aria-controls",
            Some(controlled.as_str()).filter(|ids| !ids.is_empty()),
        );
    }
}

/// Marks a dialog as modal if the application has taken everything else away
/// from readers. A reader never leaves a modal dialog, so a page that is
/// still there must stay within reach.
fn refresh_modality(semantics: &WindowSemantics) {
    for id in &semantics.dialogs {
        let Some(dialog) = semantics.nodes.get(id) else {
            continue;
        };
        let alone = semantics.nodes.values().all(|node| {
            !node.says_something
                || dialog.element.contains(Some(&node.element))
                || node.element.contains(Some(&dialog.element))
        });
        set_flag(&dialog.element, "aria-modal", alone);
    }
}

/// The element of the field that is being edited, and its name: its own, or
/// that of a field around it.
fn edited_field(semantics: &WindowSemantics) -> Option<crate::text_input::EditedField> {
    let field = semantics.nodes.values().find(|node| node.edited)?;
    let label = field
        .element
        .closest(&format!(
            "[{OWNER_ATTRIBUTE}=\"{}\"][aria-label],[{TEXT_INPUT_ATTRIBUTE}][aria-label]",
            field.element.get_attribute(OWNER_ATTRIBUTE)?,
        ))
        .ok()
        .flatten();
    let attributes = [
        "aria-description",
        "aria-required",
        "aria-invalid",
        "aria-multiline",
        "lang",
    ]
    .map(|name| (name, field.element.get_attribute(name)));
    Some(crate::text_input::EditedField {
        label: label.and_then(|element| element.get_attribute("aria-label")),
        attributes,
    })
}

/// What changed in live regions, in the order of the page. A region that is
/// new says nothing yet: the reader comes across it.
fn live_news(
    semantics: &WindowSemantics,
    created: &HashSet<u64>,
    reworded: &[(u64, String)],
) -> String {
    let selector = format!("[{LIVE_ATTRIBUTE}]");
    let mut news: Vec<(&web_sys::HtmlElement, &str)> = reworded
        .iter()
        .filter_map(|(id, text)| {
            let element = &semantics.nodes.get(id)?.element;
            let region = element.closest(&selector).ok()??;
            let region = region.get_attribute(OWNER_ATTRIBUTE)?.parse::<u64>().ok()?;
            (!created.contains(&region)).then_some((element, text.as_str()))
        })
        .collect();
    news.sort_by(|(left, _), (right, _)| {
        let following = web_sys::Node::DOCUMENT_POSITION_FOLLOWING;
        if left.compare_document_position(right) & following != 0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    let texts: Vec<_> = news.into_iter().map(|(_, text)| text).collect();
    texts.join(" ")
}

/// The language of a node, or of its whole label.
fn language(node: &SemanticNode) -> Option<&str> {
    if let Some(attributes) = &node.state.text_attributes
        && let [StringAttribute::Locale { range, locale }] = attributes.label.as_slice()
        && node
            .label
            .as_ref()
            .is_some_and(|label| *range == (0..label.len()))
    {
        return Some(locale);
    }
    node.state.locale.as_deref()
}

/// Shows the value of a slider in its range input.
fn show_slider(element: &web_sys::HtmlElement, state: &SemanticState) -> Adjusts {
    let range = crate::semantic_values::SliderRange::new(
        state.numeric_value,
        state.numeric_min,
        state.numeric_max,
        state.numeric_step,
    );
    for (name, value) in [
        ("min", range.minimum.to_string()),
        ("max", range.maximum.to_string()),
        (
            "step",
            range
                .step
                .map_or_else(|| "any".to_owned(), |step| step.to_string()),
        ),
    ] {
        set_or_remove(element, name, Some(&value));
    }
    let input = element.unchecked_ref::<web_sys::HtmlInputElement>();
    input.set_value(&range.value.to_string());
    // The browser rounds to a step.
    Adjusts::Slider(input.value_as_number())
}

/// Asks the application for what a reader did to a range input, which goes
/// back to the application's value until that changes.
fn adjust_slider(window: WindowId, native_id: u64) {
    let action = PAGE.with_borrow(|page| {
        let node = page.windows.get(&window)?.nodes.get(&native_id)?;
        let Some(Adjusts::Slider(shown)) = node.adjusts else {
            return None;
        };
        let input = node.element.unchecked_ref::<web_sys::HtmlInputElement>();
        let value = input.value_as_number();
        input.set_value_as_number(shown);
        if value > shown {
            Some(SemanticAction::Increment)
        } else if value < shown {
            Some(SemanticAction::Decrement)
        } else {
            None
        }
    });
    if let Some(action) = action {
        request(window, native_id, action);
    }
}

/// Makes the element of a scrollable node scroll as far as the node does.
fn show_scroll(
    document: &web_sys::Document,
    element: &web_sys::HtmlElement,
    semantic: &SemanticNode,
    previous: Option<Adjusts>,
) -> Option<Scroller> {
    let previous = match previous {
        Some(Adjusts::Scroll(scroller)) => Some(scroller),
        _ => None,
    };
    let metrics = semantic
        .state
        .scroll_metrics
        .filter(|metrics| metrics.maximum > metrics.minimum && metrics.maximum.is_finite())
        .filter(|_| {
            [
                SemanticActionKind::ScrollToOffset,
                SemanticActionKind::ScrollUp,
                SemanticActionKind::ScrollDown,
                SemanticActionKind::ScrollLeft,
                SemanticActionKind::ScrollRight,
            ]
            .iter()
            .any(|&action| semantic.supports_action(action))
        });
    let Some(metrics) = metrics else {
        if let Some(previous) = previous {
            previous.spacer.remove();
            let _ = element.style().set_property("overflow", "hidden");
        }
        return None;
    };
    let mut scroller = match previous.filter(|previous| previous.axis == metrics.axis) {
        Some(previous) => previous,
        None => {
            let spacer = document
                .create_element("div")
                .ok()?
                .dyn_into::<web_sys::HtmlElement>()
                .ok()?;
            let _ = spacer.set_attribute("aria-hidden", "true");
            element
                .insert_before(&spacer, element.first_child().as_ref())
                .ok()?;
            Scroller {
                axis: metrics.axis,
                minimum: metrics.minimum,
                shown: 0.,
                spacer,
                extent: 0.,
            }
        }
    };
    let style = element.style();
    let _ = style.set_property("overflow", "auto");
    let _ = style.set_property("scrollbar-width", "none");
    let viewport = match metrics.axis {
        SemanticScrollAxis::Horizontal => semantic.bounds.size.width,
        SemanticScrollAxis::Vertical => semantic.bounds.size.height,
    };
    let extent = f64::from(viewport.max(0.)) + metrics.maximum - metrics.minimum;
    if scroller.extent != extent {
        let (width, height) = match metrics.axis {
            SemanticScrollAxis::Horizontal => (extent, 1.),
            SemanticScrollAxis::Vertical => (1., extent),
        };
        let _ = scroller.spacer.set_attribute(
            "style",
            &format!("position:absolute;left:0;top:0;width:{width}px;height:{height}px;"),
        );
        scroller.extent = extent;
    }
    scroller.minimum = metrics.minimum;
    let offset = (metrics.offset.clamp(metrics.minimum, metrics.maximum) - metrics.minimum).round();
    if scroller.shown != offset {
        scroller.shown = offset;
        scroller.scroll_to_shown(element);
    }
    Some(scroller)
}

impl Scroller {
    fn scroll_to_shown(&self, element: &web_sys::HtmlElement) {
        match self.axis {
            SemanticScrollAxis::Horizontal => element.set_scroll_left(self.shown as i32),
            SemanticScrollAxis::Vertical => element.set_scroll_top(self.shown as i32),
        }
    }
}

/// Asks the application to scroll to where a reader scrolled an element.
fn adjust_scroll(window: WindowId, native_id: u64) {
    let action = PAGE.with_borrow_mut(|page| {
        let node = page.windows.get_mut(&window)?.nodes.get_mut(&native_id)?;
        let jumps = node.actions.contains(&SemanticActionKind::ScrollToOffset);
        let Some(Adjusts::Scroll(scroller)) = &mut node.adjusts else {
            return None;
        };
        let offset = f64::from(match scroller.axis {
            SemanticScrollAxis::Horizontal => node.element.scroll_left(),
            SemanticScrollAxis::Vertical => node.element.scroll_top(),
        });
        let moved = offset - scroller.shown;
        // The element tells of the scrolling done here too, and a browser
        // may round that.
        if moved.abs() <= 1. {
            return None;
        }
        if jumps {
            scroller.shown = offset;
            let offset = scroller.minimum + offset;
            return Some(match scroller.axis {
                SemanticScrollAxis::Horizontal => {
                    SemanticAction::ScrollToOffset { x: offset, y: 0. }
                }
                SemanticScrollAxis::Vertical => SemanticAction::ScrollToOffset { x: 0., y: offset },
            });
        }
        // Semantic actions name the way the contents go.
        let action = match (scroller.axis, moved > 0.) {
            (SemanticScrollAxis::Horizontal, true) => SemanticAction::ScrollLeft,
            (SemanticScrollAxis::Horizontal, false) => SemanticAction::ScrollRight,
            (SemanticScrollAxis::Vertical, true) => SemanticAction::ScrollUp,
            (SemanticScrollAxis::Vertical, false) => SemanticAction::ScrollDown,
        };
        scroller.scroll_to_shown(&node.element);
        Some(action)
    });
    if let Some(action) = action {
        request(window, native_id, action);
    }
}

/// Whether a click on a link asks for another tab or window.
fn opens_elsewhere(event: &web_sys::Event) -> bool {
    let on_link = event
        .target()
        .is_some_and(|target| target.dyn_ref::<web_sys::HtmlAnchorElement>().is_some());
    on_link
        && event
            .dyn_ref::<web_sys::MouseEvent>()
            .is_some_and(|click| click.ctrl_key() || click.meta_key() || click.shift_key())
}

/// Requests `action` on the node, or on its first descendant that offers it
/// when the node does not (a text field's wrapper, for instance). Returns
/// whether a node offered it.
fn request(window: WindowId, native_id: u64, action: SemanticAction) -> bool {
    let target = PAGE.with_borrow(|page| {
        let semantics = page.windows.get(&window)?;
        let offers = |native_id: u64| {
            semantics
                .nodes
                .get(&native_id)
                .is_some_and(|node| node.actions.contains(&action.kind()))
        };
        if offers(native_id) {
            return Some(native_id);
        }
        let descendants = semantics
            .nodes
            .get(&native_id)?
            .element
            .query_selector_all(&format!("[{OWNER_ATTRIBUTE}]"))
            .ok()?;
        (0..descendants.length())
            .filter_map(|index| descendants.item(index))
            .filter_map(|node| node.dyn_into::<web_sys::Element>().ok())
            .filter_map(|element| element.get_attribute(OWNER_ATTRIBUTE)?.parse().ok())
            .find(|native_id| offers(*native_id))
    });
    if let Some(native_id) = target {
        push(window, DesktopSemanticsEvent::Action { native_id, action });
    }
    target.is_some()
}

/// Hands a key press on a semantic element to the window's canvas, where
/// Winit and the application handle it.
fn forward_key(window: WindowId, native_id: u64, event: &web_sys::KeyboardEvent) {
    let Some((canvas, activates)) = PAGE.with_borrow(|page| {
        let semantics = page.windows.get(&window)?;
        let activates = semantics
            .nodes
            .get(&native_id)
            .is_some_and(|node| node.actions.contains(&SemanticActionKind::Activate));
        Some((semantics.canvas.clone(), activates))
    }) else {
        return;
    };
    event.stop_propagation();
    if crate::page_events::forward_traversal_key(event, &canvas) {
        return;
    }
    event.prevent_default();
    // Enter and Space activate, as on a native button, whether or not the
    // application's own focus is on this node.
    let plain = !(event.ctrl_key() || event.alt_key() || event.meta_key() || event.shift_key());
    if activates && plain && matches!(event.key().as_str(), "Enter" | " ") {
        if event.type_() == "keydown" && !event.repeat() {
            request(window, native_id, SemanticAction::Activate);
        }
        return;
    }
    crate::text_input::dispatch_key_copy(event, &canvas);
}

/// Gives the page focus to the application's focused node, so a screen
/// reader follows it. A text field's editor keeps the focus it took, and the
/// canvas takes it back when no node is focused.
fn sync_focus(
    document: &web_sys::Document,
    focused: Option<web_sys::HtmlElement>,
    canvas: &web_sys::HtmlCanvasElement,
) {
    let active = document.active_element();
    if active
        .as_ref()
        .is_some_and(|active| crate::text_input::is_editor(active.unchecked_ref()))
    {
        return;
    }
    let options = web_sys::FocusOptions::new();
    options.set_prevent_scroll(true);
    match focused {
        Some(element) => {
            if active.as_ref() != Some(element.unchecked_ref()) {
                let _ = element.focus_with_options(&options);
            }
        }
        None => {
            let on_semantics = active
                .as_ref()
                .is_some_and(|active| is_semantics_element(active.unchecked_ref()));
            // Removing a focused element leaves the focus on the body.
            let lost = active.is_none()
                || document
                    .body()
                    .is_some_and(|body| active.as_ref() == Some(body.unchecked_ref()));
            if on_semantics || lost {
                let _ = canvas.focus_with_options(&options);
            }
        }
    }
}

fn element_kind(role: Role, labelled: bool) -> (&'static str, Option<&'static str>) {
    match role {
        Role::Button => ("div", Some("button")),
        Role::Text => ("span", None),
        Role::TextField => ("div", Some("textbox")),
        Role::TextArea => ("div", Some("textbox")),
        Role::SearchField => ("div", Some("searchbox")),
        Role::List => ("div", Some("list")),
        Role::ListItem => ("div", Some("listitem")),
        Role::Tree => ("div", Some("tree")),
        Role::TreeItem => ("div", Some("treeitem")),
        Role::Table => ("div", Some("table")),
        Role::Row => ("div", Some("row")),
        Role::Cell => ("div", Some("cell")),
        Role::ColumnHeader => ("div", Some("columnheader")),
        Role::ScrollView | Role::Group => ("div", Some("group")),
        // A label on an anonymous container is only announced on a group.
        Role::GenericContainer => ("div", labelled.then_some("group")),
        Role::Checkbox => ("div", Some("checkbox")),
        Role::Radio => ("div", Some("radio")),
        Role::RadioGroup => ("div", Some("radiogroup")),
        Role::Switch => ("div", Some("switch")),
        Role::Slider => ("div", Some("slider")),
        Role::Menu => ("div", Some("menu")),
        Role::MenuBar => ("div", Some("menubar")),
        Role::MenuItem => ("div", Some("menuitem")),
        Role::MenuItemCheckbox => ("div", Some("menuitemcheckbox")),
        Role::MenuItemRadio => ("div", Some("menuitemradio")),
        Role::Dialog => ("div", Some("dialog")),
        Role::AlertDialog => ("div", Some("alertdialog")),
        Role::Alert => ("div", Some("alert")),
        Role::Status => ("div", Some("status")),
        Role::Form => ("div", Some("form")),
        Role::Complementary => ("div", Some("complementary")),
        Role::ContentInfo => ("div", Some("contentinfo")),
        Role::Main => ("div", Some("main")),
        Role::Navigation => ("div", Some("navigation")),
        Role::Region => ("div", Some("region")),
        Role::Image => ("div", Some("img")),
        Role::Heading => ("div", Some("heading")),
        Role::Link => ("div", Some("link")),
        Role::Tab => ("div", Some("tab")),
        Role::TabList => ("div", Some("tablist")),
        Role::TabPanel => ("div", Some("tabpanel")),
        Role::ProgressBar => ("div", Some("progressbar")),
        Role::Meter => ("div", Some("meter")),
    }
}

fn is_text_input(role: Role) -> bool {
    matches!(role, Role::TextField | Role::TextArea | Role::SearchField)
}

/// Returns whether the attribute had another value.
fn set_or_remove(element: &web_sys::HtmlElement, name: &str, value: Option<&str>) -> bool {
    match value {
        Some(value) => {
            let differs = element.get_attribute(name).as_deref() != Some(value);
            if differs {
                let _ = element.set_attribute(name, value);
            }
            differs
        }
        None => {
            let _ = element.remove_attribute(name);
            false
        }
    }
}

fn set_flag(element: &web_sys::HtmlElement, name: &str, value: bool) {
    set_or_remove(element, name, value.then_some("true"));
}

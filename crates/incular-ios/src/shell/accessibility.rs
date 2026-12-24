//! VoiceOver and other assistive technologies, after Flutter's
//! `AccessibilityBridge`.
//!
//! UIKit asks about elements at any time, also while it handles a request,
//! so what it may ask lives outside the engine and is never borrowed while
//! UIKit is called.

mod container;
mod element;
mod scroll_view;
mod text_field;

use super::{Effect, defer, platform_views, text_input, view};
use crate::accessibility::{
    AccessibilityBridge, ElementAction, ElementChanges, ElementKind, Notification, ROOT, Speech,
};
use container::Container;
use element::Element;
use incular_accessibility::StringAttribute;
use incular_mobile::MobileEngine;
use objc2::{
    Message, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSAttributedString, NSMutableAttributedString, NSNumber, NSPoint,
    NSRange, NSRect, NSSize, NSString,
};
use objc2_ui_kit::{
    NSObjectUIAccessibilityContainer, UIAccessibilityAnnouncementNotification,
    UIAccessibilityIsSpeakScreenEnabled, UIAccessibilityIsSwitchControlRunning,
    UIAccessibilityIsVoiceOverRunning, UIAccessibilityLayoutChangedNotification,
    UIAccessibilityPageScrolledNotification, UIAccessibilityPostNotification,
    UIAccessibilityScreenChangedNotification, UIAccessibilitySpeechAttributeLanguage,
    UIAccessibilitySpeechAttributeSpellOut, UICoordinateSpace, UIEvent, UIFocusItem, UIView,
};
use scroll_view::SemanticsScrollView;
use std::{cell::RefCell, collections::HashMap};
use text_input::InputView;

/// The UIKit objects of one node, made when they are first needed.
#[derive(Default)]
struct Objects {
    kind: Option<ElementKind>,
    element: Option<Retained<Element>>,
    container: Option<Retained<Container>>,
    scroll_view: Option<Retained<SemanticsScrollView>>,
    /// Holds the text of a field that has no keyboard.
    text: Option<Retained<InputView>>,
}

thread_local! {
    static BRIDGE: RefCell<AccessibilityBridge> = RefCell::default();
    static OBJECTS: RefCell<HashMap<i32, Objects>> = RefCell::default();
}

/// Asks the bridge. `f` must not call UIKit.
fn ask<R>(f: impl FnOnce(&AccessibilityBridge) -> R) -> R {
    BRIDGE.with_borrow(f)
}

/// Finds an object of a node, or makes it for the view. A node that is gone
/// has none.
fn object<T: Message>(
    id: i32,
    find: impl Fn(&mut Objects) -> &mut Option<Retained<T>>,
    make: impl FnOnce(MainThreadMarker, &AnyObject) -> Retained<T>,
) -> Option<Retained<T>> {
    if id != ROOT && ask(|bridge| bridge.kind(id)).is_none() {
        return None;
    }
    let found = OBJECTS.with_borrow_mut(|objects| {
        objects
            .get_mut(&id)
            .and_then(|objects| find(objects).clone())
    });
    if found.is_some() {
        return found;
    }
    let view = view()?;
    let made = make(MainThreadMarker::new()?, &view);
    // UIKit may have asked for the same object while this one was made. Letting
    // that one go can call back here, so not while borrowed.
    let earlier = OBJECTS
        .with_borrow_mut(|objects| find(objects.entry(id).or_default()).replace(made.clone()));
    drop(earlier);
    Some(made)
}

fn element(id: i32) -> Option<Retained<Element>> {
    object(
        id,
        |objects| &mut objects.element,
        |mtm, view| Element::new(mtm, id, view),
    )
}

fn container(id: i32) -> Option<Retained<Container>> {
    object(
        id,
        |objects| &mut objects.container,
        |mtm, view| Container::new(mtm, id, view),
    )
}

/// The scroll view of a scroller.
fn scroll_view(id: i32) -> Option<Retained<SemanticsScrollView>> {
    (ask(|bridge| bridge.kind(id)) == Some(ElementKind::Scroller))
        .then(|| {
            object(
                id,
                |objects| &mut objects.scroll_view,
                |mtm, _| SemanticsScrollView::new(mtm, id),
            )
        })
        .flatten()
}

/// The object UIKit knows a node by.
fn native(id: i32) -> Option<Retained<AnyObject>> {
    if let Some(view) = native_view(id) {
        return Some(view.into());
    }
    match scroll_view(id) {
        Some(view) => Some(view.into()),
        None => element(id).map(Into::into),
    }
}

/// The embedded view that stands for a node.
fn native_view(id: i32) -> Option<Retained<UIView>> {
    platform_views::accessible(ask(|bridge| bridge.platform_view(id))?, id)
}

/// The container of the native view a node stands for.
pub(super) fn holder_of(id: i32) -> Option<Retained<AnyObject>> {
    container_of(id).map(Into::into)
}

/// What holds the object of `id`: its own container when it has children.
fn container_of(id: i32) -> Option<Retained<Container>> {
    let (parent, has_children) = ask(|bridge| (bridge.parent(id), bridge.has_children(id)));
    container(if has_children { id } else { parent? })
}

fn focus_item(id: i32) -> Option<Retained<ProtocolObject<dyn UIFocusItem>>> {
    if let Some(view) = native_view(id) {
        return Some(ProtocolObject::from_retained(view));
    }
    match scroll_view(id) {
        Some(view) => {
            let view: Retained<UIView> = Retained::into_super(Retained::into_super(view));
            Some(ProtocolObject::from_retained(view))
        }
        None => element(id).map(ProtocolObject::from_retained),
    }
}

/// What Full Keyboard Access finds inside a node, or inside the view.
pub(super) fn focus_items(id: i32) -> Retained<NSArray<ProtocolObject<dyn UIFocusItem>>> {
    let children = ask(|bridge| bridge.children(id).to_vec());
    let items: Vec<_> = children.into_iter().filter_map(focus_item).collect();
    NSArray::from_retained_slice(&items)
}

/// Runs an action for the reader. Returns whether the element took it.
fn perform(id: i32, action: ElementAction) -> bool {
    let performed = BRIDGE.with_borrow_mut(|bridge| bridge.perform(id, action));
    if !performed.requests.is_empty() {
        defer(|shell| {
            for request in performed.requests {
                shell.engine.perform_semantic_action(request);
            }
        });
    }
    performed.handled
}

/// The object under a finger that explores the screen, at a place in screen
/// coordinates.
fn hit_test(point: NSPoint) -> Option<Retained<AnyObject>> {
    let view = view()?;
    let screen = view.window()?.windowScene()?.screen();
    let on_screen = point;
    let point = view.convertPoint_fromCoordinateSpace(point, &screen.coordinateSpace());
    let scale = view.contentScaleFactor();
    let node = defer(|shell| {
        shell
            .engine
            .semantic_node_at(point.x * scale, point.y * scale, |node| {
                node.state.platform_view_id.is_some() || AccessibilityBridge::is_explored(node)
            })
    })??;
    let id = ask(|bridge| bridge.id(node))?;
    match native_view(id) {
        // The view knows what is in it.
        // SAFETY: the method the elements here implement, which UIKit's views
        // do too.
        Some(view) => unsafe {
            let event: Option<&UIEvent> = None;
            msg_send![&*view, _accessibilityHitTest: on_screen, withEvent: event]
        },
        None => native(id),
    }
}

/// Whether an assistive technology runs. UIKit does not tell about Voice
/// Control and Full Keyboard Access, which [`start`] notices, nor in the
/// simulator about the Accessibility Inspector.
fn is_wanted() -> bool {
    cfg!(target_env = "sim")
        || UIAccessibilityIsVoiceOverRunning()
        || UIAccessibilityIsSwitchControlRunning()
        || UIAccessibilityIsSpeakScreenEnabled()
}

/// Follows the accessibility settings.
pub(super) fn refresh() {
    set_enabled(is_wanted());
}

/// Something asked the view for its elements, so it needs them.
pub(super) fn start() {
    set_enabled(true);
}

fn set_enabled(enabled: bool) {
    if ask(AccessibilityBridge::is_enabled) == enabled {
        return;
    }
    // Before the engine starts, there is nothing to read.
    if defer(|shell| shell.engine.set_semantics_enabled(enabled)).is_none() {
        return;
    }
    BRIDGE.with_borrow_mut(|bridge| bridge.set_enabled(enabled));
    if !enabled {
        forget(OBJECTS.take().into_values());
        show_elements(false);
    }
}

/// Brings the elements up to date with the last frame.
pub(super) fn sync(engine: &mut MobileEngine) -> Option<Effect> {
    BRIDGE.with_borrow_mut(|bridge| {
        if let Some(locale) = engine.take_application_locale_update() {
            bridge.set_locale(locale.to_string());
        }
        let events = engine.take_semantics_events();
        let mut changes = bridge
            .projection()
            .and_then(|projection| engine.sync_semantics(projection))
            .map(|update| bridge.apply(update));
        let reported: Vec<_> = events
            .into_iter()
            .filter_map(|(node, event)| bridge.report(node, event))
            .collect();
        if !reported.is_empty() {
            changes
                .get_or_insert_default()
                .notifications
                .extend(reported);
        }
        changes.map(Effect::Accessibility)
    })
}

/// Shows what changed, and tells the reader.
pub(super) fn apply(changes: ElementChanges) {
    let ElementChanges {
        changed,
        removed,
        notifications,
    } = changes;
    if !removed.is_empty() {
        let gone: Vec<_> = OBJECTS.with_borrow_mut(|objects| {
            removed.iter().filter_map(|id| objects.remove(id)).collect()
        });
        forget(gone);
    }
    for &id in &changed {
        let kind = ask(|bridge| bridge.kind(id));
        // UIKit keeps what it learned about an object, so a node that turns
        // into something else gets another one.
        let replaced = OBJECTS.with_borrow_mut(|objects| {
            let objects = objects.entry(id).or_default();
            let changes_kind = objects.kind.is_some() && objects.kind != kind;
            let old = changes_kind.then(|| std::mem::take(objects));
            objects.kind = kind;
            old
        });
        forget(replaced);
        if let Some(view) = scroll_view(id) {
            view.update();
        }
    }
    if ask(|bridge| bridge.focused_field(&changed)).is_some()
        && let Some(view) = text_input::active_view()
    {
        view.make_readable();
    }
    if !changed.is_empty() || !removed.is_empty() {
        show_elements(true);
    }
    // Another controller, such as a share sheet, has the reader's attention.
    let covered = super::controller().is_none_or(|shown| shown.presentedViewController().is_some());
    if !covered {
        notifications.into_iter().for_each(post);
    }
}

fn forget(objects: impl IntoIterator<Item = Objects>) {
    for view in objects.into_iter().filter_map(|gone| gone.scroll_view) {
        view.removeFromSuperview();
    }
}

fn show_elements(shown: bool) {
    let (Some(view), Some(mtm)) = (view(), MainThreadMarker::new()) else {
        return;
    };
    let elements = shown
        .then(|| container(ROOT))
        .flatten()
        .map(|root| NSArray::from_retained_slice(&[Retained::<AnyObject>::from(root)]));
    // SAFETY: the array holds accessibility elements.
    unsafe { view.setAccessibilityElements(elements.as_deref(), mtm) };
}

fn post(notification: Notification) {
    // SAFETY: the constants are UIKit's.
    let (name, argument) = unsafe {
        match notification {
            Notification::ScreenChanged(name) => (
                UIAccessibilityScreenChangedNotification,
                name.map(|name| NSString::from_str(&name).into()),
            ),
            Notification::LayoutChanged(target) => (
                UIAccessibilityLayoutChangedNotification,
                target.and_then(native),
            ),
            Notification::PageScrolled(target) => (
                UIAccessibilityPageScrolledNotification,
                target.and_then(native),
            ),
            Notification::Announcement { text, polite } => (
                UIAccessibilityAnnouncementNotification,
                Some(if polite {
                    queued(&text).into()
                } else {
                    NSString::from_str(&text).into()
                }),
            ),
        }
    };
    // SAFETY: each notification takes a string, an element or nothing.
    unsafe { UIAccessibilityPostNotification(name, argument.as_deref()) };
}

/// Moves the reader from a text input view, which it should never reach, to
/// the field the view edits.
pub(super) fn redirect_to_focused_field() {
    let field = OBJECTS.with_borrow(|objects| {
        let ids: Vec<_> = objects.keys().copied().collect();
        ask(|bridge| bridge.focused_field(&ids))
    });
    if let Some(field) = field.and_then(native) {
        // SAFETY: the notification takes an element.
        unsafe {
            UIAccessibilityPostNotification(UIAccessibilityScreenChangedNotification, Some(&field));
        }
    }
}

/// An announcement that lets the reader finish first.
fn queued(text: &str) -> Retained<NSMutableAttributedString> {
    let string = NSMutableAttributedString::from_nsstring(&NSString::from_str(text));
    let whole = NSRange::new(0, string.length());
    // SAFETY: the attribute takes a boolean number.
    #[allow(deprecated, reason = "iOS 16 has no announcement priorities")]
    unsafe {
        string.addAttribute_value_range(
            objc2_ui_kit::UIAccessibilitySpeechAttributeQueueAnnouncement,
            &NSNumber::new_bool(true),
            whole,
        );
    }
    string
}

fn attributed<T: AsRef<str>>(speech: Speech<'_, T>) -> Retained<NSAttributedString> {
    let string =
        NSMutableAttributedString::from_nsstring(&NSString::from_str(speech.text.as_ref()));
    let length = string.length();
    for attribute in speech.attributes {
        let range = attribute.range();
        let end = range.end.min(length);
        if range.start >= end {
            continue;
        }
        let range = NSRange::new(range.start, end - range.start);
        // SAFETY: the range is inside the string, and the attributes take a
        // boolean number and a language tag.
        unsafe {
            match attribute {
                StringAttribute::SpellOut { .. } => string.addAttribute_value_range(
                    UIAccessibilitySpeechAttributeSpellOut,
                    &NSNumber::new_bool(true),
                    range,
                ),
                StringAttribute::Locale { locale, .. } => string.addAttribute_value_range(
                    UIAccessibilitySpeechAttributeLanguage,
                    &NSString::from_str(locale),
                    range,
                ),
            }
        }
    }
    Retained::into_super(string)
}

fn ns_rect(rect: incular_core::Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(rect.origin.x), f64::from(rect.origin.y)),
        NSSize::new(f64::from(rect.size.width), f64::from(rect.size.height)),
    )
}

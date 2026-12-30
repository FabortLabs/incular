//! Radio group and rich selection infrastructure widgets.

use crate::selection::SelectionAreaController;
use crate::{
    BuildContext, CustomFocusTraversalPolicy, EditableTextContextMenuBuilder, Focus, FocusNode,
    FocusTraversalGroup, GestureDetector, KeyEventResult, MouseCursor, MouseRegion, Semantics,
    Text, TextContextMenu, Widget,
};
use incular_core::{Code, KeyState, KeyboardKey, Modifiers, NamedKey, Rect};
use incular_gestures::reading_order_by;
use incular_semantics::Role;
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::{Rc, Weak},
};

type RadioChange<T> = Rc<dyn Fn(Option<T>)>;

/// The controlled value and callback inherited by raw radios of this type.
#[derive(Clone)]
pub struct RadioGroupRegistry<T> {
    value: Option<T>,
    change: Option<RadioChange<T>>,
    clients: Option<Rc<RadioClients<T>>>,
    rtl: bool,
    manages_traversal: bool,
}

/// A snapshot of a radio registered with a live group.
#[derive(Clone, Debug, PartialEq)]
pub struct RadioClient<T> {
    pub focus_node: FocusNode,
    pub radio_value: T,
    pub enabled: bool,
    pub tristate: bool,
}

struct RadioClients<T>(RefCell<Vec<Weak<RadioClient<T>>>>);

impl<T> RadioClients<T> {
    fn live(&self) -> Vec<Rc<RadioClient<T>>> {
        let mut clients = self.0.borrow_mut();
        clients.retain(|client| client.strong_count() != 0);
        clients.iter().filter_map(Weak::upgrade).collect()
    }
}

impl<T: 'static> crate::tree::RetainedState for RadioClients<T> {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

fn radio_order_rect(mut rect: Rect, rtl: bool) -> Rect {
    if rtl {
        rect.origin.x = -rect.origin.x - rect.size.width;
    }
    rect
}

impl<T> RadioGroupRegistry<T> {
    /// Creates an independently controlled registry for RawRadio widgets
    /// outside a mounted RadioGroup.
    #[must_use]
    pub fn new(value: Option<T>, on_changed: impl Fn(Option<T>) + 'static) -> Self {
        Self {
            value,
            change: Some(Rc::new(on_changed)),
            clients: Some(Rc::new(RadioClients(RefCell::new(Vec::new())))),
            rtl: false,
            manages_traversal: false,
        }
    }

    #[must_use]
    pub fn group_value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    /// Changes the controlled value without changing client membership.
    #[must_use]
    pub fn with_group_value(mut self, value: Option<T>) -> Self {
        self.value = value;
        self
    }

    /// Calls the application's controlled value callback, if installed.
    pub fn request_value(&self, value: Option<T>) -> bool {
        if let Some(change) = &self.change {
            change(value);
            true
        } else {
            false
        }
    }
}

impl<T: Clone + PartialEq + 'static> RadioGroupRegistry<T> {
    /// Returns current registered clients without extending their mount lifetime.
    #[must_use]
    pub fn registered_clients(&self) -> Vec<RadioClient<T>> {
        self.clients.as_ref().map_or_else(Vec::new, |clients| {
            clients
                .live()
                .into_iter()
                .map(|client| (*client).clone())
                .collect()
        })
    }

    fn move_selection(&self, current: &FocusNode, forward: bool) -> bool {
        if !self.manages_traversal {
            return false;
        }
        let Some(clients) = &self.clients else {
            return false;
        };
        let active = clients
            .live()
            .into_iter()
            .filter(|client| client.enabled)
            .collect::<Vec<_>>();
        if !active.iter().any(|entry| &entry.focus_node == current) {
            return false;
        }
        if active.len() < 2 {
            return true;
        }
        let sorted = reading_order_by(active, |entry| {
            radio_order_rect(entry.focus_node.bounds(), self.rtl)
        });
        let Some(index) = sorted.iter().position(|entry| &entry.focus_node == current) else {
            return false;
        };
        let next = if forward {
            (index + 1) % sorted.len()
        } else if index == 0 {
            sorted.len() - 1
        } else {
            index - 1
        };
        let picked = &sorted[next];
        self.request_value(Some(picked.radio_value.clone()));
        picked.focus_node.request_focus();
        true
    }

    fn focus_policy(&self) -> CustomFocusTraversalPolicy {
        let registry = self.clone();
        CustomFocusTraversalPolicy::new(move |candidates, current| {
            let order = reading_order_by((0..candidates.len()).collect(), |&index| {
                radio_order_rect(candidates[index].bounds, registry.rtl)
            });
            let Some(clients) = &registry.clients else {
                return order;
            };
            let active = clients
                .live()
                .into_iter()
                .filter(|client| client.enabled)
                .collect::<Vec<_>>();
            let is_radio =
                |node: &FocusNode| active.iter().any(|client| &client.focus_node == node);
            let selected = active
                .iter()
                .find(|client| Some(&client.radio_value) == registry.value.as_ref())
                .map(|client| &client.focus_node)
                .or_else(|| {
                    order.iter().find_map(|&index| {
                        candidates[index]
                            .node
                            .as_ref()
                            .filter(|node| is_radio(node))
                    })
                });
            order
                .into_iter()
                .filter(|&index| {
                    candidates[index].node.as_ref().is_none_or(|node| {
                        !is_radio(node) || selected == Some(node) || current == Some(node)
                    })
                })
                .collect()
        })
    }
}

/// Coordinates mutually exclusive selection for a group of radio buttons.
#[derive(Clone)]
pub struct RadioGroup<T: Clone + PartialEq + 'static> {
    registry: RadioGroupRegistry<T>,
    child: Widget,
}

impl<T: Clone + PartialEq + 'static> RadioGroup<T> {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            registry: RadioGroupRegistry {
                value: None,
                change: None,
                clients: None,
                rtl: false,
                manages_traversal: true,
            },
            child: child.into(),
        }
    }

    #[must_use]
    pub fn value(mut self, value: Option<T>) -> Self {
        self.registry.value = value;
        self
    }

    #[must_use]
    pub fn group_value(self, value: Option<T>) -> Self {
        self.value(value)
    }

    #[must_use]
    pub fn on_changed(self, callback: impl Fn(T) + 'static) -> Self {
        self.on_changed_optional(move |value| {
            if let Some(value) = value {
                callback(value);
            }
        })
    }

    /// Handles selection as well as clearing a toggleable selected radio.
    #[must_use]
    pub fn on_changed_optional(mut self, callback: impl Fn(Option<T>) + 'static) -> Self {
        self.registry.change = Some(Rc::new(callback));
        self
    }

    /// The nearest mounted group of the same value type.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<RadioGroupRegistry<T>> {
        context.depend_on::<RadioGroupRegistry<T>>()
    }
}

impl<T: Clone + PartialEq + 'static> From<RadioGroup<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RadioGroup<T>) -> Self {
        Widget::mount_scoped_builder(
            |_| RadioClients::<T>(RefCell::new(Vec::new())),
            move |clients, context| {
                let mut registry = value.registry.clone();
                registry.clients = Some(clients.clone());
                registry.rtl = context.text_direction() == Some(incular_config::TextDirection::Rtl);
                let policy = registry.focus_policy();
                let content = Widget::environment_scope(registry, value.child.clone());
                Semantics::new(FocusTraversalGroup::new(content).custom_policy(policy))
                    .role(Role::RadioGroup)
                    .container(true)
                    .explicit_child_nodes(true)
                    .into()
            },
        )
    }
}

/// The operating state of a raw radio's visual, independent of any theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawRadioState {
    pub selected: bool,
    pub enabled: bool,
    /// Whether activating the already selected radio clears the selection.
    pub tristate: bool,
}

/// A raw radio button control.
#[derive(Clone)]
pub struct RawRadio<T: Clone + PartialEq + 'static> {
    value: T,
    group_value: Option<T>,
    on_changed: Option<RadioChange<T>>,
    registry: Option<RadioGroupRegistry<T>>,
    focus_node: Option<FocusNode>,
    enabled: bool,
    toggleable: bool,
    autofocus: bool,
    mouse_cursor: MouseCursor,
    visual: Option<Rc<dyn Fn(RawRadioState) -> Widget>>,
}

impl<T: Clone + PartialEq + 'static> RawRadio<T> {
    #[must_use]
    pub fn new(value: T, group_value: Option<T>) -> Self {
        Self {
            value,
            group_value,
            on_changed: None,
            registry: None,
            focus_node: None,
            enabled: true,
            toggleable: false,
            autofocus: false,
            mouse_cursor: MouseCursor::Defer,
            visual: None,
        }
    }

    #[must_use]
    pub fn on_changed(self, callback: impl Fn(T) + 'static) -> Self {
        self.on_changed_optional(move |value| {
            if let Some(value) = value {
                callback(value);
            }
        })
    }

    #[must_use]
    pub fn on_changed_optional(mut self, callback: impl Fn(Option<T>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn toggleable(mut self, toggleable: bool) -> Self {
        self.toggleable = toggleable;
        self
    }

    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    #[must_use]
    pub fn mouse_cursor(mut self, cursor: MouseCursor) -> Self {
        self.mouse_cursor = cursor;
        self
    }

    #[must_use]
    pub fn group_registry(mut self, registry: RadioGroupRegistry<T>) -> Self {
        self.registry = Some(registry);
        self
    }

    /// Supplies the visual child, which can respond to controlled state
    /// without depending on a design system.
    #[must_use]
    pub fn builder(mut self, visual: impl Fn(RawRadioState) -> Widget + 'static) -> Self {
        self.visual = Some(Rc::new(visual));
        self
    }
}

struct RawRadioRegistration<T> {
    clients: Rc<RadioClients<T>>,
    client: Rc<RadioClient<T>>,
}

struct RawRadioMount<T> {
    node: FocusNode,
    registration: RefCell<Option<RawRadioRegistration<T>>>,
}

impl<T: PartialEq> RawRadioMount<T> {
    fn register(&self, clients: Option<&Rc<RadioClients<T>>>, client: RadioClient<T>) {
        let mut active = self.registration.borrow_mut();
        if active.as_ref().is_some_and(|existing| {
            clients.is_some_and(|clients| Rc::ptr_eq(&existing.clients, clients))
                && *existing.client == client
        }) {
            return;
        }
        active.take();
        if let Some(clients) = clients {
            let client = Rc::new(client);
            let mut live = clients.0.borrow_mut();
            live.retain(|entry| entry.strong_count() != 0);
            live.push(Rc::downgrade(&client));
            *active = Some(RawRadioRegistration {
                clients: clients.clone(),
                client,
            });
        }
    }
}

impl<T: 'static> crate::tree::RetainedState for RawRadioMount<T> {
    const DISPOSE_ON_UNMOUNT: bool = true;
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
    fn dispose(&self) {
        self.registration.borrow_mut().take();
    }
}

impl<T: Clone + PartialEq + 'static> From<RawRadio<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RawRadio<T>) -> Self {
        Widget::mount_scoped_builder(
            |_| RawRadioMount::<T> {
                node: FocusNode::new(),
                registration: RefCell::new(None),
            },
            move |mount, context| {
                let registry = value
                    .registry
                    .clone()
                    .or_else(|| RadioGroup::maybe_of(context));
                if cfg!(debug_assertions)
                    && value.enabled
                    && registry.is_none()
                    && value.on_changed.is_none()
                {
                    return Widget::layout_configuration_failure(
                        "RawRadio",
                        "an enabled raw radio must have a registry",
                    );
                }
                let selected = registry.as_ref().map_or_else(
                    || value.group_value.as_ref() == Some(&value.value),
                    |registry| registry.group_value() == Some(&value.value),
                );
                let change = registry
                    .as_ref()
                    .and_then(|group| group.change.clone())
                    .or_else(|| value.on_changed.clone());
                let focus_node = value.focus_node.as_ref().unwrap_or(&mount.node);
                mount.register(
                    registry
                        .as_ref()
                        .and_then(|registry| registry.clients.as_ref()),
                    RadioClient {
                        focus_node: focus_node.clone(),
                        radio_value: value.value.clone(),
                        enabled: value.enabled,
                        tristate: value.toggleable,
                    },
                );
                let activate = change.filter(|_| value.enabled).map(|change| {
                    let selected_value = value.value.clone();
                    let toggleable = value.toggleable;
                    Rc::new(move || {
                        if !selected {
                            change(Some(selected_value.clone()));
                        } else if toggleable {
                            change(None);
                        }
                    }) as Rc<dyn Fn()>
                });
                let visual = value.visual.as_ref().map_or_else(
                    || Text::new(if selected { "(•)" } else { "( )" }).into(),
                    |visual| {
                        visual(RawRadioState {
                            selected,
                            enabled: value.enabled,
                            tristate: value.toggleable,
                        })
                    },
                );
                let mut gesture = GestureDetector::new(visual);
                if let Some(activate) = &activate {
                    let activate = activate.clone();
                    let node = focus_node.clone();
                    gesture = gesture.on_tap(move || {
                        node.request_focus();
                        activate();
                    });
                }
                let cursor = MouseRegion::new(gesture).cursor(value.mouse_cursor);
                let mut focus = Focus::new(cursor)
                    .node(focus_node.clone())
                    .can_request_focus(value.enabled)
                    .autofocus(value.enabled && value.autofocus);
                if let Some(activate) = &activate {
                    let activate = activate.clone();
                    let registry = registry.clone();
                    focus = focus.on_key_event(move |node, event| {
                        if event.state != KeyState::Down
                            || event.modifiers.intersects(
                                Modifiers::CONTROL
                                    | Modifiers::SHIFT
                                    | Modifiers::ALT
                                    | Modifiers::META,
                            )
                        {
                            return KeyEventResult::Ignored;
                        }
                        let key = match &event.key {
                            KeyboardKey::Character(value) if value == " " => Code::Space,
                            KeyboardKey::Named(NamedKey::ArrowDown) => Code::ArrowDown,
                            KeyboardKey::Named(NamedKey::ArrowRight) => Code::ArrowRight,
                            KeyboardKey::Named(NamedKey::ArrowUp) => Code::ArrowUp,
                            KeyboardKey::Named(NamedKey::ArrowLeft) => Code::ArrowLeft,
                            KeyboardKey::Named(NamedKey::Unidentified) => event.code,
                            _ => return KeyEventResult::Ignored,
                        };
                        let handled = match key {
                            Code::Space => {
                                activate();
                                true
                            }
                            Code::ArrowDown | Code::ArrowRight => registry
                                .as_ref()
                                .is_some_and(|registry| registry.move_selection(node, true)),
                            Code::ArrowUp | Code::ArrowLeft => registry
                                .as_ref()
                                .is_some_and(|registry| registry.move_selection(node, false)),
                            _ => false,
                        };
                        if handled {
                            KeyEventResult::Handled
                        } else {
                            KeyEventResult::Ignored
                        }
                    });
                }
                let mut semantics = Semantics::new(focus)
                    .role(Role::Radio)
                    .checked(selected)
                    .in_mutually_exclusive_group(true)
                    .enabled(value.enabled);
                use incular_config::TargetPlatform;
                if matches!(
                    context.depend_on::<TargetPlatform>().unwrap_or_default(),
                    TargetPlatform::Ios | TargetPlatform::MacOs
                ) {
                    // VoiceOver announces selected directly. The complementary
                    // hint is needed only for an unselected radio, not as a
                    // second description on the selected one.
                    semantics = semantics.selected(selected);
                    if !selected {
                        let hint = crate::WidgetsLocalizations::maybe_of(context)
                            .map(|resources| resources.radio_button_unselected_label().into_owned())
                            .or_else(|| {
                                crate::Localizations::maybe_text_of(
                                    context,
                                    "radioButtonUnselectedLabel",
                                )
                            })
                            .unwrap_or_else(|| "Not selected".to_owned());
                        semantics = semantics.hint(hint);
                    }
                }
                if let Some(activate) = activate {
                    semantics = semantics.on_tap(move || activate());
                }
                semantics.into()
            },
        )
    }
}

/// An area that supports pointer-based text selection.
#[derive(Clone)]
pub struct SelectableRegion {
    child: Widget,
    focus_node: Option<crate::FocusNode>,
    controller: Option<SelectionAreaController>,
    context_menu_builder: Option<EditableTextContextMenuBuilder>,
    selection_handle_builder: Option<crate::TextSelectionHandleBuilder>,
    magnifier_configuration: crate::TextMagnifierConfiguration,
}

impl fmt::Debug for SelectableRegion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelectableRegion")
            .field("child", &self.child)
            .field("focus_node", &self.focus_node)
            .field(
                "has_context_menu_builder",
                &self.context_menu_builder.is_some(),
            )
            .field(
                "has_selection_handle_builder",
                &self.selection_handle_builder.is_some(),
            )
            .field(
                "has_magnifier_builder",
                &self.magnifier_configuration.has_builder(),
            )
            .finish()
    }
}

impl PartialEq for SelectableRegion {
    fn eq(&self, other: &Self) -> bool {
        self.child == other.child
            && self.focus_node == other.focus_node
            && self.controller == other.controller
            && match (&self.context_menu_builder, &other.context_menu_builder) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
            && self.magnifier_configuration == other.magnifier_configuration
            && match (
                &self.selection_handle_builder,
                &other.selection_handle_builder,
            ) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl SelectableRegion {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            focus_node: None,
            controller: None,
            context_menu_builder: None,
            selection_handle_builder: None,
            magnifier_configuration: crate::TextMagnifierConfiguration::disabled(),
        }
    }

    /// Creates the default, unstyled selection buttons for a target platform.
    /// A range offers Copy; content offers Select All even without a range.
    /// Native Android inserts Share between them when a callback is supplied.
    #[must_use]
    pub fn get_selectable_button_items(
        selection: &crate::SelectionGeometry,
        platform: incular_config::TargetPlatform,
        on_copy: impl Fn() + 'static,
        on_select_all: impl Fn() + 'static,
        on_share: Option<impl Fn() + 'static>,
    ) -> Vec<crate::ContextMenuButtonItem> {
        use crate::{ContextMenuButtonItem, ContextMenuButtonKind as Kind, SelectionStatus};
        let has_range = selection.status == SelectionStatus::Uncollapsed;
        let share = if has_range
            && !cfg!(target_arch = "wasm32")
            && platform == incular_config::TargetPlatform::Android
        {
            on_share
        } else {
            None
        };
        let count = usize::from(has_range)
            + usize::from(selection.has_content)
            + usize::from(share.is_some());
        let mut items = Vec::with_capacity(count);
        if has_range {
            items.push(ContextMenuButtonItem::new(Kind::Copy, on_copy));
        }
        if let Some(on_share) = share {
            items.push(ContextMenuButtonItem::new(Kind::Share, on_share));
        }
        if selection.has_content {
            items.push(ContextMenuButtonItem::new(Kind::SelectAll, on_select_all));
        }
        items
    }

    /// Associates a focus node with the region itself, so keyboard selection
    /// works without first clicking an individual paragraph.
    #[must_use]
    pub fn focus_node(mut self, node: crate::FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Shares this region's retained selection with an application observer.
    #[must_use]
    pub fn controller(mut self, controller: SelectionAreaController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Supplies artwork for each selection handle. The region owns the
    /// geometry, platform visibility and fade; no design system is installed.
    #[must_use]
    pub fn selection_handle_builder(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, &crate::TextSelectionHandle) -> Widget + 'static,
    ) -> Self {
        self.selection_handle_builder = Some(Rc::new(builder));
        self
    }

    /// Configures the magnifier driven by selection-handle drags. Disabled
    /// by default, and only used when selection handles are supplied.
    #[must_use]
    pub fn magnifier_configuration(
        mut self,
        configuration: crate::TextMagnifierConfiguration,
    ) -> Self {
        self.magnifier_configuration = configuration;
        self
    }

    /// Builds the selection toolbar at the supplied anchors. The menu model
    /// contains the platform's ordered actions without prescribing a style.
    #[must_use]
    pub fn context_menu_builder(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, &TextContextMenu) -> Widget + 'static,
    ) -> Self {
        self.context_menu_builder = Some(Rc::new(builder));
        self
    }
}

impl From<SelectableRegion> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SelectableRegion) -> Self {
        Widget::configured_selection_area(
            value.controller.unwrap_or_default(),
            value.child,
            value.focus_node,
            value.context_menu_builder,
            value.selection_handle_builder,
            value.magnifier_configuration,
        )
    }
}

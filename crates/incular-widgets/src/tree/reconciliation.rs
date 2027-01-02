//! Element mounting, reconciliation, lazy materialization, and retained lifecycle.

use super::*;

use super::context::VisibilityObservation;
use super::focus::{instantiate_owned_focus_node, owned_focus_permission};
use super::rendering::{carry_replaced_transition, render_kind};
use super::widget::{ChangedWidget, WidgetChildren};
use crate::advanced_slivers::ImplicitAutomaticKeepAlive;
use crate::overscroll_indicator::ScrollOverscrollIndicator;
use crate::scroll_behavior::OverscrollStyle;
use crate::scrolling::SliverKeepAliveSource;
use std::ops::ControlFlow;

#[derive(Clone, Copy)]
pub(super) enum ScrollActivityHandoff {
    None,
    Driven,
    SingleChildPosition { released_fling: bool },
}

pub(super) fn editable_overlay_child_layer(
    renders: &incular_core::Arena<RenderNode>,
    node: &RenderNode,
) -> Option<incular_rendering::LayerId> {
    if !matches!(node.object.kind(), RenderKind::TextField(field) if field.has_editable_overlays) {
        return None;
    }
    let tail = node.children.last()?;
    Some(renders.get(tail.0)?.object.layers.root)
}

/// Whether a widget only builds, places, sizes or decorates its children, so
/// that apart from its semantic properties and an inherited value it provides
/// it says nothing about their semantics.
fn is_layout_wrapper(kind: &WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::LayoutBuilder { .. }
            | WidgetKind::Padding { .. }
            | WidgetKind::Align { .. }
            | WidgetKind::Constrained { .. }
            | WidgetKind::Limited { .. }
            | WidgetKind::AspectRatio { .. }
            | WidgetKind::Decorated { .. }
            | WidgetKind::Flex { .. }
            | WidgetKind::Flexible { .. }
            | WidgetKind::Wrap { .. }
            | WidgetKind::Stack { .. }
            | WidgetKind::Positioned { .. }
    )
}

/// What [`WidgetTree::apply_own_change`] leaves for the update to finish once
/// the children are reconciled.
#[derive(Default)]
struct OwnChange {
    /// The render object's own layers were attached another way.
    layer_structure: bool,
    /// The slots an indexed stack showed before and shows now.
    indexed_selection: Option<(Option<usize>, Option<usize>)>,
    #[cfg(feature = "devtools")]
    layout_reason: Option<String>,
    #[cfg(feature = "devtools")]
    paint_reason: Option<String>,
    #[cfg(feature = "devtools")]
    composite_reason: Option<String>,
}

fn uses_primary_scope(kind: &RenderKind) -> bool {
    matches!(
        kind,
        RenderKind::Scroll {
            uses_primary_scope: true,
            ..
        }
    ) || matches!(kind, RenderKind::SliverViewport { config } if config.uses_primary_scope)
        || matches!(kind, RenderKind::TwoDimensionalScrollView { config } if config.uses_primary_scope)
}

// The viewport owns the indicator. A live style or direction change
// must refresh its subscription even if the controller and children stay.
fn overscroll_notification_source(
    kind: &RenderKind,
) -> Option<(&ScrollController, OverscrollStyle, AxisDirection)> {
    let (controller, style, axis, reverse) = match kind {
        RenderKind::Scroll {
            controller,
            behavior,
            axis,
            reverse,
            ..
        } => (controller, behavior.overscroll, *axis, *reverse),
        RenderKind::SliverViewport { config } => (
            &config.controller,
            config.behavior.overscroll,
            config.axis,
            config.reverse,
        ),
        _ => return None,
    };
    let direction = match (axis, reverse) {
        (Axis::Vertical, false) => AxisDirection::Down,
        (Axis::Vertical, true) => AxisDirection::Up,
        (Axis::Horizontal, false) => AxisDirection::Right,
        (Axis::Horizontal, true) => AxisDirection::Left,
    };
    Some((controller, style, direction))
}

type GridOverscrollSources<'a> =
    [Option<(&'a ScrollController, OverscrollStyle, AxisDirection)>; 2];

fn grid_overscroll_sources(kind: &RenderKind) -> GridOverscrollSources<'_> {
    let RenderKind::TwoDimensionalScrollView { config } = kind else {
        return [None; 2];
    };
    let [(horizontal, ..), (vertical, ..)] = config.scroll_interactions();
    let (horizontal_direction, vertical_direction) = config.axis_directions();
    let [horizontal_style, vertical_style] = config.overscroll_styles;
    [
        (horizontal_style != OverscrollStyle::None).then_some((
            horizontal,
            horizontal_style,
            horizontal_direction,
        )),
        (vertical_style != OverscrollStyle::None).then_some((
            vertical,
            vertical_style,
            vertical_direction,
        )),
    ]
}

fn refresh_overscroll_registration(
    registration: &mut Option<OverscrollIndicatorRegistration>,
    source: Option<(&ScrollController, OverscrollStyle, AxisDirection)>,
    viewport: Size,
    dispatcher: &crate::NotificationDispatcher,
) -> bool {
    let Some((controller, style, direction)) = source else {
        return registration.take().is_some();
    };
    if let Some(retained) = registration.as_ref()
        && &retained.controller == controller
        && retained.indicator.update_style(style)
    {
        retained.indicator.set_axis_direction(direction);
        retained.indicator.set_viewport(viewport);
        retained.indicator.set_dispatcher(dispatcher.clone());
        return false;
    }
    // A new kind or controller must not inherit the old pull, glow or spring.
    // Replacing this registration also drops the old controller listener.
    let indicator = Rc::new(ScrollOverscrollIndicator::new(direction, style));
    indicator.set_viewport(viewport);
    indicator.set_dispatcher(dispatcher.clone());
    let weak = Rc::downgrade(&indicator);
    let subscription = controller.add_listener(move |notification| {
        if notification.depth == 0
            && let Some(indicator) = weak.upgrade()
        {
            indicator.handle(&notification);
        }
        false
    });
    registration
        .replace(OverscrollIndicatorRegistration {
            indicator,
            controller: controller.clone(),
            _subscription: subscription,
        })
        .is_some()
}

// A raw ListWheelViewport only lays out rows; the scroll-view wrapper
// delivers the scroll position's notifications.
fn wheel_notification_controller(kind: &RenderKind) -> Option<&ScrollController> {
    match kind {
        RenderKind::ListWheelScrollView { config } => Some(config.scroll_interaction().0),
        _ => None,
    }
}

fn two_dimensional_notification_controllers(kind: &RenderKind) -> Option<[&ScrollController; 2]> {
    let RenderKind::TwoDimensionalScrollView { config } = kind else {
        return None;
    };
    let [(horizontal, ..), (vertical, ..)] = config.scroll_interactions();
    Some([horizontal, vertical])
}

// Keyboard dismissal subscribes to drag updates on every mounted axis.
fn keyboard_dismiss_sources(
    kind: &RenderKind,
) -> Option<(&ScrollController, Option<&ScrollController>)> {
    use crate::ScrollViewKeyboardDismissBehavior::OnDrag;
    match kind {
        RenderKind::Scroll {
            controller,
            behavior,
            ..
        } if behavior.keyboard_dismiss == OnDrag => Some((controller, None)),
        RenderKind::SliverViewport { config } if config.behavior.keyboard_dismiss == OnDrag => {
            Some((&config.controller, None))
        }
        RenderKind::TwoDimensionalScrollView { config }
            if config.keyboard_dismiss == Some(OnDrag) =>
        {
            let [(x, ..), (y, ..)] = config.scroll_interactions();
            Some((x, Some(y)))
        }
        _ => None,
    }
}

fn render_configuration(
    widget: &Widget,
    before: Option<&Widget>,
    context: &DependencyContext,
) -> (RenderKind, Option<EdgeInsets>) {
    let Some(source) = widget.semantic_properties().bounds_insets.as_ref() else {
        return (lower_widget(widget, before, context), None);
    };
    context.build(|context| {
        let insets = source.0.value();
        (
            render_kind(widget, context),
            (!insets.is_zero()).then_some(insets),
        )
    })
}

/// The render configuration of `widget`, collecting what it reads from
/// `context` or a bound property. A widget that reads nothing needs no
/// collection, unless the one `before` it left reads to forget.
fn lower_widget(
    widget: &Widget,
    before: Option<&Widget>,
    context: &DependencyContext,
) -> RenderKind {
    let reads = |widget: &Widget| {
        widget.semantic_properties().bounds_insets.is_some() || rendering::reads_context(widget)
    };
    if reads(widget) || before.is_some_and(reads) {
        context.build(|context| render_kind(widget, context))
    } else {
        render_kind(widget, context)
    }
}

/// The inherited scope an element of `widget` provides and whether it is a
/// lookup boundary: a layout builder's environment, or the
/// [`ScrollableScope`](crate::scroll_aware_image_provider::ScrollableScope)
/// of a scroll view (Flutter's `_ScrollableScope`). A scroll view whose
/// controller is unchanged keeps `previous`, so the update is not a value
/// change.
fn element_environment(
    widget: &Widget,
    previous: Option<&InheritedScopeValue>,
) -> (Option<InheritedScopeValue>, bool) {
    use crate::scroll_aware_image_provider::{ScrollableScope, ScrollableState};
    let (controller, axis, reverse, physics, inherited) = match widget.kind() {
        WidgetKind::LayoutBuilder {
            environment,
            environment_boundary,
            ..
        } => {
            let scope = match (previous, environment) {
                (Some(previous), Some(next))
                    if previous
                        .value
                        .downcast_ref::<crate::environment::TickerModeScope>()
                        .is_some_and(|mode| {
                            next.value
                                .downcast_ref::<crate::environment::TickerModeScope>()
                                == Some(mode)
                        })
                        || previous
                            .value
                            .downcast_ref::<RuntimeEnvironment>()
                            .is_some_and(|data| {
                                next.value.downcast_ref::<RuntimeEnvironment>() == Some(data)
                            })
                        || previous
                            .value
                            .downcast_ref::<MediaQueryTextScale>()
                            .is_some_and(|scaler| {
                                next.value.downcast_ref::<MediaQueryTextScale>() == Some(scaler)
                            })
                        || previous.value.downcast_ref::<TextDirection>().is_some_and(
                            |direction| {
                                next.value.downcast_ref::<TextDirection>() == Some(direction)
                            },
                        )
                        || previous
                            .value
                            .downcast_ref::<incular_text::TextHeightBehavior>()
                            .is_some_and(|height| {
                                next.value
                                    .downcast_ref::<incular_text::TextHeightBehavior>()
                                    == Some(height)
                            })
                        || previous
                            .value
                            .downcast_ref::<crate::ScrollBehavior>()
                            .is_some_and(|behavior| {
                                next.value
                                    .downcast_ref::<crate::ScrollBehavior>()
                                    .is_some_and(|next| !next.should_notify(behavior))
                            })
                        || previous
                            .value
                            .downcast_ref::<crate::scrolling::ScopedScrollableBehavior>()
                            .is_some_and(|behavior| {
                                next.value
                                    .downcast_ref::<crate::scrolling::ScopedScrollableBehavior>()
                                    == Some(behavior)
                            })
                        || previous
                            .value
                            .downcast_ref::<crate::IconTheme>()
                            .is_some_and(|theme| {
                                next.value
                                    .downcast_ref::<crate::IconTheme>()
                                    .is_some_and(|next| next.data() == theme.data())
                            }) =>
                {
                    Some(previous.clone())
                }
                _ => environment.clone(),
            };
            return (scope, *environment_boundary);
        }
        WidgetKind::Visibility {
            reported_visible: Some(reported),
            visible,
            hidden,
            ..
        } => {
            use super::context::VisibilityScope;
            let scope = VisibilityScope {
                visible: *reported,
                ticks_enabled: *visible || hidden.animation,
            };
            return if let Some(previous) = previous
                && previous.value.downcast_ref::<VisibilityScope>() == Some(&scope)
            {
                (Some(previous.clone()), false)
            } else {
                (Some(InheritedScopeValue::new(scope)), false)
            };
        }
        WidgetKind::Visibility {
            inherited_ticker: true,
            visible,
            hidden,
            ..
        } => {
            use crate::environment::TickerModeScope;
            let mode = TickerModeScope::visibility(*visible || hidden.animation);
            return if let Some(previous) = previous
                && previous.value.downcast_ref::<TickerModeScope>() == Some(&mode)
            {
                (Some(previous.clone()), false)
            } else {
                (Some(InheritedScopeValue::new(mode)), false)
            };
        }
        WidgetKind::Gesture { callbacks, .. } if callbacks.action_scope.is_some() => {
            use super::context::MountedActionScope;
            let scope = callbacks
                .action_scope
                .as_ref()
                .expect("action scope was matched");
            if let Some(previous) = previous
                && previous
                    .value
                    .downcast_ref::<MountedActionScope>()
                    .is_some_and(|mounted| mounted.scope.same_mapping(scope))
            {
                return (Some(previous.clone()), false);
            }
            return (
                Some(InheritedScopeValue::new(MountedActionScope::new(
                    scope.clone(),
                ))),
                false,
            );
        }
        WidgetKind::Gesture { callbacks, .. }
            if callbacks.annotates_focus && callbacks.focus_node.is_some() =>
        {
            use super::context::InheritedFocusNode;
            let node = callbacks
                .focus_node
                .as_ref()
                .expect("focus node was matched");
            return if let Some(previous) = previous
                && previous
                    .value
                    .downcast_ref::<InheritedFocusNode>()
                    .is_some_and(|previous| &previous.0 == node)
            {
                (Some(previous.clone()), false)
            } else {
                (
                    Some(InheritedScopeValue::new(InheritedFocusNode(node.clone()))),
                    false,
                )
            };
        }
        WidgetKind::SelectionArea { controller, .. } => {
            // The region provides status to descendants without introducing
            // a render or element between the region and its child.
            let status = controller.selection_status_notifier();
            return if let Some(previous) = previous
                && previous
                    .value
                    .downcast_ref::<crate::SelectableRegionSelectionStatusNotifier>()
                    == Some(&status)
            {
                (Some(previous.clone()), false)
            } else {
                (Some(InheritedScopeValue::new(status)), false)
            };
        }
        WidgetKind::Scroll {
            controller,
            axis,
            reverse,
            physics,
            inherit_physics,
            ..
        } => (controller, *axis, *reverse, *physics, *inherit_physics),
        WidgetKind::SliverViewport { config } => (
            &config.controller,
            config.axis,
            config.reverse,
            config.physics,
            config.inherit_physics,
        ),
        _ => return (None, false),
    };
    let declared = ScrollableState::new(controller.clone(), axis, reverse, physics);
    if let Some(previous) = previous
        && previous
            .value
            .downcast_ref::<ScrollableScope>()
            .is_some_and(|scope| scope.matches(&declared, inherited))
    {
        return (Some(previous.clone()), false);
    }
    (
        Some(InheritedScopeValue::new(ScrollableScope::new(
            declared, inherited,
        ))),
        false,
    )
}

fn bind_scrollable_scope_to_owner(scope: Option<&InheritedScopeValue>, owner: ElementId) {
    if let Some(scope) = scope.and_then(|scope| {
        scope
            .value
            .downcast_ref::<crate::scroll_aware_image_provider::ScrollableScope>()
    }) {
        scope.bind_owner(owner);
    }
}

struct DesiredDynamicChild<K> {
    key: K,
    widget: Widget,
}

/// Row packing is not a scope for GridView tile identity. Park only
/// materialized tiles whose physical owner will change.
pub(super) struct GridTileReflow {
    owner: ElementId,
    // A freshly generated cell descriptor disambiguates equal tile
    // indexes in sibling grids. Holding it keeps the address live.
    tiles: FastHashMap<*const WidgetKind, (Widget, ElementId, ElementId)>,
    // On a switch to packed rows, the user widget goes inside a newly
    // generated cell. Match that cell's descriptor, not the user key.
    inside_cell: FastHashMap<*const WidgetKind, (Widget, ElementId)>,
    // On a switch out of packed rows, the user widget becomes a direct
    // viewport child. Its desired position is unique even without a key.
    direct: FastHashMap<usize, ElementId>,
    // When ownership changes, a synthetic row and a user-authored Row
    // may otherwise look compatible at the same generated slot.
    replaced_roots: FastHashSet<ElementId>,
}

struct DynamicChildResult<K> {
    keys: Vec<K>,
    children: Vec<ElementId>,
    provenance: Vec<ChildProvenance>,
}

/// Where one reconciled dynamic child came from: a reused old element
/// (and whether it changed position) or a fresh mount replacing a slot
/// versus entering the cache. Measurement adoption and the scroll-anchor
/// gate consume this; callers without
/// anchor math ignore it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChildProvenance {
    Reused { moved: bool },
    Fresh { replaces_slot: bool },
}

/// What [`WidgetTree::reconcile_children`] does with an unmatched old child
/// that has an exit to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Departures {
    /// Keep it in the list until its exit finishes.
    Retain,
    /// Retire it now. Table rows and decorations use this, because a
    /// departing element would hold a slot and shift later cells.
    Retire,
}

/// Whether [`WidgetTree::reconcile_children`] still has to check the new
/// sibling keys for duplicates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SiblingKeys {
    Unchecked,
    /// Prevalidation already checked exactly this list.
    Checked,
}

impl SliverScopedMediaRows {
    fn begin(&mut self, axis: Axis) {
        if self.axis != axis {
            self.axis = axis;
            self.descriptors.clear();
        }
        self.sweep = !self.sweep;
    }

    fn scope(&mut self, id: SliverChildId, unscoped: Widget) -> Widget {
        if let Some(existing) = self.descriptors.get_mut(&id)
            && existing.unscoped == unscoped
        {
            existing.seen = self.sweep;
            return existing.scoped.clone();
        }
        let mut child = unscoped.clone();
        let key = child.key().cloned();
        if key.is_some() {
            child.set_key(None);
        }
        let mut scoped = crate::MediaQuery::remove_only_padding(
            child,
            crate::scrolling::MediaAxisPadding::edges(self.axis),
        );
        if key.is_some() {
            scoped.set_key(key);
        }
        self.descriptors.insert(
            id,
            ScopedMediaRow {
                unscoped,
                scoped: scoped.clone(),
                seen: self.sweep,
            },
        );
        scoped
    }

    fn finish(&mut self) {
        self.descriptors.retain(|_, row| row.seen == self.sweep);
    }
}

/// What a mount still has to do, kept between mounts for its storage.
#[derive(Default)]
pub(super) struct MountScratch {
    work: Vec<MountWork>,
    /// The children of the widget being mounted, on their way to `work`.
    children: Vec<Widget>,
}

enum MountWork {
    Create {
        parent: Option<ElementId>,
        widget: Widget,
    },
    Finish(ElementId),
}

impl WidgetTree {
    // A detector has static children, but its focus permission depends on
    // inherited navigation. Apply that permission without introducing a lazy
    // layout builder or changing the detector's retained element identity.
    fn sync_detector_navigation(&self, id: ElementId) -> bool {
        let element = self.element_live(id, "focus detector must remain live");
        let WidgetKind::Gesture { callbacks, .. } = element.widget.kind() else {
            return false;
        };
        let Some(behavior) = callbacks.focus_behavior.as_ref() else {
            return false;
        };
        let mode = element.build_context.build(|context| {
            let context = BuildContext::new(context);
            context
                .media_query_navigation_mode()
                .unwrap_or_else(|| context.navigation_mode())
        });
        behavior.apply_detector_navigation(mode == incular_config::NavigationMode::Directional);
        true
    }

    fn sync_action_listener(&mut self, id: ElementId, old: Option<&Widget>) {
        fn listener(widget: &Widget) -> Option<&Rc<incular_gestures::MountActionListener>> {
            match widget.kind() {
                WidgetKind::Gesture { callbacks, .. } => callbacks.mount_action_listener.as_ref(),
                _ => None,
            }
        }

        let element = self.element_live_mut(id, "action listener owner must remain live");
        let previous = old.and_then(listener);
        let next = listener(&element.widget);
        match (previous, next) {
            (None, None) => {}
            (Some(previous), Some(next)) if Rc::ptr_eq(previous, next) => {}
            (_, next) => {
                let next = next.cloned();
                let state = element.auxiliary_state_mut();
                state.action_listener_registrations = None;
                state.action_listener_registrations = next.map(|attach| attach());
            }
        }
    }

    /// Subscribes the field's input formatters and `on_changed` callback to its
    /// controller. The formatters run only on user edits, and `on_changed`
    /// fires only for user edits that change the text (Flutter's contract);
    /// programmatic controller updates are stored as given.
    fn sync_edit_callbacks(&mut self, id: ElementId) {
        let errors = self.text_editing_callback_errors.clone();
        let element = self.element_live_mut(id, "editing owner must remain live");
        if let Some(editor) = element.existing_editor_state_mut() {
            editor.edit_transform_subscription = None;
            editor.edit_changed_subscription = None;
        }
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return;
        };
        let controller = spec.controller.clone();
        let transform = spec.edit_transform.clone();
        let changed = spec.edit_changed.clone();
        if let Some(transform) = transform {
            let errors = Rc::clone(&errors);
            element.editor_state_mut().edit_transform_subscription =
                Some(controller.register_edit_transform(move |old, next| {
                    super::text::call_editing_callback(
                        TextEditingCallback::InputFormatter,
                        || transform(old, next),
                        &mut |error| errors.borrow_mut().push(error),
                    )
                    .unwrap_or_else(|| next.clone())
                }));
        }
        if let Some(changed) = changed {
            let errors = Rc::clone(&errors);
            element.editor_state_mut().edit_changed_subscription =
                Some(controller.observe_user_edits(move |value| {
                    super::text::call_editing_callback(
                        TextEditingCallback::Changed,
                        || changed(&value.text),
                        &mut |error| errors.borrow_mut().push(error),
                    );
                }));
        }
        self.sync_spell_check(id);
    }

    /// Supplies the platform's default checker factory. EditableText uses it
    /// only for enabled matching configurations without a custom service.
    /// Replacing or removing the factory revokes existing default sessions.
    pub fn set_default_spell_check_provider(
        &mut self,
        provider: Option<crate::DefaultSpellCheckProvider>,
    ) {
        if crate::util::same_rc(&self.default_spell_check_provider, &provider) {
            return;
        }
        self.default_spell_check_provider = provider;
        let affected: Vec<_> = self
            .tracked
            .text_fields
            .iter()
            .copied()
            .filter(|id| {
                self.elements.get(id.0).is_some_and(|element| {
                    matches!(element.widget.kind(), WidgetKind::TextField(spec)
                    if spec.spell_check.as_ref().is_some_and(|config|
                        config.active_style().is_some() && config.service().is_none()
                    ) && !spec.spell_check_suppressed)
                })
            })
            .collect();
        for id in affected {
            let element = self.element_live_mut(id, "mounted editor must remain live");
            if let Some(editor) = element.existing_editor_state_mut() {
                editor.native_spell_checker = None;
                editor.spell_check_session = None;
            }
            if let WidgetKind::TextField(spec) = element.widget.kind()
                && let Some(menu) = &spec.context_menu
                && menu.is_spell_check_showing()
            {
                menu.hide();
            }
            self.sync_spell_check(id);
        }
    }

    /// Flutter's spell check of user edits (`updateEditingValue` calling
    /// `_performSpellCheck` when the text changed and is not empty). The
    /// results survive widget updates; a disabled configuration drops them.
    fn sync_spell_check(&mut self, id: ElementId) {
        let fallback = self.default_spell_check_provider.as_ref();
        let element = self
            .elements
            .get_mut(id.0)
            .expect("editing owner must remain live");
        if let Some(editor) = element.existing_editor_state_mut() {
            editor.spell_check_subscription = None;
        }
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return;
        };
        if let Some(menu) = &spec.context_menu
            && ((!spec.allows_spell_check_toolbar() && menu.is_spell_check_showing())
                || (!spec.has_context_menu_builder && !menu.is_spell_check_showing()))
        {
            menu.hide();
        }
        if spec.spell_check_suppressed && spec.spell_check.is_some() {
            let editor = element.editor_state_mut();
            editor.spell_check_refresh_on_enable = true;
            #[cfg(debug_assertions)]
            {
                editor.unavailable_spell_check_notice = None;
            }
            if let Some(session) = editor.spell_check_session.take() {
                session.clear();
            }
            editor.native_spell_checker = None;
            return;
        }
        let configuration = spec
            .spell_check
            .as_ref()
            .filter(|config| config.active_style().is_some());
        let custom = configuration.and_then(crate::SpellCheckConfiguration::service);
        let native = if configuration.is_some() && custom.is_none() {
            fallback
        } else {
            None
        };
        if custom.is_none() && native.is_none() {
            if let Some(menu) = &spec.context_menu
                && menu.is_spell_check_showing()
            {
                menu.hide();
            }
            #[cfg(debug_assertions)]
            if configuration.is_some() {
                let editor = element.editor_state_mut();
                editor.unavailable_spell_check_notice.get_or_insert_with(|| {
                    let active = Rc::new(());
                    let alive = Rc::downgrade(&active);
                    incular_animation::scheduler::add_post_frame_callback(move |_| {
                        if alive.upgrade().is_some() {
                            use incular_core::{FlutterError, FlutterErrorDetails};
                            FlutterError::report_error(&FlutterErrorDetails::from_flutter_error(
                                FlutterError::new("Spell check was enabled, but no compatible platform or custom spelling service is available. Pass a service or disable spell checking for this editor."),
                            ).library("widget library"));
                        }
                    });
                    active
                });
            } else if let Some(editor) = element.existing_editor_state_mut() {
                editor.unavailable_spell_check_notice = None;
            }
            if let Some(editor) = element.existing_editor_state_mut() {
                editor.native_spell_checker = None;
                editor.spell_check_session = None;
            }
            return;
        }
        let custom = custom.cloned();
        let controller = spec.controller.clone();
        let explicit_locale = spec.locale.clone();
        let context = element.build_context.clone();
        // Resolve the current inherited locale for each edit. An ordinary
        // locale update changes a retained binding without replacing the field.
        let locale = move || {
            let context = BuildContext::new(&context);
            explicit_locale
                .clone()
                .or_else(|| crate::Localizations::maybe_locale_of(&context))
                .or_else(|| context.locales().into_iter().next())
                .unwrap_or(incular_config::Locale::UNKNOWN)
        };
        let editor = element.editor_state_mut();
        #[cfg(debug_assertions)]
        {
            editor.unavailable_spell_check_notice = None;
        }
        if editor
            .spell_check_session
            .as_ref()
            .is_some_and(|session| session.bound_controller_changed(&controller))
        {
            editor.spell_check_session = None;
            editor.native_spell_checker = None;
        }
        let service = if let Some(custom) = custom {
            editor.native_spell_checker = None;
            custom
        } else {
            let provider = native.expect("the active configuration has a native provider");
            editor
                .native_spell_checker
                .get_or_insert_with(|| provider())
                .clone()
        };
        let refresh = std::mem::take(&mut editor.spell_check_refresh_on_enable);
        let session = editor
            .spell_check_session
            .get_or_insert_with(Rc::default)
            .clone();
        let native_locale =
            (service.supports_word_actions() || service.supports_lazy_suggestions()).then(&locale);
        session.bind(&service, &controller, native_locale.as_ref());
        let (on_edit_session, on_edit_service, on_edit_locale) =
            (session.clone(), service.clone(), locale.clone());
        let observed_controller = controller.clone();
        editor.spell_check_subscription = Some(controller.observe_user_edits(move |value| {
            if !value.text.is_empty() {
                on_edit_session.request(
                    &on_edit_service,
                    &on_edit_locale(),
                    &value.text,
                    &observed_controller,
                );
            } else {
                on_edit_session.clear();
            }
        }));
        if let Some(text) = refresh
            .then(|| controller.text())
            .filter(|text| !text.is_empty())
        {
            session.request(&service, &locale(), &text, &controller);
        }
    }

    fn inherited_contexts_for(
        &self,
        parent: Option<ElementId>,
        boundary: bool,
        scope: Option<&InheritedScopeValue>,
    ) -> (
        DependencyContext,
        DependencyContext,
        Option<Box<IndexedVisibilityBinding>>,
    ) {
        self.inherited_contexts_for_consumers(parent, boundary, scope, None, false)
    }

    /// `current` are the element's own contexts if it has them already.
    /// Their consumers then move to the new place.
    fn inherited_contexts_for_consumers(
        &self,
        parent: Option<ElementId>,
        boundary: bool,
        scope: Option<&InheritedScopeValue>,
        current: Option<(&DependencyContext, &DependencyContext)>,
        stack_visible: bool,
    ) -> (
        DependencyContext,
        DependencyContext,
        Option<Box<IndexedVisibilityBinding>>,
    ) {
        let (parent_build, parent_render) = parent
            .and_then(|id| self.elements.get(id.0))
            .map_or((&self.dependency_root, &self.dependency_root), |element| {
                (&element.build_context, &element.render_context)
            });
        let place = |parent: &DependencyContext, current: Option<&DependencyContext>| match (
            boundary, current,
        ) {
            (true, None) => parent.boundary_for_consumer(),
            (true, Some(current)) => current.moved_to(&parent.boundary_for_consumer()),
            (false, None) => parent.for_related_consumer(),
            (false, Some(current)) => current.moved_to(parent),
        };
        let mut build = place(parent_build, current.map(|(build, _)| build));
        let mut render = match current {
            Some((_, render)) => place(parent_render, Some(render)),
            None if boundary => parent_render
                .boundary_for_consumer()
                .for_paired_consumer(&build),
            None => parent_render.for_paired_consumer(&build),
        };
        if boundary {
            // Framework parent-data work stays local to this retained tree
            // even if the application resets its inherited values here.
            build.insert(self.automatic_keep_alives.clone());
        }
        // Positions bind to the grid's scope, and descendants inherit that
        // same scope. A disabled grid shadows the ambient restoration bucket
        // without needing an extra element or render wrapper in each cell.
        if !boundary
            && let Some(state) = parent
                .and_then(|id| self.elements.get(id.0))
                .and_then(|element| self.renders.get(element.render.0))
                .and_then(|render| render.two_dimensional_state())
        {
            if let Some(restoration) = &state.descendant_restoration {
                let kind = TypeId::of::<crate::navigation::RestorationEnvironment>();
                super::context::provide_to_both(&mut build, &mut render, kind, restoration.clone());
            }
            if let Some(positions) = &state.scrollable_scope {
                let kind = TypeId::of::<crate::TwoDimensionalScrollableState>();
                super::context::provide_to_both(&mut build, &mut render, kind, positions.clone());
            }
        }
        // Indexed selection is inherited by the direct child and its
        // descendants. Insert only a context, not a widget or render wrapper:
        // Positioned parent data and keyed child reconciliation stay direct.
        let indexed_visibility = parent
            .filter(|&id| {
                !boundary
                    && self.elements.get(id.0).is_some_and(|parent| {
                        matches!(parent.widget.kind(), WidgetKind::IndexedStack { .. })
                    })
            })
            .map(|stack| {
                let value = Rc::new(VisibilityObservation(stack_visible));
                let kind = TypeId::of::<VisibilityObservation>();
                super::context::provide_to_both(&mut build, &mut render, kind, value);
                Box::new(IndexedVisibilityBinding {
                    stack,
                    build: build.clone(),
                    render: render.clone(),
                    visible: stack_visible,
                })
            });
        if !boundary
            && parent
                .and_then(|id| self.elements.get(id.0))
                .is_some_and(|element| {
                    self.renders
                        .get(element.render.0)
                        .is_some_and(|render| uses_primary_scope(render.object.kind()))
                })
        {
            // The selected view can use the inherited position, but its
            // descendants must not attach to that same controller.
            let kind = TypeId::of::<crate::environment::PrimaryScrollScope>();
            let masked = Rc::new(crate::environment::PrimaryScrollScope::default());
            super::context::provide_to_both(&mut build, &mut render, kind, masked);
        }
        if let Some(scope) = scope {
            super::context::provide_to_both(
                &mut build,
                &mut render,
                scope.value_type(),
                scope.value.clone(),
            );
            for context in super::context::distinct_scopes(&build, &render) {
                super::context::install_scope_aspects(context, scope, &self.media_query_aspects);
                for value in scope.values().skip(1) {
                    context.replace_erased(value.value_type(), value.value.clone(), false);
                }
            }
        }
        (build, render, indexed_visibility)
    }

    /// Rebinds contexts only when inherited topology itself changes (a lookup
    /// boundary is added/removed or a scope changes the type it provides).
    /// Ordinary value updates never walk the subtree; they invalidate exact
    /// subscribers through the retained dependency tracker.
    pub(super) fn rebind_inherited_subtree(&mut self, root: ElementId, reactivated: bool) {
        self.rebind_inherited_subtree_inner(root, reactivated, false);
    }

    pub(super) fn rebind_inherited_grid_tile(&mut self, root: ElementId) {
        // Moving between synthetic grid parents is not a logical rebuild.
        // Rebind real inherited readers, but keep unaffected builder caches.
        self.rebind_inherited_subtree_inner(root, false, true);
    }

    fn rebind_inherited_subtree_inner(
        &mut self,
        root: ElementId,
        reactivated: bool,
        preserve_unaffected_builds: bool,
    ) {
        let mut work = vec![root];
        while let Some(id) = work.pop() {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let parent = element.parent;
            let boundary = element.environment_boundary;
            let scope = element.environment_override.as_deref().cloned();
            let old_build = element.build_context.clone();
            let old_render = element.render_context.clone();
            let had_inherited_build_dependencies = old_build.dependency_count() != 0;
            let widget = element.widget.clone();
            if reactivated
                && let WidgetKind::LayoutBuilder {
                    retained: Some(slot),
                    ..
                } = widget.kind()
            {
                slot.change_attachment(true);
            }
            let render = element.render;
            let children = element.children.clone();
            old_build.clear_dependencies();
            old_render.clear_dependencies();
            let indexed_visible = element
                .auxiliary_state
                .as_ref()
                .and_then(|aux| aux.indexed_visibility.as_ref())
                .is_some_and(|binding| Some(binding.stack) == parent && binding.visible);
            let (mut build_context, mut render_context, indexed_visibility) = self
                .inherited_contexts_for_consumers(
                    parent,
                    boundary,
                    scope.as_ref(),
                    Some((&old_build, &old_render)),
                    indexed_visible,
                );
            let old_implicit = element
                .auxiliary_state
                .as_ref()
                .and_then(|aux| aux.implicit_keep_alive.as_ref());
            let wants_implicit = widget.has_implicit_keep_alive_scope();
            let new_implicit = (wants_implicit && old_implicit.is_none()).then(|| {
                ImplicitAutomaticKeepAlive::new(
                    &self.automatic_keep_alives,
                    old_build.consumer_id(),
                )
            });
            if wants_implicit && let Some(scope) = old_implicit.or(new_implicit.as_ref()) {
                let (kind, value) = scope.inherit(&build_context);
                super::context::provide_to_both(
                    &mut build_context,
                    &mut render_context,
                    kind,
                    value,
                );
            }
            let (new_kind, insets) = render_configuration(&widget, None, &render_context);
            let old_kind = self
                .render_live(render, "rebound render must remain live")
                .object
                .shared_kind();
            self.adopt_viewport_state(&old_kind, &new_kind);
            self.check_scroll_notification_source_change(render, &new_kind);
            self.update_semantic_bounds_insets(render, insets);
            let invalidation =
                self.update_render_kind(render, new_kind, "rebound render must remain live");
            if let Some(element) = self.elements.get_mut(id.0) {
                let mut dependency_effect_pending = false;
                if let Some(effect) = element
                    .auxiliary_state
                    .as_mut()
                    .and_then(|auxiliary| auxiliary.dependency_effect.as_mut())
                {
                    effect.pending |= effect.context.dependency_count() != 0;
                    dependency_effect_pending = effect.pending;
                    effect.context.clear_dependencies();
                    effect.context = effect.context.moved_to(&build_context);
                }
                element.build_context = build_context;
                element.render_context = render_context;
                if let Some(scope) = new_implicit {
                    element.auxiliary_state_mut().implicit_keep_alive = Some(scope);
                } else if !wants_implicit && let Some(aux) = element.auxiliary_state.as_mut() {
                    aux.implicit_keep_alive = None;
                }
                if let Some(binding) = indexed_visibility {
                    element.auxiliary_state_mut().indexed_visibility = Some(binding);
                } else if let Some(aux) = element.auxiliary_state.as_mut() {
                    aux.indexed_visibility = None;
                }
                // A stateful widget must rebuild on activation even if it
                // neither changed descriptors nor read an inherited value.
                // Other retained consumers keep their dependency-based
                // fast path; an independently pending effect still runs.
                let stateful_reactivation = reactivated
                    && matches!(widget.kind(), WidgetKind::LayoutBuilder {
                        retained: Some(slot), ..
                    } if slot.rebuild_on_reactivation());
                if (!reactivated && !preserve_unaffected_builds)
                    || stateful_reactivation
                    || had_inherited_build_dependencies
                    || dependency_effect_pending
                {
                    element.reset_layout_builder_state();
                }
            }
            if reactivated {
                if !self.snapshot_boundaries.is_empty()
                    && self.snapshot_boundaries.contains(&render)
                {
                    self.forget_frozen_snapshot(render);
                    self.mark_render_dirty(render, DirtyFlags::PAINT, false);
                }
                self.note_reactivated_autofocus(id, &widget);
            }
            self.refresh_reparented_scroll_storage(id, render);
            self.sync_detector_navigation(id);
            if matches!(widget.kind(), WidgetKind::TextField(spec) if spec.spell_check.is_some()) {
                self.sync_spell_check(id);
            }
            if matches!(widget.kind(), WidgetKind::LayoutBuilder { .. })
                || invalidation.contains(Invalidation::LAYOUT)
            {
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            } else if invalidation.contains(Invalidation::PAINT) {
                self.mark_render_dirty(render, DirtyFlags::PAINT, false);
            }
            self.apply_inherited_composite_update(render, invalidation);
            work.extend(children.into_iter().rev());
        }
    }

    /// Requires a direct update to target the same retained widget type.
    /// Type changes belong in the parent's child reconciliation.
    #[doc(hidden)]
    pub fn validate_retained_update(&self, id: ElementId, new: &Widget) -> Result<(), TreeError> {
        let current = self
            .elements
            .get(id.0)
            .ok_or(TreeError::MissingElement(id))?;
        if !current.widget.has_same_type(new) {
            return Err(TreeError::InvalidWidgetConfiguration {
                widget: new.debug_type_name(),
                reason: format!(
                    "cannot directly update a mounted {} with a different widget type; update its parent to replace the child",
                    current.widget.debug_type_name(),
                ),
            });
        }
        Ok(())
    }

    /// Updates the configuration of an existing element. To replace it with
    /// a different widget type, update the parent that supplies the child.
    pub fn update(&mut self, id: ElementId, widget: Widget) -> Result<(), TreeError> {
        self.validate_retained_update(id, &widget)?;
        // Bounded prevalidation, mirroring mount_element: reject duplicate
        // keys on the immutable description before destructive
        // reconciliation, so a failed update leaves prior retained state
        // untouched. This covers only statically present descriptors —
        // builder-generated children validate when their builders
        // execute, and surface execution errors instead. Deliberately not
        // a rollback framework — beyond key topology, update errors
        // remain best-effort partial as before — just a single upfront
        // pass over what reconciliation would check level by level anyway.
        self.validate_widget_subtree(&widget, self.parent(id))?;
        self.describe_apart(id);
        let previous = &self.element_live(id, "updated child").widget;
        let old_request = previous.explicit_keep_alive_request();
        // The implicit scope belongs to the delegate slot, not the local
        // configuration a caller is replacing within that slot.
        let widget = if previous.has_implicit_keep_alive_scope() {
            widget.with_implicit_keep_alive_scope()
        } else {
            widget
        };
        let new_request = widget.explicit_keep_alive_request();
        let changed = self.with_static_scope_batch(|tree| {
            tree.with_global_key_transaction(|tree| tree.update_existing(id, &widget))
        })?;
        // A skipped root retains its complete subtree and existing listener
        // registrations. Rebuilding those registrations would walk unchanged
        // descendants after reconciliation had just avoided that work.
        if changed {
            if old_request != new_request {
                self.apply_materialized_keep_alive(
                    id,
                    new_request,
                    SliverKeepAliveSource::Explicit,
                );
            }
            self.refresh_notification_listeners();
        }
        Ok(())
    }

    pub(super) fn with_static_scope_batch<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        let previous = std::mem::replace(&mut self.tracked.batch_static_scope_updates, true);
        let result = run(self);
        self.tracked.batch_static_scope_updates = previous;
        result
    }

    /// KeepAlive is parent data. Route a local update to its materializer
    /// before the next viewport pass so rebuilding the list is unnecessary.
    fn apply_materialized_keep_alive(
        &mut self,
        id: ElementId,
        keep_alive: bool,
        source: SliverKeepAliveSource,
    ) {
        let Some(parent) = self.parent(id) else {
            return;
        };
        let parent_element = self.element_live(parent, "updated child's parent");
        let render = parent_element.render;
        let explicit_vicinity = if source == SliverKeepAliveSource::Explicit
            && self
                .render_live(render, "updated child's parent")
                .two_dimensional_state()
                .is_some()
        {
            parent_element
                .children
                .iter()
                .position(|child| *child == id)
                .and_then(|index| parent_element.advanced_child_keys().get(index))
                .and_then(|key| match key {
                    AdvancedChildKey::TwoDimensional(vicinity) => Some(*vicinity),
                    _ => None,
                })
        } else {
            None
        };
        if let Some(state) = self
            .renders
            .get_mut(render.0)
            .and_then(|node| node.two_dimensional_state_mut())
        {
            let accept = source != SliverKeepAliveSource::Focus
                || self
                    .elements
                    .get(id.0)
                    .is_some_and(|cell| cell.widget.has_automatic_keep_alive_scope());
            if let Some(vicinity) = explicit_vicinity
                && let Some(cached) = state
                    .viewport
                    .as_mut()
                    .and_then(|viewport| viewport.cached_child_mut(vicinity))
            {
                // Keep the parent data with the cached descriptor so an
                // unrelated scroll pass cannot replay the old request.
                *cached = cached.clone().with_keep_alive_request(keep_alive);
            }
            if accept
                && state.update_keep_alive(id, source, keep_alive)
                && (source != SliverKeepAliveSource::Explicit || !keep_alive)
            {
                self.mark_render_dirty(render, DirtyFlags::LAYOUT, true);
            }
            return;
        }
        let parent_widget = &self.element_live(parent, "updated child's parent").widget;
        let (owner, row, grid_tile) = if let Some(Key::GridCell(tile)) = parent_widget.key() {
            let Some(row) = self.parent(parent) else {
                return;
            };
            let Some(owner) = self.parent(row) else {
                return;
            };
            (owner, row, Some(*tile))
        } else {
            (parent, id, None)
        };
        let viewport = self.element_live(owner, "keep-alive data owner");
        let Some(slot) = viewport.children.iter().position(|child| *child == row) else {
            return;
        };
        let Some(scoped) = viewport.sliver_child_ids().get(slot).copied() else {
            return;
        };
        let render = viewport.render;
        let RenderKind::SliverViewport { config } = self
            .render_live(render, "keep-alive viewport")
            .object
            .kind()
        else {
            return;
        };
        let changed = config
            .delegate
            .update_child_retention(scoped, grid_tile, source, keep_alive);
        if changed {
            self.mark_render_dirty(render, DirtyFlags::LAYOUT, true);
        }
    }

    pub(super) fn apply_automatic_keep_alive_changes(&mut self) {
        for (consumer, keep_alive) in self.automatic_keep_alives.take() {
            let Some((id, InheritedDependencyKind::Build)) = self.inherited_consumer(consumer)
            else {
                continue;
            };
            if self
                .elements
                .get(id.0)
                .is_some_and(|element| element.widget.has_automatic_keep_alive_scope())
            {
                self.apply_materialized_keep_alive(
                    id,
                    keep_alive,
                    SliverKeepAliveSource::Automatic,
                );
            }
        }
    }

    /// AutomaticKeepAlive for the focused EditableText. Route the request
    /// through each materialized ancestor without altering explicit KeepAlive.
    pub(super) fn set_editor_sliver_keep_alive(&mut self, editor: ElementId, focused: bool) {
        let mut child = editor;
        while let Some(parent) = self.parent(child) {
            let entry = self.element_live(parent, "retained editor ancestor");
            if matches!(entry.widget.key(), Some(Key::GridCell(_)))
                || matches!(
                    self.render_live(entry.render, "editor ancestor render")
                        .object
                        .kind(),
                    RenderKind::SliverViewport { .. }
                        | RenderKind::TwoDimensionalViewport { .. }
                        | RenderKind::TwoDimensionalScrollView { .. }
                )
            {
                self.apply_materialized_keep_alive(child, focused, SliverKeepAliveSource::Focus);
            }
            child = parent;
        }
    }

    pub(super) fn mount_element(
        &mut self,
        parent: Option<ElementId>,
        widget: Widget,
    ) -> Result<ElementId, TreeError> {
        // Mount is intentionally transactional for application-authored
        // configuration errors. Validate the complete immutable description
        // before allocating any retained elements, render nodes, layers, or
        // subscriptions.
        self.validate_widget_subtree(&widget, parent)?;
        self.mount_validated(parent, widget)
    }

    /// Mounts a description that already passed validation below `parent`.
    fn mount_validated(
        &mut self,
        parent: Option<ElementId>,
        widget: Widget,
    ) -> Result<ElementId, TreeError> {
        self.with_global_key_transaction(|tree| tree.mount_element_inner(parent, widget))
    }

    fn mount_element_inner(
        &mut self,
        parent: Option<ElementId>,
        widget: Widget,
    ) -> Result<ElementId, TreeError> {
        // Taken, so a mount inside this one starts its own; a failed mount
        // drops what it had queued.
        let mut scratch = std::mem::take(&mut self.mount_scratch);
        let root = self.mount_queued(parent, widget, &mut scratch)?;
        self.mount_scratch = scratch;
        Ok(root)
    }

    fn mount_queued(
        &mut self,
        parent: Option<ElementId>,
        widget: Widget,
        MountScratch { work, children }: &mut MountScratch,
    ) -> Result<ElementId, TreeError> {
        work.push(MountWork::Create { parent, widget });
        let mut root = None;
        while let Some(next) = work.pop() {
            match next {
                MountWork::Create { parent, mut widget } => {
                    // A retained tile or a global key can bring its element
                    // from another parent instead of mounting a new one.
                    if let Some(owner) = parent
                        && let Some(id) = self.retake_moving_element(owner, &widget)?
                    {
                        if root.is_none() {
                            root = Some(id);
                        }
                        self.element_live_mut(owner, "mount parent must remain live")
                            .children
                            .push(id);
                        continue;
                    }
                    self.claim_global_key(&widget)?;
                    super::editable_overlays::prepare(&mut widget, None);
                    children.extend(widget.children_refs().into_iter().cloned());
                    let id = self.mount_element_node(parent, widget)?;
                    if root.is_none() {
                        root = Some(id);
                    }
                    if let Some(parent) = parent {
                        self.element_live_mut(parent, "mount parent must remain live")
                            .children
                            .push(id);
                    }
                    if !children.is_empty() {
                        // Growing by one push at a time would start at four
                        // places, and most elements have a single child.
                        self.element_live_mut(id, "mounted element must remain live")
                            .children
                            .reserve_exact(children.len());
                    }
                    work.push(MountWork::Finish(id));
                    work.extend(children.drain(..).rev().map(|widget| MountWork::Create {
                        parent: Some(id),
                        widget,
                    }));
                }
                MountWork::Finish(id) => {
                    self.refresh_indexed_visibility(id);
                    // A builder has neither content of its own nor, before
                    // its first layout, a child.
                    if !self.elements.get(id.0).is_some_and(|element| {
                        element.children.is_empty()
                            && matches!(element.widget.kind(), WidgetKind::LayoutBuilder { .. })
                    }) {
                        self.sync_render_children(id);
                    }
                    self.mount_raw_input_state(id);
                    if self
                        .elements
                        .get(id.0)
                        .is_some_and(|element| element.parent.is_none())
                    {
                        let layer = self
                            .render_for_live_element(id, "mounted root must own a live render")
                            .object
                            .layers
                            .root;
                        self.compositor.set_root(layer);
                    }
                }
            }
        }
        Ok(root.expect("mount work always contains the root widget"))
    }

    pub(super) fn mount_element_node(
        &mut self,
        parent: Option<ElementId>,
        mut widget: Widget,
    ) -> Result<ElementId, TreeError> {
        if owned_focus_permission(&widget).is_some() {
            instantiate_owned_focus_node(&mut widget, None);
        }
        if let Some(mounted) = widget.instantiate_mount_scoped_builder() {
            widget = mounted;
        }
        let handlers = &mut self.pending_handlers;
        let next = &mut self.next_action;
        widget.bind_callbacks(&mut |callback| {
            let action = ActionId(*next);
            *next += 1;
            handlers.push((action, callback));
            action
        });
        let (environment_override, environment_boundary) = element_environment(&widget, None);
        let platform_menu_binding = environment_override
            .as_ref()
            .and_then(|scope| {
                scope
                    .value
                    .downcast_ref::<crate::platform_widgets::PlatformMenuRetainedMarker>()
            })
            .map(|marker| marker.binding.clone());
        let (mut build_context, mut render_context, indexed_visibility) = self
            .inherited_contexts_for(parent, environment_boundary, environment_override.as_ref());
        let implicit_keep_alive = widget.has_implicit_keep_alive_scope().then(|| {
            ImplicitAutomaticKeepAlive::new(
                &self.automatic_keep_alives,
                build_context.consumer_id(),
            )
        });
        if let Some(scope) = &implicit_keep_alive {
            // Only builds look for listeners. The render consumer gets the
            // value too so that both keep one scope: everything provided
            // below the row is then stored once, not once for each.
            let (kind, value) = scope.inherit(&build_context);
            super::context::provide_to_both(&mut build_context, &mut render_context, kind, value);
        }
        let auxiliary_state =
            (indexed_visibility.is_some() || implicit_keep_alive.is_some()).then(|| {
                Box::new(ElementAuxiliaryState {
                    indexed_visibility,
                    implicit_keep_alive,
                    ..Default::default()
                })
            });
        // As in an update, a validated descriptor had its keys checked.
        if !widget.validation_cached(true) {
            self.check_widget_child_keys(None, &widget, widget.children_refs())?;
        }
        let layers = RenderLayers::create(&mut self.compositor, widget.kind());
        let (kind, insets) = render_configuration(&widget, None, &render_context);
        // A new render starts out needing paint.
        self.paint_marks += 1;
        let render = self.renders.insert(RenderNode {
            parent: None,
            children: ChildIds::new(),
            geometry: RenderGeometry {
                size: Size::ZERO,
                offset: Offset::ZERO,
                constraints: None,
                baseline: None,
            },
            dirty: DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            parked: false,
            sliver_cache_only: false,
            parent_sliver_layers: None,
            subtree_needs_paint: true,
            semantics_dirty: SemanticsDirty::Subtree,
            subtree_needs_semantics: true,
            semantics_mark_pass: self.semantics_pass,
            element: None,
            object: RenderObjectPayload::new(kind, layers),
            hit_index: std::cell::OnceCell::new(),
            measured: std::cell::Cell::new(false),
            marked_path: 0,
            parent_reads: crate::render_box::ChildReads::ALL,
        });
        if let Some(insets) = insets {
            self.semantic_bounds_insets
                .insert(RenderObjectId(render), insets);
        }
        self.update_content_sensitivity_registration(None, environment_override.as_ref());
        #[cfg(debug_assertions)]
        let auxiliary_state = {
            let mut state = auxiliary_state;
            if let Some(allocation) =
                incular_core::memory::allocations::ObjectLifetime::new_if_observed(
                    "widgets", "Element",
                )
            {
                state.get_or_insert_with(Default::default).allocation = Some(allocation);
            }
            state
        };
        let consumer = build_context.consumer_id();
        debug_assert_eq!(
            render_context.consumer_id().first_of_pair(),
            consumer,
            "one entry finds both consumers of an element"
        );
        let id = ElementId(self.elements.insert(Element {
            parent,
            children: ChildIds::new(),
            widget: widget.clone(),
            render: RenderObjectId(render),
            dirty: DirtyFlags::NONE,
            scrolling_state: None,
            auxiliary_state,
            builder_state: None,
            build_context,
            render_context,
            environment_override: environment_override.map(Box::new),
            environment_boundary,
            flags: ElementFlags::empty(),
            tracked: 0,
            #[cfg(feature = "devtools")]
            dev: ElementDevData::default(),
        }));
        #[cfg(debug_assertions)]
        {
            self.build_invalidation.set_parent(id, parent);
            self.register_layer_debug_creator(id, &widget);
        }
        if matches!(
            widget.kind(),
            WidgetKind::Scroll { .. } | WidgetKind::SliverViewport { .. }
        ) {
            bind_scrollable_scope_to_owner(
                self.element_live(id, "mounted scroll scope")
                    .environment_override
                    .as_deref(),
                id,
            );
        }
        self.sync_detector_navigation(id);
        self.note_mounted_autofocus(id, &widget);
        self.register_autofill_element(id, &widget);
        let owner = &mut self
            .renders
            .get_mut(render)
            .expect("render created for this element")
            .element;
        debug_assert!(owner.is_none(), "a render belongs to only one element");
        *owner = Some(id);
        self.register_global_key(id, &widget);
        self.retrack(id);
        self.sync_custom_painter_repaint(RenderObjectId(render));
        self.inherited_consumers.insert(consumer, id);
        if let WidgetKind::SelectionListener { notifier, .. } = widget.kind() {
            notifier.register();
        }
        self.sync_action_listener(id, None);
        self.sync_edit_callbacks(id);
        if let Some(binding) = platform_menu_binding {
            binding.set_intent_sink(
                self.dependency_root
                    .read::<crate::platform_widgets::PlatformMenuIntentSink>(),
            );
            binding.install_if_bound();
        }
        self.diagnostics.mounts += 1;
        Ok(id)
    }

    #[cfg(debug_assertions)]
    pub(super) fn register_layer_debug_creator(&mut self, id: ElementId, widget: &Widget) {
        let creator = incular_rendering::LayerDebugCreator {
            tree_id: self.tree_id(),
            element: id.0,
            widget_type: widget.debug_type_name(),
        };
        if let Some(layer) = self.render_compositing_layer(id) {
            self.compositor.set_debug_creator(layer, creator);
        }
        if let Some(render) = self.render_id(id).and_then(|id| self.renders.get(id.0)) {
            render.object.layers.visit_image_filter_layer_ids(|layer| {
                self.compositor.set_debug_creator(layer, creator);
            });
        }
    }

    fn update_layers_from_kind(&mut self, render: RenderObjectId, kind: &RenderKind) {
        let content_transform = self.content_transform(render);
        let node = self
            .renders
            .get(render.0)
            .expect("updated render must remain live");
        node.object.layers.update_from_kind(
            &mut self.compositor,
            kind,
            node.size,
            content_transform,
        );
    }

    /// A subscribed render object can change its compositor properties
    /// without changing either its widget descriptor or its layout.
    fn apply_inherited_composite_update(
        &mut self,
        render: RenderObjectId,
        invalidation: Invalidation,
    ) {
        if !invalidation.contains(Invalidation::COMPOSITE) {
            return;
        }
        let kind = self
            .render_live(render, "inherited render must remain live")
            .object
            .shared_kind();
        self.update_layers_from_kind(render, &kind);
        if let Some(alpha) = super::painting::effective_opacity(&kind) {
            self.update_render_opacity(render, alpha);
        }
        self.resume_geometry_paint(render, &kind);
        #[cfg(debug_assertions)]
        if self.debug_paint_clip_shapes && super::debug_clip_shapes::is_debug_clip_proxy(&kind) {
            self.invalidate_debug_clip_shape(render);
        }
        if self
            .render_live(render, "inherited render must remain live")
            .object
            .layers
            .has_box_semantic_clip(&kind)
        {
            // A live reclip can change the accessibility rectangle without
            // changing the retained widget or any child's layout.
            self.mark_render_semantics(render, SemanticsDirty::Subtree);
        }
        self.diagnostics.compositor_only_updates += 1;
    }

    pub(super) fn update_semantic_bounds_insets(
        &mut self,
        render: RenderObjectId,
        insets: Option<EdgeInsets>,
    ) {
        let previous = match insets {
            Some(insets) => self.semantic_bounds_insets.insert(render, insets),
            None if !self.semantic_bounds_insets.is_empty() => {
                self.semantic_bounds_insets.remove(&render)
            }
            None => None,
        };
        if previous != insets {
            self.mark_render_semantics(render, SemanticsDirty::OwnBounds);
        }
    }

    pub(super) fn apply_inherited_invalidations(&mut self) {
        let dirty = self.dependency_root.take_dirty_consumers();
        self.apply_dirty_consumers(dirty);
    }

    fn apply_descendant_build_invalidations(&mut self, owner: ElementId) {
        if !self.dependency_root.has_dirty_consumers() {
            return;
        }
        // A descendant may still be reached in this layout even if its
        // immutable descriptor did not change. Leave ancestors and unrelated
        // branches queued for the next normal frame.
        let dirty = self.dependency_root.take_dirty_consumers_where(|consumer| {
            self.inherited_consumers
                .get(&consumer.first_of_pair())
                .is_some_and(|&target| target != owner && self.is_inclusive_ancestor(owner, target))
        });
        self.apply_dirty_consumers(dirty);
    }

    // Callbacks may write a signal after layout. Drain only properties that
    // can still be published this frame, never late builders or layout inputs.
    pub(super) fn flush_visual_properties(&mut self, composite: bool) {
        if !self.dependency_root.has_dirty_consumers() {
            return;
        }
        let dirty = self.dependency_root.take_dirty_consumers_where(|consumer| {
            let Some((id, InheritedDependencyKind::Render)) = self.inherited_consumer(consumer)
            else {
                return false;
            };
            let Some(element) = self.elements.get(id.0) else {
                return false;
            };
            match element.widget.kind() {
                WidgetKind::Colored { color, .. } => color.source().is_some(),
                WidgetKind::Transform { transform, .. } => {
                    composite && transform.source().is_some()
                }
                WidgetKind::Opacity { alpha, .. } => composite && alpha.source().is_some(),
                _ => false,
            }
        });
        self.apply_dirty_consumers(dirty);
    }

    /// The live element `consumer` reads for, and which of its consumers it is.
    fn inherited_consumer(
        &self,
        consumer: ConsumerId,
    ) -> Option<(ElementId, InheritedDependencyKind)> {
        let id = *self.inherited_consumers.get(&consumer.first_of_pair())?;
        let element = self.elements.get(id.0)?;
        let kind = if consumer == element.build_context.consumer_id() {
            InheritedDependencyKind::Build
        } else if consumer == element.render_context.consumer_id() {
            InheritedDependencyKind::Render
        } else {
            InheritedDependencyKind::Effect
        };
        Some((id, kind))
    }

    fn apply_dirty_consumers(&mut self, dirty: Vec<ConsumerId>) {
        for consumer in dirty {
            let Some((id, kind)) = self.inherited_consumer(consumer) else {
                continue;
            };
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let render = element.render;
            match kind {
                InheritedDependencyKind::Build => {
                    if self.sync_detector_navigation(id) {
                        self.retrack(id);
                        continue;
                    }
                    if let Some(element) = self.elements.get_mut(id.0) {
                        element.reset_layout_builder_state();
                    }
                    self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
                    // The drain is the content-change source: a build
                    // dependency changed value, so a rebuilt descendant may
                    // measure differently. Invalidate the enclosing sliver
                    // now; scrolling and measurement never enter this drain.
                    self.invalidate_enclosing_sliver_measurement(id);
                }
                InheritedDependencyKind::Effect => {
                    if let Some(element) = self.elements.get_mut(id.0)
                        && let Some(effect) = element
                            .auxiliary_state
                            .as_mut()
                            .and_then(|auxiliary| auxiliary.dependency_effect.as_mut())
                    {
                        effect.pending = true;
                        element.reset_layout_builder_state();
                        self.mark_render_dirty(
                            render,
                            DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                            true,
                        );
                    }
                }
                InheritedDependencyKind::Render => {
                    if self.refresh_bound_property(id, render) {
                        continue;
                    }
                    let (widget, context) = {
                        let element = self.element_live(id, "inherited consumer must remain live");
                        (element.widget.clone(), element.render_context.clone())
                    };
                    let (new_kind, insets) = render_configuration(&widget, None, &context);
                    let old_kind = self
                        .render_live(render, "inherited render must remain live")
                        .object
                        .shared_kind();
                    self.adopt_viewport_state(&old_kind, &new_kind);
                    let primary_scope_changed = uses_primary_scope(&new_kind)
                        != uses_primary_scope(
                            self.render_live(render, "inherited render").object.kind(),
                        );
                    self.check_scroll_notification_source_change(render, &new_kind);
                    self.update_semantic_bounds_insets(render, insets);
                    let invalidation = self.update_render_kind(
                        render,
                        new_kind,
                        "inherited render must remain live",
                    );
                    if invalidation.contains(Invalidation::LAYOUT) {
                        self.mark_render_dirty(
                            render,
                            DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                            true,
                        );
                        // Layout-affecting render updates (a re-wrapped text
                        // run, for example) change intrinsic size without
                        // rebuilding any widget. Paint-only updates take no
                        // invalidation branch here by construction.
                        self.invalidate_enclosing_sliver_measurement(id);
                    } else if invalidation.contains(Invalidation::PAINT) {
                        self.mark_render_dirty(render, DirtyFlags::PAINT, false);
                    }
                    self.apply_inherited_composite_update(render, invalidation);
                    if primary_scope_changed {
                        let children = self
                            .element_live(id, "inherited scroll scope")
                            .children
                            .clone();
                        for child in children {
                            self.rebind_inherited_subtree(child, false);
                        }
                    }
                }
            }
        }
    }

    /// Returns whether the retained descriptor was reconciled rather than
    /// skipped. Callers can avoid whole-tree follow-up work for a skipped root.
    pub(super) fn update_existing(
        &mut self,
        id: ElementId,
        widget: &Widget,
    ) -> Result<bool, TreeError> {
        self.claim_global_key(widget)?;
        // Most children of a rebuilt parent come back unchanged: compare
        // before taking a copy and preparing to recurse. Binding callbacks
        // cannot make a different widget equal, since it hands out new action
        // ids. A platform menu is compared once it has its retained binding.
        let retains_menu = self.platform_menu_marker(id).is_some();
        // Held while the children update, which look up what it found.
        let _changed = if retains_menu {
            None
        } else {
            match self.changed_description(id, widget)? {
                Some(changed) => Some(changed),
                None => return Ok(false),
            }
        };
        let mut widget = widget.clone();
        let platform_menu_reconciliation = if retains_menu {
            self.prepare_platform_menu_reconciliation(id, &mut widget)
        } else {
            None
        };
        let handlers = &mut self.pending_handlers;
        let next = &mut self.next_action;
        widget.bind_callbacks(&mut |callback| {
            let action = ActionId(*next);
            *next += 1;
            handlers.push((action, callback));
            action
        });
        let result = with_recursive_tree_stack(|| {
            if retains_menu {
                self.update_existing_inner(id, &widget)
            } else {
                self.update_changed(id, &widget)
            }
        });
        if result.is_ok()
            && let Some((retained, incoming)) = platform_menu_reconciliation
        {
            retained.reconcile_from(&incoming);
        }
        result
    }

    /// The binding a mounted platform menu scope retains, if `id` is one.
    fn platform_menu_marker(
        &self,
        id: ElementId,
    ) -> Option<&crate::platform_widgets::PlatformMenuRetainedMarker> {
        self.elements
            .get(id.0)?
            .environment_override
            .as_deref()?
            .value
            .downcast_ref()
    }

    fn prepare_platform_menu_reconciliation(
        &self,
        id: ElementId,
        widget: &mut Widget,
    ) -> Option<(
        crate::platform_widgets::PlatformMenuBinding,
        crate::platform_widgets::PlatformMenuBinding,
    )> {
        let retained = self.platform_menu_marker(id)?.binding.clone();
        let old_scope = self
            .elements
            .get(id.0)
            .and_then(|element| element.environment_override.as_deref().cloned())?;
        let new_marker =
            widget.environment_value::<crate::platform_widgets::PlatformMenuRetainedMarker>()?;
        let incoming = new_marker.binding.clone();
        if let WidgetKind::LayoutBuilder { environment, .. } = widget.kind_mut() {
            *environment = Some(old_scope);
        }
        Some((retained, incoming))
    }

    pub(super) fn update_existing_inner(
        &mut self,
        id: ElementId,
        widget: &Widget,
    ) -> Result<bool, TreeError> {
        let Some(_changed) = self.changed_description(id, widget)? else {
            return Ok(false);
        };
        self.update_changed(id, widget)
    }

    fn update_changed(&mut self, id: ElementId, widget: &Widget) -> Result<bool, TreeError> {
        let result = self.apply_changed_update(id, widget);
        if result.is_err() {
            // The element may hold the new description while its children
            // still show the old one. The next update has to visit them.
            if let Some(element) = self.elements.get_mut(id.0) {
                element.flags.insert(ElementFlags::DESCRIBED_APART);
            }
            self.describe_apart(id);
        }
        result
    }

    /// Retains the element and everything below it if `widget` describes what
    /// it already shows, and returns `None`. Otherwise returns what the
    /// comparison found out about the subtree, to hold while it updates.
    fn changed_description(
        &mut self,
        id: ElementId,
        widget: &Widget,
    ) -> Result<Option<ChangedWidget>, TreeError> {
        let element = self
            .elements
            .get_mut(id.0)
            .ok_or(TreeError::MissingElement(id))?;
        if element.flags.contains(ElementFlags::DESCRIBED_APART) {
            if !element.widget.can_skip_update(widget) {
                return Ok(Some(ChangedWidget::uncompared()));
            }
        } else if let Some(changed) = element.widget.changed_by(widget) {
            return Ok(Some(changed));
        }
        // This update satisfies only this element's build request. Dirty
        // descendants and independently scheduled layout work remain live.
        #[cfg(any(debug_assertions, feature = "devtools"))]
        element.widget.copy_inspector_source(widget);
        element.dirty.remove(DirtyFlags::BUILD);
        self.diagnostics.identical_child_bailouts += 1;
        Ok(None)
    }

    /// Notes that `id` is about to show another description than the one its
    /// ancestors hold for it. They cannot be skipped by comparing those.
    pub(super) fn describe_apart(&mut self, id: ElementId) {
        let mut ancestor = self.parent(id);
        while let Some(id) = ancestor
            && let Some(element) = self.elements.get_mut(id.0)
            && !element.flags.contains(ElementFlags::DESCRIBED_APART)
        {
            element.flags.insert(ElementFlags::DESCRIBED_APART);
            ancestor = element.parent;
        }
    }

    /// Updates an element whose new descriptor differs from its current one.
    fn apply_changed_update(&mut self, id: ElementId, widget: &Widget) -> Result<bool, TreeError> {
        let _node_guard = self.guard_element(FramePhase::Build, id);
        let current = self
            .elements
            .get(id.0)
            .ok_or(TreeError::MissingElement(id))?;
        let old_excluded = current.widget.semantic_properties().sliver_scroll_excluded;
        let new_excluded = widget.semantic_properties().sliver_scroll_excluded;
        if old_excluded != new_excluded
            && current
                .widget
                .can_skip_update(&widget.clone().with_sliver_scroll_exclusion(old_excluded))
        {
            // A pinned sliver can cross into or out of the viewport's
            // scrolling accessibility pane while its widget stays the same.
            // Update the inherited tag, not the render or child descriptors.
            let render = current.render;
            let element = self.element_live_mut(id, "sliver semantic tag update");
            element.widget = widget.clone();
            element.dirty.remove(DirtyFlags::BUILD);
            self.mark_render_semantics(render, SemanticsDirty::Subtree);
            return Ok(true);
        }
        #[cfg(feature = "devtools")]
        let overridden = self.devtools_overridden_widget(id, widget);
        #[cfg(feature = "devtools")]
        let widget = overridden.as_ref().unwrap_or(widget);
        #[cfg(feature = "devtools")]
        let trace = self.devtools_trace_begin_element(id, TracePhase::Build);
        let old = self
            .elements
            .get(id.0)
            .ok_or(TreeError::MissingElement(id))?
            .widget
            .clone();
        let mut prepared_overlay_widget;
        let widget = if matches!(widget.kind(), WidgetKind::TextField(spec) if spec.overlay_config.is_some())
            || matches!(old.kind(), WidgetKind::TextField(spec) if spec.mounted_overlays.is_some())
        {
            prepared_overlay_widget = widget.clone();
            super::editable_overlays::prepare(&mut prepared_overlay_widget, Some(&old));
            &prepared_overlay_widget
        } else {
            widget
        };
        let resolved_focus = owned_focus_permission(widget).map(|_| {
            let mut mounted = widget.clone();
            instantiate_owned_focus_node(&mut mounted, Some(&old));
            mounted
        });
        let widget = resolved_focus.as_ref().unwrap_or(widget);
        let mounted_builder = widget.instantiate_mount_scoped_builder();
        let widget = mounted_builder.as_ref().unwrap_or(widget);
        // A retained builder's new descriptor takes over the element's state
        // (Flutter keeps `State` across `didUpdateWidget`).
        if let (
            WidgetKind::LayoutBuilder {
                retained: Some(previous),
                ..
            },
            WidgetKind::LayoutBuilder {
                retained: Some(next),
                ..
            },
        ) = (old.kind(), widget.kind())
        {
            next.adopt(previous);
        }
        // Prevalidation already checked the sibling keys of a descriptor it
        // cached (in either direction mode, since keys do not depend on it),
        // and any later change to the descriptor clears that cache. Checking
        // again would hash every key of a long keyed list twice per rebuild.
        if !widget.validation_cached(true) {
            self.check_widget_child_keys(Some(id), widget, widget.children_refs())?;
        }
        let render = self
            .element_live(id, "retained element must remain live")
            .render;
        #[cfg(feature = "devtools")]
        let property_changes = crate::devtools_props::diff_properties(old.kind(), widget.kind());
        let own = match self.pass_update_on(id, &old, widget) {
            ControlFlow::Break(()) => OwnChange::default(),
            ControlFlow::Continue(lowered) => self.apply_own_change(id, &old, widget, lowered),
        };
        let preserve_layout_build = matches!(
            (old.kind(), widget.kind()),
            (
                WidgetKind::LayoutBuilder { rebuild_when: Some(previous), .. },
                WidgetKind::LayoutBuilder { rebuild_when: Some(next), .. },
            ) if previous == next
        );
        let queue_static_child = self.tracked.batch_static_scope_updates
            && matches!(
                (old.kind(), widget.kind()),
                (
                    WidgetKind::LayoutBuilder {
                        static_child: Some(_),
                        ..
                    },
                    WidgetKind::LayoutBuilder {
                        static_child: Some(_),
                        ..
                    },
                )
            )
            && (self.tracked.pending_static_scope_updates.contains(&id)
                || self
                    .element_live(id, "updated scope remains live")
                    .layout_builder_current());
        if matches!(widget.kind(), WidgetKind::LayoutBuilder { .. }) && !preserve_layout_build {
            // A new descriptor may carry a different builder closure while
            // retaining the same constraints/revision value. Force one
            // materialization so updates cannot leave the old child mounted.
            if let Some(element) = self.elements.get_mut(id.0) {
                element.reset_layout_builder_state();
            }
            if queue_static_child {
                // The new static child is known without constraints. The
                // pre-layout drain will reconcile it in the usual builder
                // context and let the child state whether geometry changed.
                self.tracked.pending_static_scope_updates.insert(id);
                self.mark_render_dirty(render, DirtyFlags::PAINT, false);
            } else {
                // An arbitrary builder still needs its normal layout
                // visit, even when the parent would hit its geometry cache.
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
        }
        self.diagnostics.rebuilds += 1;
        #[cfg(feature = "devtools")]
        {
            let element = self.element_live_mut(id, "retained element must remain live");
            element.dev.builds += 1;
            element.dev.revision += 1;
            element.dev.property_changes = property_changes;
            element.dev.layout_reason = own.layout_reason;
            element.dev.paint_reason = own.paint_reason;
            element.dev.composite_reason = own.composite_reason;
        }
        // Generated children are owned by the dynamic-child protocol, not by
        // ordinary declarative child topology. Preserve the currently mounted
        // set across compatible descriptor updates; the next dynamic
        // materialization validates and commits the replacement set
        // transactionally. This applies uniformly to slivers, advanced
        // scrolling families and LayoutBuilder.
        if matches!(widget.kind().structure().children, WidgetChildren::Dynamic) {
            #[cfg(feature = "devtools")]
            self.devtools_trace_end(trace);
            return Ok(true);
        }
        // Both child lists are copied out of their owners first: the old
        // into a pooled buffer, the new onto the stack when it has at most
        // two children, as almost every update does.
        let mut previous = self.element_id_lists.pop().unwrap_or_default();
        previous.extend_from_slice(
            &self
                .element_live(id, "retained element must remain live")
                .children,
        );
        let single;
        let pair;
        let many: Vec<&Widget>;
        let desired: &[&Widget] = match widget.children_refs() {
            WidgetChildren::None | WidgetChildren::Optional(None) => &[],
            WidgetChildren::Optional(Some(child)) | WidgetChildren::Single(child) => {
                single = [child];
                &single
            }
            WidgetChildren::Pair(first, second) => {
                pair = [first, second];
                &pair
            }
            children => {
                many = children.into_iter().collect();
                &many
            }
        };
        let reconciled = match (old.kind(), widget.kind()) {
            (
                WidgetKind::Table {
                    columns: before,
                    explicit_row_keys: old_keys,
                    row_decoration_slots: old_slots,
                    sparse_grid: None,
                    ..
                },
                WidgetKind::Table {
                    columns: after,
                    explicit_row_keys: new_keys,
                    row_decoration_slots: new_slots,
                    sparse_grid: None,
                    ..
                },
            ) if before != after || old_keys.is_some() || new_keys.is_some() => {
                let (old_decorations, old_cells) =
                    previous.split_at(old_slots.as_ref().map_or(0, |slots| slots.len()));
                let (new_decorations, new_cells) =
                    desired.split_at(new_slots.as_ref().map_or(0, |slots| slots.len()));
                let mut reconciled = self.reconcile_children(
                    id,
                    old_decorations,
                    new_decorations,
                    Departures::Retire,
                    SiblingKeys::Unchecked,
                )?;
                reconciled.extend(self.reconcile_table_rows(
                    id,
                    old_cells,
                    (*before, old_keys.as_deref().map(Vec::as_slice)),
                    new_cells,
                    (*after, new_keys.as_deref().map(Vec::as_slice)),
                )?);
                reconciled
            }
            _ => {
                // A cached descriptor already had exactly these sibling keys
                // checked by prevalidation. Tables with explicit row keys are
                // the exception: validation checks their cells row by row,
                // while this path compares the whole child list.
                let keys = if widget.validation_cached(true)
                    && !matches!(
                        widget.kind(),
                        WidgetKind::Table {
                            explicit_row_keys: Some(_),
                            ..
                        }
                    ) {
                    SiblingKeys::Checked
                } else {
                    SiblingKeys::Unchecked
                };
                self.reconcile_children(id, &previous, desired, Departures::Retain, keys)?
            }
        };
        let missing_table_graft = matches!(
            widget.kind(),
            WidgetKind::Table {
                explicit_row_keys: Some(_),
                ..
            }
        ) && reconciled.as_slice()
            != self
                .element_live(id, "retained table remains live")
                .children
                .as_slice();
        let changed = reconciled != previous || missing_table_graft;
        if changed {
            let element = self.element_live_mut(id, "retained element must remain live");
            assign_child_ids(&mut element.children, &reconciled);
        }
        self.recycle_element_id_list(previous);
        self.recycle_element_id_list(reconciled);
        if changed {
            self.refresh_indexed_visibility(id);
            self.sync_render_children(id);
        } else if let Some((before, after)) = own.indexed_selection {
            self.publish_indexed_selection(id, before, after);
            if !own.layer_structure {
                // Selection changes which retained layer is attached even
                // when every child keeps its identity and position.
                self.sync_render_children(id);
            }
        } else if matches!(
            widget.kind(),
            WidgetKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::Slotted(_),
                ..
            }
        ) {
            // The delegate can change the paint subset or order with exactly
            // the same mounted children.
            self.sync_render_children(id);
        }
        match (old.kind(), widget.kind()) {
            (
                WidgetKind::RawInput { kind: before, .. },
                WidgetKind::RawInput { kind: after, .. },
            ) if old.semantic_properties().callbacks.gesture_policy
                != widget.semantic_properties().callbacks.gesture_policy
                && matches!(
                    before.as_ref(),
                    crate::raw_input::RawInputKind::RawGestureDetector { .. }
                )
                && matches!(
                    after.as_ref(),
                    crate::raw_input::RawInputKind::RawGestureDetector { .. }
                ) =>
            {
                // If the filter temporarily removes the detector's semantic
                // node, reserve its ID. Re-exposing a gesture restores it
                // even if the descriptor also supplied new handlers.
                if widget
                    .semantic_properties()
                    .callbacks
                    .gesture_policy
                    .is_some()
                    && matches!(
                        after.as_ref(),
                        crate::raw_input::RawInputKind::RawGestureDetector {
                            exclude_from_semantics: false,
                            ..
                        }
                    )
                    && let Some(&semantic) = self.semantic_ids.get(&id)
                {
                    self.semantic_parking_candidates.insert(semantic, id);
                }
                // Filter-only changes must not reinitialize a factory that
                // may still be handling a pointer.
                if before != after || self.input.layout_gesture_factories.contains_key(&id) {
                    self.sync_raw_input_state(id);
                }
            }
            (_, WidgetKind::RawInput { .. }) => self.sync_raw_input_state(id),
            _ => {}
        }
        #[cfg(feature = "devtools")]
        self.devtools_trace_end(trace);
        Ok(true)
    }
    /// Takes over a descriptor that changes nothing about the element itself:
    /// a layout wrapper that says what it said before, only around another
    /// child. Most elements of a rebuilt page are, and need nothing of
    /// [`Self::apply_own_change`]. Otherwise continues with the new render
    /// configuration, if it got as far as that.
    fn pass_update_on(
        &mut self,
        id: ElementId,
        old: &Widget,
        widget: &Widget,
    ) -> ControlFlow<(), Option<RenderKind>> {
        let same_scope = match (old.kind(), widget.kind()) {
            (
                WidgetKind::LayoutBuilder {
                    environment: None,
                    environment_boundary: before,
                    revision: old_revision,
                    ..
                },
                WidgetKind::LayoutBuilder {
                    environment: None,
                    environment_boundary: after,
                    revision: new_revision,
                    ..
                },
            ) => before == after && old_revision.is_some() == new_revision.is_some(),
            (
                WidgetKind::Decorated {
                    hit_decoration: before,
                    ..
                },
                WidgetKind::Decorated {
                    hit_decoration: after,
                    ..
                },
            ) => before == after,
            (WidgetKind::LayoutBuilder { .. }, _) => false,
            (_, kind) => is_layout_wrapper(kind),
        };
        if !same_scope
            || std::mem::discriminant(old.kind()) != std::mem::discriminant(widget.kind())
            || widget.semantic_properties().bounds_insets.is_some()
            || widget.is_raw_keyboard_listener() != old.is_raw_keyboard_listener()
            || !old.same_semantic_properties(widget)
        {
            return ControlFlow::Continue(None);
        }
        let element = self.element_live(id, "retained element must remain live");
        // The clip and picture layers of these kinds follow from the same
        // properties as their render objects.
        let render = self.render_live(element.render, "updated render must remain live");
        if element.environment_override.is_some() {
            return ControlFlow::Continue(None);
        }
        let kind = lower_widget(widget, Some(old), &element.render_context);
        if *render.object.kind() != kind {
            return ControlFlow::Continue(Some(kind));
        }
        if let WidgetKind::LayoutBuilder {
            revision: Some(_), ..
        } = widget.kind()
        {
            // The descriptor may bring another revision cell.
            self.tracked.stateful_revisions_stale = true;
        }
        let element = self.element_live_mut(id, "retained element must remain live");
        element.widget = widget.clone();
        element.dirty.remove(DirtyFlags::BUILD);
        ControlFlow::Break(())
    }

    /// Applies what an update changes about the element itself, not about its
    /// children: the scope it provides, its render object and layers, and
    /// what the tree keeps for widgets of its kind.
    fn apply_own_change(
        &mut self,
        id: ElementId,
        old: &Widget,
        widget: &Widget,
        lowered: Option<RenderKind>,
    ) -> OwnChange {
        if let WidgetKind::SelectionListener {
            notifier: old_notifier,
            ..
        } = old.kind()
            && let WidgetKind::SelectionListener {
                notifier: new_notifier,
                ..
            } = widget.kind()
            && old_notifier != new_notifier
        {
            old_notifier.unregister();
            new_notifier.register();
        }
        if let (
            WidgetKind::SelectionArea {
                controller: old, ..
            },
            WidgetKind::SelectionArea {
                controller: new, ..
            },
        ) = (old.kind(), widget.kind())
            && old != new
        {
            self.selectable_text_clear_selection(id);
            old.set_registered_child_count(0);
            old.clear_selection();
        }
        if let (
            WidgetKind::SelectionContainer { delegate: old, .. },
            WidgetKind::SelectionContainer { delegate: new, .. },
        ) = (old.kind(), widget.kind())
            && old.controller() != new.controller()
        {
            self.static_selections.remove(&id);
            self.pending_pointer_selection_edges.remove(&id);
            self.paragraph_word_origins.remove(&id);
            self.selection_keep_alives.remove(&id);
            self.selection_paint_order.remove(&id);
            let old = old.controller();
            old.set_registered_child_count(0);
            old.clear_selection();
        }
        let (old_override, old_boundary, render_context) = {
            let element = self.element_live(id, "retained element must remain live");
            (
                element.environment_override.as_deref().cloned(),
                element.environment_boundary,
                element.render_context.clone(),
            )
        };
        let (new_override, new_boundary) = element_environment(widget, old_override.as_ref());
        bind_scrollable_scope_to_owner(new_override.as_ref(), id);
        let same_types = match (&old_override, &new_override) {
            (Some(old), Some(new)) => new.publishes_like(old),
            (None, None) => true,
            _ => false,
        };
        let implicit_scope_changed =
            old.has_implicit_keep_alive_scope() != widget.has_implicit_keep_alive_scope();
        let environment_topology_changed =
            old_boundary != new_boundary || !same_types || implicit_scope_changed;
        // Asked once: an application may supply the comparison.
        let scope_changes = match (&old_override, &new_override) {
            (Some(old), Some(new)) if !environment_topology_changed => new.changes_from(old),
            _ => super::context::ScopeChanges::default(),
        };
        let environment_value_changed = scope_changes.replaced != 0;
        let environment_notifies = scope_changes.notifies != 0;
        debug_assert_eq!(
            old.type_(),
            widget.type_(),
            "only compatible elements may update"
        );
        let mouse_policy = |widget: &WidgetKind| {
            if let WidgetKind::RawInput { kind, .. } = widget
                && let RawInputKind::MouseRegion { cursor, opaque, .. } = **kind
            {
                Some((cursor, opaque, kind.hit_test_behavior()))
            } else {
                None
            }
        };
        let before_mouse = mouse_policy(old.kind());
        let after_mouse = mouse_policy(widget.kind());
        let control_cursor = |kind: &WidgetKind| match kind {
            WidgetKind::Button(spec) => Some(spec.mouse_cursor),
            WidgetKind::TextField(spec) => Some(spec.effective_mouse_cursor()),
            _ => None,
        };
        let resize_cursor = |kind: &WidgetKind| match kind {
            WidgetKind::RawInput { kind, .. } => match kind.as_ref() {
                RawInputKind::WindowResizeRegion { direction } => Some(*direction),
                _ => None,
            },
            _ => None,
        };
        let decoration_hit_changed = match (old.kind(), widget.kind()) {
            (
                WidgetKind::Decorated {
                    hit_decoration: before,
                    ..
                },
                WidgetKind::Decorated {
                    hit_decoration: after,
                    ..
                },
            ) => before != after,
            _ => false,
        };
        let painter_hit_changed = match (old.kind(), widget.kind()) {
            (
                WidgetKind::CustomPaint {
                    painter: old,
                    foreground_painter: old_foreground,
                    ..
                },
                WidgetKind::CustomPaint {
                    painter: new,
                    foreground_painter: new_foreground,
                    ..
                },
            ) => old != new || old_foreground != new_foreground,
            _ => false,
        };
        let paragraph_pointer_changed = match (old.kind(), widget.kind()) {
            (
                WidgetKind::Text {
                    pointer_spans: before,
                    ..
                },
                WidgetKind::Text {
                    pointer_spans: after,
                    ..
                },
            ) => before != after,
            _ => false,
        };
        if paragraph_pointer_changed {
            self.forget_paragraph_gestures(id);
        }
        let scrollbar_configuration_changed = match (old.kind(), widget.kind()) {
            (
                WidgetKind::RawScrollbar {
                    cursor: old,
                    style: old_style,
                    ..
                },
                WidgetKind::RawScrollbar {
                    cursor: new,
                    style: new_style,
                    ..
                },
            ) => old != new || old_style != new_style,
            _ => false,
        };
        let inherited_selection_cursor = |scope: Option<&super::context::InheritedScopeValue>| {
            scope
                .and_then(|scope| {
                    scope
                        .value
                        .downcast_ref::<crate::environment::DefaultSelectionData>()
                })
                .map(|style| style.mouse_cursor)
        };
        let raw_hit_policy = |kind: &WidgetKind| match kind {
            WidgetKind::RawInput { kind, .. } if kind.is_enabled() => {
                Some(kind.hit_test_behavior())
            }
            _ => None,
        };
        // Flutter's MouseTracker re-hit-tests every device after each frame,
        // so toggling a pointer blocker under a still mouse enters and exits.
        let blocks_pointer = |kind: &WidgetKind| match kind {
            WidgetKind::IgnorePointer { ignoring, .. } => Some(*ignoring),
            WidgetKind::AbsorbPointer { absorbing, .. } => Some(*absorbing),
            _ => None,
        };
        if before_mouse != after_mouse
            || raw_hit_policy(old.kind()) != raw_hit_policy(widget.kind())
            || blocks_pointer(old.kind()) != blocks_pointer(widget.kind())
            || scrollbar_configuration_changed
            || decoration_hit_changed
            || painter_hit_changed
            || paragraph_pointer_changed
            || inherited_selection_cursor(old_override.as_ref())
                != inherited_selection_cursor(new_override.as_ref())
            || control_cursor(old.kind()) != control_cursor(widget.kind())
            || resize_cursor(old.kind()) != resize_cursor(widget.kind())
        {
            // A still pointer also needs a new cursor for config-only updates.
            self.input.hover_hit_revision = self.input.hover_hit_revision.wrapping_add(1);
        }
        let render = self
            .element_live(id, "retained element must remain live")
            .render;
        if before_mouse != after_mouse {
            // RenderMouseRegion requests a repaint for cursor and hit-policy
            // changes, even if layout and painter descriptors are unchanged.
            self.queue_proxy_repaint(render);
        }
        let old_kind = self
            .render_live(render, "updated render must remain live")
            .object
            .shared_kind();
        let (new_kind, insets) = match lowered {
            // Without insets: they would have to be read for each update.
            Some(kind) => (kind, None),
            None => render_configuration(widget, Some(old), &render_context),
        };
        self.check_scroll_notification_source_change(render, &new_kind);
        self.update_semantic_bounds_insets(render, insets);
        carry_replaced_transition(&old_kind, &new_kind);
        self.adopt_viewport_state(&old_kind, &new_kind);
        let mut change = OwnChange::default();
        // The render object takes the new kind over, then shares it.
        let stored_kind;
        let equal_kind;
        let same_configuration = *old_kind == new_kind;
        // A first or last child can change the required compositor
        // attachment without changing the render object's properties.
        let new_kind: &RenderKind = if !same_configuration
            || !self
                .render_live(render, "updated render must remain live")
                .object
                .layers
                .structure_matches(widget.kind())
        {
            let mut layers = self
                .render_live(render, "updated render must remain live")
                .object
                .layers
                .clone();
            change.layer_structure =
                layers.reconcile_structure(&mut self.compositor, widget.kind());
            self.render_live_mut(render, "updated render must remain live")
                .object
                .layers = layers;
            if let (RenderKind::TextField(previous), RenderKind::TextField(next)) =
                (&*old_kind, &new_kind)
                && (previous.obscure_text != next.obscure_text
                    || previous.controller != next.controller
                    || !next.enabled
                    || next.read_only)
                && self
                    .text_field_state_live_mut(render)
                    .retire_password_echo()
            {
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
            let invalidation =
                self.update_render_kind(render, new_kind, "updated render must remain live");
            stored_kind = self
                .render_live(render, "updated render must remain live")
                .object
                .shared_kind();
            let new_kind = &*stored_kind;
            #[cfg(debug_assertions)]
            if change.layer_structure {
                self.register_layer_debug_creator(id, widget);
            }
            if invalidation.contains(Invalidation::HIT_TEST) {
                self.input.hover_hit_revision = self.input.hover_hit_revision.wrapping_add(1);
            }
            self.update_layers_from_kind(render, new_kind);
            #[cfg(debug_assertions)]
            if matches!(new_kind, RenderKind::ImageFilterChain { .. }) {
                self.register_layer_debug_creator(id, widget);
            }
            if let Some(alpha) = super::painting::effective_opacity(new_kind) {
                self.update_render_opacity(render, alpha);
            }
            self.resume_geometry_paint(render, new_kind);
            if matches!(new_kind, RenderKind::FittedBox { .. }) {
                self.sync_fitted_clip(render);
            }
            if invalidation.contains(Invalidation::COMPOSITE) {
                if let RenderKind::Scroll {
                    controller,
                    axis,
                    reverse,
                    ..
                } = new_kind
                {
                    self.sync_single_child_scroll_clip(
                        render,
                        scroll_translation(controller, *axis, *reverse),
                    );
                }
                self.diagnostics.compositor_only_updates += 1;
                #[cfg(feature = "devtools")]
                {
                    change.composite_reason = Some("retained compositor property changed".into());
                }
            } else if invalidation.contains(Invalidation::PAINT)
                && !invalidation.contains(Invalidation::LAYOUT)
            {
                #[cfg(feature = "devtools")]
                {
                    change.paint_reason = Some("paint-only configuration changed".into());
                }
                self.mark_render_dirty(render, DirtyFlags::PAINT, false);
            } else if invalidation.contains(Invalidation::LAYOUT) {
                #[cfg(feature = "devtools")]
                {
                    change.layout_reason = Some("layout-affecting configuration changed".into());
                    change.paint_reason = Some("layout result invalidated paint".into());
                }
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
            new_kind
        } else {
            equal_kind = new_kind;
            &equal_kind
        };
        #[cfg(debug_assertions)]
        if self.debug_paint_clip_shapes && super::debug_clip_shapes::is_debug_clip_proxy(new_kind) {
            // The child or clip mode can change without a normal picture repaint.
            self.invalidate_debug_clip_shape(render);
        }
        let old_snapshot = super::painting::snapshot::configuration(old.kind());
        let new_snapshot = super::painting::snapshot::configuration(widget.kind());
        let snapshot_descriptor_changed = old_snapshot != new_snapshot;
        if snapshot_descriptor_changed {
            self.rebind_snapshot_controller(render, old_snapshot, new_snapshot);
            if new_snapshot.is_none() {
                self.forget_frozen_snapshot(render);
            }
            if super::painting::snapshot::configuration_needs_paint(old_snapshot, new_snapshot) {
                self.mark_render_dirty(render, DirtyFlags::PAINT, false);
            }
        }
        self.sync_custom_painter_repaint(render);
        // Semantic configuration lives on the widget and is inherited by
        // descendants (hidden, merged, ignored or excluded from focus), so a
        // replaced widget re-collects its subtree. A changed sibling-blocking
        // flag decides which of the parent's children are visible at all.
        //
        // A childless widget of the same kind and semantic configuration
        // that owns a retained node has no descendant to inherit anything,
        // and no ancestor merges content it keeps in a node of its own: its
        // node is rewritten in place and the ancestors keep their child
        // lists. Otherwise one changed label in a long list re-collects
        // every sibling. Should the node appear or disappear after all, the
        // pass notices and collects the graph whole.
        //
        // A layout wrapper, or a builder or scope with an equal value, that
        // says the same about itself only leads to a change below it. That change marks its own place, as does a child
        // list that differs, so the other children keep their nodes.
        let same_semantics = old.same_semantic_properties(widget);
        let same_scope = !environment_topology_changed && !environment_notifies;
        if !(same_semantics && same_configuration && same_scope && is_layout_wrapper(widget.kind()))
        {
            let in_place = same_semantics
                && std::mem::discriminant(old.kind()) == std::mem::discriminant(widget.kind())
                && self.semantic_ids.contains_key(&id)
                && self
                    .element_live(id, "updated element must remain live")
                    .children
                    .is_empty();
            self.mark_render_semantics(
                render,
                if in_place {
                    SemanticsDirty::Node
                } else {
                    SemanticsDirty::Subtree
                },
            );
        }
        if old.semantic_properties().block_previous_siblings
            != widget.semantic_properties().block_previous_siblings
            && let Some(parent) = self
                .render_live(render, "updated render must remain live")
                .parent
        {
            self.mark_render_semantics(parent, SemanticsDirty::Subtree);
        }
        self.update_content_sensitivity_registration(old_override.as_ref(), new_override.as_ref());
        {
            let element = self.element_live_mut(id, "retained element must remain live");
            element.widget = widget.clone();
            match (&mut element.environment_override, new_override) {
                (Some(existing), Some(next)) => **existing = next,
                (slot, next) => *slot = next.map(Box::new),
            }
            element.environment_boundary = new_boundary;
            if environment_topology_changed || environment_value_changed {
                element.expire_layout_builder_child();
            }
            element.dirty.remove(DirtyFlags::BUILD);
        }
        self.sync_detector_navigation(id);
        self.note_updated_autofocus(id, old, widget);
        self.retrack(id);
        if snapshot_descriptor_changed {
            self.sync_custom_painter_repaint(render);
        }
        if let WidgetKind::Button(spec) = widget.kind()
            && let Some(interaction) = spec.interaction.as_ref()
            && let Some(button) = self
                .render_live(render, "button render identity must remain live")
                .button_state()
        {
            interaction.update(crate::internal::ActionInteractionState {
                hovered: button.hovered,
                pressed: button.pressed,
                focused: button.focused,
            });
        }
        self.sync_action_listener(id, Some(old));
        self.sync_edit_callbacks(id);
        // Carry hover presence across a focus-behavior swap without
        // replaying an enter event. Changes in computed focus or hover
        // highlight visibility still have to reach the replacement
        // callbacks, for example when the detector becomes disabled.
        if let (
            WidgetKind::Gesture {
                callbacks: old_callbacks,
                ..
            },
            WidgetKind::Gesture {
                callbacks: new_callbacks,
                ..
            },
        ) = (old.kind(), widget.kind())
            && let (Some(previous), Some(next)) = (
                old_callbacks.focus_behavior.as_ref(),
                new_callbacks.focus_behavior.as_ref(),
            )
            && !Rc::ptr_eq(previous, next)
        {
            next.reconcile_highlights_from(previous);
        }
        let visibility_changed = matches!(
            (&*old_kind, new_kind),
            (RenderKind::Visibility { visible: before, .. },
             RenderKind::Visibility { visible: after, .. }) if before != after
        );
        change.indexed_selection = match (&*old_kind, new_kind) {
            (
                RenderKind::IndexedStack { index: before, .. },
                RenderKind::IndexedStack { index: after, .. },
            ) if before != after => Some((*before, *after)),
            _ => None,
        };
        let decoration_order_changed = matches!(
            (&*old_kind, new_kind),
            (RenderKind::Decorated { paint_position: before, .. },
             RenderKind::Decorated { paint_position: after, .. }) if before != after
        );
        if change.layer_structure || visibility_changed || decoration_order_changed {
            self.sync_render_children(id);
        }
        if super::painting::is_repaint_boundary(&old_kind)
            != super::painting::is_repaint_boundary(new_kind)
        {
            // Re-record the enclosing paint region as well as the content
            // moving into or out of an independent composited layer.
            if let Some(parent) = self.render_live(render, "boundary must stay live").parent {
                self.queue_proxy_repaint(parent);
            }
            self.queue_proxy_repaint(render);
        }
        if environment_topology_changed
            || uses_primary_scope(&old_kind) != uses_primary_scope(new_kind)
            || (environment_value_changed && widget.has_implicit_keep_alive_scope())
        {
            self.rebind_inherited_subtree(id, false);
            if implicit_scope_changed && !widget.has_automatic_keep_alive_scope() {
                self.apply_materialized_keep_alive(id, false, SliverKeepAliveSource::Automatic);
            }
        } else if environment_value_changed {
            let (build_context, render_context, scope) = {
                let element = self.element_live(id, "retained element must remain live");
                (
                    element.build_context.clone(),
                    element.render_context.clone(),
                    element
                        .environment_override
                        .as_deref()
                        .cloned()
                        .expect("value change retains a scope"),
                )
            };
            let contexts = super::context::distinct_scopes(&build_context, &render_context);
            if environment_notifies && let Some(previous) = old_override.as_ref() {
                for context in contexts.clone() {
                    super::context::update_scope_aspects(context, previous, &scope);
                }
            }
            for context in contexts {
                for (index, value) in scope.values().enumerate() {
                    if scope_changes.replaced & (1 << index) != 0 {
                        context.replace_erased(
                            value.value_type(),
                            value.value.clone(),
                            scope_changes.notifies & (1 << index) != 0,
                        );
                    }
                }
            }
            self.apply_inherited_invalidations();
        }
        change
    }

    fn set_indexed_branch(&mut self, stack: ElementId, slot: usize, visible: bool) -> bool {
        let Some(child) = self
            .elements
            .get(stack.0)
            .and_then(|element| element.children.get(slot))
            .copied()
        else {
            return false;
        };
        let Some(binding) = self
            .elements
            .get_mut(child.0)
            .and_then(|element| element.auxiliary_state.as_mut())
            .and_then(|aux| aux.indexed_visibility.as_mut())
        else {
            return false;
        };
        debug_assert_eq!(
            binding.stack, stack,
            "branch belongs to its retained parent"
        );
        if binding.visible == visible {
            return false;
        }
        binding.visible = visible;
        let value = Rc::new(VisibilityObservation(visible));
        let kind = TypeId::of::<VisibilityObservation>();
        for context in super::context::distinct_scopes(&binding.build, &binding.render) {
            context.set_erased(kind, value.clone());
        }
        true
    }

    fn refresh_indexed_visibility(&mut self, stack: ElementId) {
        let Some(parent) = self.elements.get(stack.0) else {
            return;
        };
        let WidgetKind::IndexedStack { index, .. } = parent.widget.kind() else {
            return;
        };
        let selection = *index;
        let len = parent.children.len();
        let mut changed = false;
        for slot in 0..len {
            changed |= self.set_indexed_branch(stack, slot, selection == Some(slot));
        }
        if changed {
            self.apply_inherited_invalidations();
        }
    }

    fn publish_indexed_selection(
        &mut self,
        stack: ElementId,
        before: Option<usize>,
        after: Option<usize>,
    ) {
        // With a stable child vector only the outgoing and incoming branch
        // become dirty. Offstage siblings keep their inherited state and cache.
        let removed = before.is_some_and(|slot| self.set_indexed_branch(stack, slot, false));
        let added = after.is_some_and(|slot| self.set_indexed_branch(stack, slot, true));
        if removed || added {
            self.apply_inherited_invalidations();
        }
    }

    pub(super) fn compatible(&mut self, id: ElementId, widget: &Widget) -> bool {
        match self.elements.get(id.0) {
            Some(element) => {
                self.diagnostics.widget_type_comparisons += 1;
                element.widget.has_same_type(widget) && {
                    self.diagnostics.key_comparisons += 1;
                    element.widget.key() == widget.key()
                }
            }
            None => false,
        }
    }
    /// Match keyed explicit rows first, and give unkeyed rows only the
    /// remaining unkeyed rows in their relative order. A removed row does
    /// not donate local cells to an unrelated row.
    fn reconcile_table_rows(
        &mut self,
        parent: ElementId,
        previous: &[ElementId],
        (old_columns, old_keys): (usize, Option<&[Option<incular_core::KeyHandle>]>),
        desired: &[&Widget],
        (new_columns, new_keys): (usize, Option<&[Option<incular_core::KeyHandle>]>),
    ) -> Result<Vec<ElementId>, TreeError> {
        let mut old_rows: Vec<_> = previous.chunks(old_columns.max(1)).map(Some).collect();
        let prior_key = |index| {
            old_keys
                .and_then(|keys| keys.get(index))
                .and_then(Option::as_ref)
        };
        let keyed: HashMap<_, _> = (0..old_rows.len())
            .filter_map(|index| prior_key(index).map(|key| (key, index)))
            .collect();
        let mut unkeyed = (0..old_rows.len()).filter(|&index| prior_key(index).is_none());
        let mut retained = Vec::with_capacity(desired.len());
        let mut moved_globals = HashSet::new();
        for (index, row) in desired.chunks(new_columns.max(1)).enumerate() {
            let matching = match new_keys
                .and_then(|keys| keys.get(index))
                .and_then(Option::as_ref)
            {
                Some(key) => keyed.get(key).copied(),
                None => unkeyed.next(),
            };
            let old = matching
                .and_then(|index| old_rows[index].take())
                .unwrap_or_default();
            let filtered;
            let old =
                if !moved_globals.is_empty() && old.iter().any(|id| moved_globals.contains(id)) {
                    filtered = old
                        .iter()
                        .copied()
                        .filter(|id| !moved_globals.contains(id))
                        .collect::<Vec<_>>();
                    &filtered
                } else {
                    old
                };
            // Departures would occupy a slot and offset later rows.
            let reconciled = self.reconcile_children(
                parent,
                old,
                row,
                Departures::Retire,
                SiblingKeys::Unchecked,
            )?;
            // The cell's arena parent is the table itself, not its virtual
            // row. An earlier row may have already taken a GlobalKey out
            // of this table. Do not retire or reuse its stale old slot.
            for (&id, widget) in reconciled.iter().zip(row) {
                if widget.key().and_then(Key::global_identity).is_some() {
                    moved_globals.insert(id);
                }
            }
            retained.extend(reconciled);
        }
        for row in old_rows.into_iter().flatten() {
            for &stale in row {
                if !moved_globals.contains(&stale) {
                    self.retire_element(stale, parent);
                    self.diagnostics.elements_removed += 1;
                }
            }
        }
        Ok(retained)
    }

    fn reconcile_children(
        &mut self,
        parent: ElementId,
        previous: &[ElementId],
        desired: &[&Widget],
        departures: Departures,
        keys: SiblingKeys,
    ) -> Result<Vec<ElementId>, TreeError> {
        if keys == SiblingKeys::Unchecked {
            self.check_keys_borrowed(Some(parent), None, desired.iter().copied())?;
        }
        self.diagnostics.child_list_scans += 1;
        let mut start = 0;
        let mut old_end = previous.len();
        let mut new_end = desired.len();
        let mut next = self.element_id_lists.pop().unwrap_or_default();
        next.reserve(new_end);
        while start < old_end && start < new_end && self.compatible(previous[start], desired[start])
        {
            let id = previous[start];
            self.update_existing(id, desired[start])?;
            self.revive(id);
            next.push(id);
            start += 1;
            self.diagnostics.reconciliation_fast_paths += 1;
            self.diagnostics.elements_reused += 1;
        }
        while start < old_end
            && start < new_end
            && self.compatible(previous[old_end - 1], desired[new_end - 1])
        {
            old_end -= 1;
            new_end -= 1;
            self.diagnostics.reconciliation_fast_paths += 1;
            self.diagnostics.elements_reused += 1;
        }
        let old_middle = &previous[start..old_end];
        let desired_middle = &desired[start..new_end];
        // Track original positions to detect genuine moves (Task 15 counter).
        let mut keyed: FastHashMap<Key, (ElementId, usize)> = FastHashMap::default();
        let mut unkeyed_ids: Vec<(ElementId, usize)> = Vec::new();
        let any_keys = old_middle.iter().any(|id| {
            self.elements
                .get(id.0)
                .is_some_and(|e| e.widget.key().is_some())
        }) || desired_middle.iter().any(|w| w.key().is_some());
        if any_keys {
            self.diagnostics.key_maps_built += 1;
            keyed.reserve(old_middle.len());
            for (position, id) in old_middle.iter().enumerate() {
                if let Some(key) = self
                    .elements
                    .get(id.0)
                    .and_then(|e| e.widget.key().cloned())
                {
                    keyed.insert(key, (*id, position));
                    self.diagnostics.key_map_entries += 1;
                } else {
                    unkeyed_ids.push((*id, position));
                }
            }
        } else {
            for (position, id) in old_middle.iter().enumerate() {
                unkeyed_ids.push((*id, position));
            }
        }
        let mut unkeyed = unkeyed_ids.into_iter();
        // Indexed by old middle position, which each candidate already carries.
        let mut used = vec![false; old_middle.len()];
        for widget in desired_middle {
            let candidate = if let Some(key) = widget.key() {
                self.diagnostics.key_lookups += 1;
                keyed.get(key).copied()
            } else {
                unkeyed.next()
            };
            self.diagnostics.widget_type_comparisons += 1;
            if let Some((id, old_position)) = candidate.filter(|(id, _)| {
                self.elements
                    .get(id.0)
                    .is_some_and(|e| e.widget.has_same_type(widget))
            }) {
                self.update_existing(id, widget)?;
                used[old_position] = true;
                self.revive(id);
                // A reused child is "moved" when its previous middle position
                // differs from the position it is emitted at now.
                let emitted_index = next.len();
                let expected_index = start + old_position;
                if emitted_index != expected_index {
                    self.diagnostics.elements_moved += 1;
                }
                next.push(id);
                self.diagnostics.elements_reused += 1;
            } else {
                self.diagnostics.elements_created += 1;
                next.push(self.mount_element(Some(parent), (*widget).clone())?);
            }
        }
        let mut kept = FastHashSet::default();
        for (position, id) in old_middle.iter().enumerate() {
            if !used[position] {
                if departures == Departures::Retain && self.defer_exit(*id) {
                    kept.insert(*id);
                } else {
                    self.retire_element(*id, parent);
                    self.diagnostics.elements_removed += 1;
                }
            }
        }
        for (&id, widget) in previous[old_end..].iter().zip(&desired[new_end..]) {
            self.update_existing(id, widget)?;
            self.revive(id);
            next.push(id);
            self.diagnostics.elements_reused += 1;
        }
        if !kept.is_empty() {
            Self::place_departing(previous, &kept, &mut next);
        }
        Ok(next)
    }
    /// Reconciles the indexed child window produced by the retained sliver
    /// protocol. Unlike a box list, each child carries a viewport-scoped
    /// identity and an explicit sliver placement/constraint record.
    pub(super) fn reconcile_sliver_children(
        &mut self,
        id: RenderObjectId,
        config: &SliverViewportConfig,
        layout: &SliverViewportLayout,
    ) -> Result<bool, TreeError> {
        let element_id = self.element_for_render(id).unwrap_or_else(|| {
            self.panic_invariant(
                InvariantCategory::Ownership,
                None,
                Some(id),
                "sliver viewport render must have a live element owner",
            )
        });
        // Last pass's copy, emptied. A viewport nested in a child mounted
        // below finds it taken and makes its own.
        let mut old_ids = std::mem::take(&mut self.spare_sliver_child_ids);
        let mut packed_grids = {
            let element =
                self.element_live_mut(element_id, "sliver viewport element must remain live");
            old_ids.extend_from_slice(element.sliver_child_ids());
            element
                .scrolling_state
                .as_mut()
                .and_then(|state| state.packed_grids.as_mut())
                .map(|grids| std::mem::take(&mut grids.scratch))
                .unwrap_or_default()
        };
        config.delegate.packed_grids(&mut packed_grids);
        let reflow: FastHashMap<_, _> = self
            .element_live(element_id, "grid viewport")
            .scrolling_state
            .as_ref()
            .and_then(|state| state.packed_grids.as_ref())
            .into_iter()
            .flat_map(|grids| grids.last.iter())
            .filter_map(|previous| {
                let scope = previous.path.scope_path();
                packed_grids
                    .binary_search_by_key(&scope, |grid| grid.path.scope_path())
                    .ok()
                    .and_then(|slot| {
                        let current = &packed_grids[slot];
                        (current.identity == previous.identity
                            && (current.columns != previous.columns || !current.moves.is_empty()))
                        .then_some((scope, (previous.columns, current.columns)))
                    })
            })
            .collect();
        let mut scope = {
            let state = self
                .elements
                .get_mut(element_id.0)
                .unwrap()
                .scrolling_state_mut();
            if config.media_axis_padding == crate::scrolling::MediaAxisPadding::Scoped {
                let scope = state.scoped_media_rows.get_or_insert_with(|| {
                    Box::new(SliverScopedMediaRows {
                        axis: config.axis,
                        sweep: false,
                        descriptors: Default::default(),
                    })
                });
                scope.begin(config.axis);
                Some(scope)
            } else {
                state.scoped_media_rows = None;
                None
            }
        };
        let mut placements = None::<Vec<_>>;
        let desired = layout
            .children
            .iter()
            .enumerate()
            .map(|(index, child)| {
                let mut widget = child.widget.clone();
                if let Some(clips) = widget.take_sliver_layers() {
                    placements.get_or_insert_with(|| vec![None; layout.children.len()])[index] =
                        Some(clips);
                }
                if let Some(scope) = scope.as_mut() {
                    widget = scope.scope(child.id, widget);
                }
                DesiredDynamicChild {
                    key: child.id,
                    widget,
                }
            })
            .collect::<Vec<_>>();
        if let Some(scope) = scope {
            scope.finish();
        }
        let identity = |key: &SliverChildId| GeneratedChildIdentity::Sliver(format!("{key:?}"));
        let previous = self
            .element_live(element_id, "grid viewport")
            .scrolling_state
            .as_ref()
            .and_then(|state| state.packed_grids.as_ref());
        for grid in packed_grids
            .iter_mut()
            .filter(|grid| !grid.rebuilds.is_empty())
        {
            if !previous.is_some_and(|previous| {
                previous
                    .last
                    .iter()
                    .any(|old| old.path == grid.path && old.identity == grid.identity)
            }) {
                grid.rebuilds.clear();
            }
        }
        let mut grid_moves = FastHashMap::default();
        for grid in &mut packed_grids {
            let scope = grid.path.scope_path();
            if reflow.contains_key(&scope) {
                grid_moves.extend(grid.moves.drain(..).map(|(old, new)| ((scope, old), new)));
            } else {
                grid.moves.clear();
            }
        }
        let has_grid_rebuilds = packed_grids.iter().any(|grid| !grid.rebuilds.is_empty());
        let reconciled = if !reflow.is_empty() || has_grid_rebuilds {
            let previous = self.grid_tile_reflow.take();
            let result = self.with_global_key_transaction(|tree| {
                tree.reconcile_dynamic_children_inner(
                    element_id,
                    &old_ids,
                    desired,
                    true,
                    identity,
                    |tree, desired| {
                        if has_grid_rebuilds {
                            tree.with_pre_layout_key_claims(|tree| {
                                tree.rebuild_cached_grid_children(
                                    element_id,
                                    &old_ids,
                                    &mut packed_grids,
                                )
                            })?;
                        }
                        if !reflow.is_empty() {
                            tree.park_reflowing_grid_tiles(
                                element_id,
                                &reflow,
                                &grid_moves,
                                &old_ids,
                                desired,
                            );
                        }
                        Ok(())
                    },
                )
            });
            let remaining = std::mem::replace(&mut self.grid_tile_reflow, previous);
            if let Some(remaining) = remaining {
                let leftover = remaining
                    .tiles
                    .into_values()
                    .map(|(_, id, _)| id)
                    .chain(remaining.inside_cell.into_values().map(|(_, id)| id))
                    .chain(remaining.direct.into_values());
                for id in leftover {
                    if self
                        .elements
                        .get(id.0)
                        .is_some_and(|entry| entry.parent.is_none())
                    {
                        self.unmount_element(id);
                    }
                }
            }
            result?
        } else {
            self.reconcile_dynamic_children(element_id, &old_ids, desired, true, identity)?
        };
        // Identity-established measurements: reused elements carry
        // their retained size into unseeded slots; fresh mounts demote
        // transferred guesses, fresh seeds always stand. Reports
        // whether any element moved, suppressing this pass's anchor
        // correction so pixels hold across structural edits.
        let delegate: &dyn crate::scrolling::SliverViewportDelegate = &*config.delegate;
        let mut mapping_changed = false;
        for (position, (child, origin)) in reconciled
            .children
            .iter()
            .copied()
            .zip(reconciled.provenance.iter().copied())
            .enumerate()
        {
            let Some(scoped) = layout.children.get(position).map(|child| child.id) else {
                continue;
            };
            match origin {
                ChildProvenance::Reused { moved } => {
                    mapping_changed |= moved;
                    // Adopt only from laid-out renders: elements mounted
                    // or dirtied by this update have no trustworthy size
                    // yet, so their slots keep seeds or estimates until
                    // the measure pass records truth.
                    let size = self
                        .elements
                        .get(child.0)
                        .and_then(|element| self.renders.get(element.render.0))
                        .filter(|render| !render.dirty.contains(DirtyFlags::LAYOUT))
                        .map(|render| config.axis.main_extent(render.size));
                    if let Some(size) = size {
                        crate::scrolling::adopt_reconciled_measurement(delegate, scoped, size);
                    }
                }
                ChildProvenance::Fresh { replaces_slot } => {
                    // A different child at the same generated slot cannot
                    // preserve the old visual anchor. This is a structural
                    // edit, unlike extending a stable cache window.
                    mapping_changed |= replaces_slot;
                    crate::scrolling::invalidate_transferred_measurement(delegate, scoped);
                }
            }
        }

        for (index, (&element, layout)) in
            reconciled.children.iter().zip(&layout.children).enumerate()
        {
            let render = self
                .element_live(element, "materialized sliver child")
                .render;
            let node = self.render_live_mut(render, "materialized sliver child render");
            let placement = placements.as_ref().and_then(|p| p[index].clone());
            let layer_changed = node.parent_sliver_layers.as_deref() != placement.as_ref();
            let hit_clip_changed = layer_changed
                && node
                    .parent_sliver_layers
                    .iter()
                    .flat_map(|scopes| scopes.iter())
                    .filter_map(|scope| scope.hit_clip())
                    .ne(placement
                        .iter()
                        .flat_map(|scopes| scopes.iter())
                        .filter_map(|scope| scope.hit_clip()));
            let reveals_sliver_paint = if layer_changed {
                let was_hidden = node.sliver_scope_hides_paint();
                match (&mut node.parent_sliver_layers, placement) {
                    (Some(layers), Some(placement)) => **layers = placement,
                    (layers, placement) => *layers = placement.map(Box::new),
                }
                was_hidden && !node.sliver_scope_hides_paint()
            } else {
                false
            };
            let parked = layout.placement.is_hidden();
            let visibility_changed = node.parked != parked;
            let cache_only = layout.placement == crate::scrolling::SliverChildPlacement::CacheOnly;
            let paint_window_changed = node.sliver_cache_only != cache_only;
            node.parked = parked;
            node.sliver_cache_only = cache_only;
            if hit_clip_changed || visibility_changed || paint_window_changed {
                self.input.hover_hit_revision = self.input.hover_hit_revision.wrapping_add(1);
            }
            if layer_changed || visibility_changed {
                self.mark_render_semantics(render, SemanticsDirty::Subtree);
            }
            if reveals_sliver_paint {
                self.resume_parked_paint(render);
            }
        }

        let element = self.element_live_mut(element_id, "sliver viewport element must remain live");
        assign_child_ids(&mut element.children, &reconciled.children);
        let scrolling = element.scrolling_state_mut();
        scrolling.set_sliver_child_ids(reconciled.keys);
        if !packed_grids.is_empty() || scrolling.packed_grids.is_some() {
            let grids = scrolling.packed_grids.get_or_insert_with(Box::default);
            grids.scratch = std::mem::replace(&mut grids.last, packed_grids);
            grids.scratch.clear();
        }
        // Refill the retained buffers so steady-state passes reuse capacity.
        scrolling.sliver_child_semantic_indices.clear();
        scrolling.sliver_overlay_ids.clear();
        for child in &layout.children {
            let child_id = child.id;
            if matches!(
                child.placement,
                crate::scrolling::SliverChildPlacement::Pinned
                    | crate::scrolling::SliverChildPlacement::Floating
            ) {
                scrolling.sliver_overlay_ids.insert(child_id);
            }
            let semantic_index = if child.placement.is_measurement() {
                None
            } else if child
                .widget
                .semantic_properties()
                .sliver_collection_index_excluded
            {
                child.widget.semantic_index()
            } else if config.semantic_indices_skip_separators {
                child
                    .semantic_index
                    .or_else(|| child_id.item_index())
                    .and_then(|slot| (slot % 2 == 0).then_some(slot / 2))
            } else {
                child
                    .semantic_index
                    .or_else(|| child.widget.semantic_index())
                    .or_else(|| child_id.item_index())
            };
            scrolling.sliver_child_semantic_indices.push(semantic_index);
        }
        scrolling.advanced_child_keys.clear();
        scrolling.sliver_delegate_revision = config.delegate.revision();
        scrolling.sliver_scroll_revision = config.controller.revision();
        self.sync_render_children_with_clip_phase(element_id, true);
        old_ids.clear();
        self.spare_sliver_child_ids = old_ids;
        Ok(mapping_changed)
    }

    fn rebuild_cached_grid_children(
        &mut self,
        owner: ElementId,
        old_rows: &[SliverChildId],
        grids: &mut [crate::scrolling::PackedGridReport],
    ) -> Result<(), TreeError> {
        let mut cells = FastHashMap::default();
        let owner = self.element_live(owner, "grid viewport");
        for (&row, &id) in owner.children.iter().zip(old_rows) {
            let path = id.scope_path();
            if !grids
                .binary_search_by_key(&path, |grid| grid.path.scope_path())
                .is_ok_and(|slot| !grids[slot].rebuilds.is_empty())
            {
                continue;
            }
            let row = self.element_live(row, "grid row");
            for &cell in &row.children {
                let widget = &self.element_live(cell, "grid cell").widget;
                if let Some(Key::GridCell(index)) = widget.key() {
                    cells.insert((path, *index), cell);
                }
            }
        }
        for grid in grids {
            for (index, widget) in grid.rebuilds.drain(..) {
                let Some(&cell) = cells.get(&(grid.path.scope_path(), index)) else {
                    continue;
                };
                let mut cell_widget = self
                    .element_live(cell, "rebuilding cached grid cell")
                    .widget
                    .clone();
                let WidgetKind::Constrained { child, .. } = cell_widget.kind_mut() else {
                    continue;
                };
                *child = Some(widget);
                self.update_existing(cell, &cell_widget)?;
                let mut work = self
                    .element_live(cell, "rebuilt grid cell")
                    .children
                    .clone();
                while let Some(id) = work.pop() {
                    let element = self.element_live(id, "cached grid descendant");
                    if matches!(
                        element.widget.kind(),
                        WidgetKind::LayoutBuilder {
                            constraint_dependent: false,
                            ..
                        }
                    ) {
                        let render = element.render;
                        let constraints = self
                            .render_live(render, "cached grid child render")
                            .constraints
                            .unwrap_or_else(|| Constraints::tight(Size::ZERO));
                        self.reconcile_retained_builder_before_layout(render, constraints)?;
                    }
                    work.extend(
                        self.element_live(id, "rebuilt grid descendant")
                            .children
                            .iter()
                            .rev()
                            .copied(),
                    );
                }
            }
        }
        Ok(())
    }

    fn park_reflowing_grid_tiles(
        &mut self,
        owner: ElementId,
        scopes: &FastHashMap<u32, (usize, usize)>,
        grid_moves: &FastHashMap<(u32, usize), usize>,
        old_rows: &[SliverChildId],
        desired: &[DesiredDynamicChild<SliverChildId>],
    ) {
        let mut packed_destinations = FastHashMap::default();
        let mut direct_destinations = FastHashMap::default();
        for (position, new) in desired.iter().enumerate() {
            let scope = new.key.scope_path();
            let Some(&(_, new_columns)) = scopes.get(&scope) else {
                continue;
            };
            if new_columns == 0 {
                if let Some(index) = new.key.item_index() {
                    direct_destinations.insert((scope, index), (position, &new.widget));
                }
            } else {
                for cell in new.widget.children_refs() {
                    if let Some(Key::GridCell(index)) = cell.key() {
                        packed_destinations.insert((scope, *index), (new.key, cell));
                    }
                }
            }
        }
        let mut reflow = GridTileReflow {
            owner,
            tiles: FastHashMap::default(),
            inside_cell: FastHashMap::default(),
            direct: FastHashMap::default(),
            replaced_roots: FastHashSet::default(),
        };
        let move_destinations: FastHashSet<_> = grid_moves
            .iter()
            .map(|(&(scope, _), &to)| (scope, to))
            .collect();
        let mut displaced = Vec::new();
        let parent = self.element_live(owner, "grid viewport");
        for (&outer_id, &row) in parent.children.iter().zip(old_rows) {
            let scope = row.scope_path();
            let Some(&(old_columns, new_columns)) = scopes.get(&scope) else {
                continue;
            };
            if old_columns == 0 || new_columns == 0 {
                reflow.replaced_roots.insert(outer_id);
            }
            let outer = self.element_live(outer_id, "grid viewport child");
            let compatible = |old: &Widget, new: &Widget| old.can_update(new);
            if old_columns == 0 {
                if let Some(index) = row.item_index()
                    && let Some(&(_, cell)) = packed_destinations.get(&(scope, index))
                    && let Some(child) = cell.children_refs().into_iter().next()
                    && compatible(&outer.widget, child)
                {
                    reflow
                        .inside_cell
                        .insert(std::ptr::from_ref(cell.kind()), (cell.clone(), outer_id));
                }
                continue;
            }
            for &tile in &outer.children {
                let cell = self.element_live(tile, "packed grid tile");
                let Some(Key::GridCell(index)) = cell.widget.key() else {
                    continue;
                };
                if new_columns == 0 {
                    let Some(&child) = cell.children.first() else {
                        continue;
                    };
                    let old_widget = &self.element_live(child, "grid cell contents").widget;
                    let destination = grid_moves.get(&(scope, *index)).copied().unwrap_or(*index);
                    if let Some(&(position, widget)) =
                        direct_destinations.get(&(scope, destination))
                        && compatible(old_widget, widget)
                    {
                        reflow.direct.insert(position, child);
                    }
                } else {
                    let movement = grid_moves.get(&(scope, *index)).copied();
                    if movement.is_none() && move_destinations.contains(&(scope, *index)) {
                        // The old occupant cannot claim the incoming tile's
                        // generated slot, even when its row also changes.
                        displaced.push((outer_id, tile));
                        continue;
                    }
                    let destination_index = movement.unwrap_or(*index);
                    if let Some(&(destination, widget)) =
                        packed_destinations.get(&(scope, destination_index))
                        && (destination != row || destination_index != *index)
                    {
                        reflow.tiles.insert(
                            std::ptr::from_ref(widget.kind()),
                            (widget.clone(), tile, outer_id),
                        );
                    } else if move_destinations.contains(&(scope, *index)) {
                        // The generated slot now belongs to another keyed
                        // child. Retire its old occupant before the new
                        // row can reuse that slot instead of the mover.
                        displaced.push((outer_id, tile));
                    }
                }
            }
        }
        if reflow.tiles.is_empty()
            && reflow.inside_cell.is_empty()
            && reflow.direct.is_empty()
            && reflow.replaced_roots.is_empty()
            && displaced.is_empty()
        {
            return;
        }
        let moving = reflow
            .tiles
            .values()
            .map(|(_, id, _)| *id)
            .chain(reflow.inside_cell.values().map(|(_, id)| *id))
            .chain(reflow.direct.values().copied());
        for tile in moving {
            self.detach_element_parent_link(tile);
            self.clear_render_parent(tile);
        }
        for (row, cell) in displaced {
            self.retire_element(cell, row);
            self.element_live_mut(row, "displaced grid cell's row")
                .children
                .retain(|child| *child != cell);
            self.sync_render_children(row);
        }
        self.grid_tile_reflow = Some(Box::new(reflow));
    }

    fn retake_moving_element(
        &mut self,
        parent: ElementId,
        widget: &Widget,
    ) -> Result<Option<ElementId>, TreeError> {
        let descriptor = std::ptr::from_ref(widget.kind());
        if matches!(widget.key(), Some(Key::GridCell(_)))
            && let Some(reflow) = self.grid_tile_reflow.as_ref()
            && self.parent(parent) == Some(reflow.owner)
            && let Some((destination, id, old_row)) = reflow.tiles.get(&descriptor)
            && destination.ptr_eq(widget)
        {
            let id = *id;
            // A packed row is internal layout, not a logical widget detach.
            // Identical inherited scopes can keep their existing subscriptions,
            // including those from explicit children just rebuilt this pass.
            let row = self.element_live(parent, "new packed grid row");
            let shares_environment = self.elements.get(old_row.0).is_some_and(|old| {
                old.build_context
                    .shares_environment_with(&row.build_context)
                    && old
                        .render_context
                        .shares_environment_with(&row.render_context)
            });
            if shares_environment {
                self.adopt_grid_cell_in_same_environment(id, parent, widget)?;
            } else {
                self.adopt_detached_element(id, parent, widget, false)?;
            }
            self.grid_tile_reflow
                .as_mut()
                .unwrap()
                .tiles
                .remove(&descriptor);
            return Ok(Some(id));
        }
        if let Some(reflow) = self.grid_tile_reflow.as_ref()
            && let Some(row) = self.parent(parent)
            && self.parent(row) == Some(reflow.owner)
            && let Some(entry) = self.elements.get(parent.0)
            && matches!(entry.widget.key(), Some(Key::GridCell(_)))
            && let cell = std::ptr::from_ref(entry.widget.kind())
            && let Some((destination, id)) = reflow.inside_cell.get(&cell)
            && destination.ptr_eq(&entry.widget)
            && destination
                .children_refs()
                .into_iter()
                .next()
                .is_some_and(|child| child.ptr_eq(widget))
        {
            let id = *id;
            // The row now owns viewport clipping and visibility. Do not
            // carry the direct tile's stale viewport presentation inward.
            let render = self.element_live(id, "moving grid tile").render;
            let node = self.render_live_mut(render, "moving grid tile render");
            node.parked = false;
            node.sliver_cache_only = false;
            node.parent_sliver_layers = None;
            self.adopt_detached_element(id, parent, widget, false)?;
            self.grid_tile_reflow
                .as_mut()
                .unwrap()
                .inside_cell
                .remove(&cell);
            return Ok(Some(id));
        }
        self.retake_global_element(parent, widget)
    }

    /// Reconciles children materialized by one of the renderer-independent
    /// advanced scrolling algorithms. The algorithm-owned key is kept
    /// separately from the widget key because a lazy child can move in and
    /// out of the cache window without changing its declarative identity.
    pub(super) fn reconcile_advanced_children(
        &mut self,
        element_id: ElementId,
        desired: Vec<(AdvancedChildKey, Widget)>,
    ) -> Result<(), TreeError> {
        self.reconcile_advanced_children_with_parked(element_id, desired, None)
    }

    pub(super) fn reconcile_advanced_children_with_parked(
        &mut self,
        element_id: ElementId,
        desired: Vec<(AdvancedChildKey, Widget)>,
        active_grid: Option<
            &[crate::advanced_scrolling::two_dimensional::TwoDimensionalChildLayout<Widget>],
        >,
    ) -> Result<(), TreeError> {
        let old_keys = {
            let element =
                self.element_live(element_id, "advanced scrolling element must remain live");
            element.advanced_child_keys().to_vec()
        };
        let desired = desired
            .into_iter()
            .map(|(key, widget)| DesiredDynamicChild { key, widget })
            .collect();
        let reconciled =
            self.reconcile_dynamic_children(element_id, &old_keys, desired, true, |key| {
                GeneratedChildIdentity::Advanced(format!("{key:?}"))
            })?;

        if let Some(active_grid) = active_grid {
            let render = self
                .element_live(element_id, "2D viewport cell owner")
                .render;
            let mut explicit = Vec::new();
            for (index, &child) in reconciled.children.iter().enumerate() {
                let entry = self.element_live(child, "mounted 2D cell");
                if entry.widget.explicit_keep_alive_request() {
                    explicit.push(child);
                }
                let child_render = entry.render;
                let node = self.render_live_mut(child_render, "mounted 2D cell render");
                let parked = index >= active_grid.len();
                let cache_only = active_grid
                    .get(index)
                    .is_some_and(|geometry| !geometry.visible);
                if node.parked != parked || node.sliver_cache_only != cache_only {
                    node.parked = parked;
                    node.sliver_cache_only = cache_only;
                    self.input.hover_hit_revision = self.input.hover_hit_revision.wrapping_add(1);
                    self.mark_render_semantics(child_render, SemanticsDirty::Subtree);
                }
            }
            let elements = &self.elements;
            let state = self
                .renders
                .get_mut(render.0)
                .and_then(|node| node.two_dimensional_state_mut())
                .expect("2D viewport owns its cell retention");
            state.retain_mounted_keep_alive(|cell| {
                elements
                    .get(cell.0)
                    .filter(|entry| entry.parent == Some(element_id))
                    .map(|entry| entry.widget.explicit_keep_alive_request())
            });
            for cell in explicit {
                state.update_keep_alive(cell, SliverKeepAliveSource::Explicit, true);
            }
        }
        let element =
            self.element_live_mut(element_id, "advanced scrolling element must remain live");
        assign_child_ids(&mut element.children, &reconciled.children);
        let scrolling = element.scrolling_state_mut();
        scrolling.advanced_child_keys = reconciled.keys;
        scrolling.clear_sliver_child_ids();
        scrolling.sliver_child_semantic_indices.clear();
        scrolling.sliver_overlay_ids.clear();
        self.sync_render_children(element_id);
        Ok(())
    }

    fn reconcile_dynamic_children<K>(
        &mut self,
        owner: ElementId,
        old_keys: &[K],
        desired: Vec<DesiredDynamicChild<K>>,
        account_items: bool,
        identity: impl Fn(&K) -> GeneratedChildIdentity,
    ) -> Result<DynamicChildResult<K>, TreeError>
    where
        K: Clone + Eq + std::hash::Hash,
    {
        self.with_global_key_transaction(|tree| {
            tree.reconcile_dynamic_children_inner(
                owner,
                old_keys,
                desired,
                account_items,
                identity,
                |_, _| Ok(()),
            )
        })
    }

    fn reconcile_dynamic_children_inner<K>(
        &mut self,
        owner: ElementId,
        old_keys: &[K],
        desired: Vec<DesiredDynamicChild<K>>,
        account_items: bool,
        identity: impl Fn(&K) -> GeneratedChildIdentity,
        before_mutation: impl FnOnce(&mut Self, &[DesiredDynamicChild<K>]) -> Result<(), TreeError>,
    ) -> Result<DynamicChildResult<K>, TreeError>
    where
        K: Clone + Eq + std::hash::Hash,
    {
        let mut seen =
            FastHashSet::with_capacity_and_hasher(desired.len(), FastBuildHasher::default());
        // Generated children form one incoming sibling set. A global key in
        // an unchanged child must still conflict with the same key in another
        // child, even when reconciliation skips the first child's subtree.
        let mut static_global_keys = HashMap::new();
        let check_mounted_owners = matches!(
            self.element_live(owner, "dynamic child owner must remain live")
                .widget
                .kind(),
            WidgetKind::LayoutBuilder { .. },
        );
        // Validating a child does not change the owner's environment, so
        // every child sees the direction read here.
        let ambient_direction = self.ambient_text_direction(Some(owner));
        for child in &desired {
            if !seen.insert(child.key.clone()) {
                return Err(TreeError::InvalidGeneratedChild {
                    owner,
                    child: identity(&child.key),
                    source: Box::new(TreeError::InvalidWidgetConfiguration {
                        widget: "dynamic child set",
                        reason: "duplicate generated child key".into(),
                    }),
                });
            }
            self.validate_widget_subtree_under(
                &child.widget,
                Some(owner),
                ambient_direction,
                &mut static_global_keys,
                check_mounted_owners.then_some(owner),
            )
            .map_err(|source| TreeError::InvalidGeneratedChild {
                owner,
                child: identity(&child.key),
                source: Box::new(source),
            })?;
        }

        // Element-keyed working sets come from a pool, one per nesting
        // level: reconciling a child can reconcile its own children. An
        // error return drops its scratch; the pool refills on demand.
        let mut scratch = self.dynamic_child_scratch.pop().unwrap_or_default();
        let DynamicChildScratch {
            old_children,
            old_positions,
            retained,
        } = &mut scratch;
        old_children.extend_from_slice(
            &self
                .element_live(owner, "dynamic child owner must remain live")
                .children,
        );
        debug_assert_eq!(old_keys.len(), old_children.len());
        let existing = old_keys
            .iter()
            .cloned()
            .zip(old_children.iter().copied())
            .collect::<FastHashMap<_, _>>();
        // Sibling widget keys share the static path's uniqueness
        // contract: duplicates fail here, before any mutation, rather
        // than aliasing one element twice or mounting silently.
        self.check_keys_borrowed(Some(owner), None, desired.iter().map(|child| &child.widget))?;
        before_mutation(self, &desired)?;
        // Transaction-local keyed index over retained widget keys. Each
        // old element is filed once and keyed moves pop, so an old
        // element is handed out at most once without rescanning.
        let mut keyed_index: FastHashMap<Key, KeyedElements> = FastHashMap::default();
        for id in old_children.iter().copied() {
            if let Some(key) = self
                .elements
                .get(id.0)
                .filter(|_| {
                    !self.grid_tile_reflow.as_ref().is_some_and(|grid| {
                        grid.owner == owner && grid.replaced_roots.contains(&id)
                    })
                })
                .and_then(|element| element.widget.key().cloned())
            {
                keyed_index.entry(key).or_default().push(id);
            }
        }
        if !keyed_index.is_empty() {
            self.diagnostics.key_maps_built += 1;
            self.diagnostics.key_map_entries +=
                keyed_index.values().map(KeyedElements::len).sum::<usize>() as u64;
        }
        // Old positions for move detection below. One linear pass; every
        // reuse below then classifies in O(1).
        old_positions.extend(
            old_children
                .iter()
                .copied()
                .enumerate()
                .map(|(position, id)| (id, position)),
        );
        let mut next_keys = Vec::with_capacity(desired.len());
        let mut next_children = Vec::with_capacity(desired.len());
        let mut provenance = Vec::with_capacity(desired.len());

        for DesiredDynamicChild { key, widget } in desired {
            let new_position = next_children.len();
            // Positional path: the generated key names one old element,
            // which must be unconsumed since sibling keys are unique.
            // The filter enforces one-element-once structurally,
            // falling through instead of aliasing.
            let old_at_key = existing.get(&key).copied();
            let transferred_tile = self
                .grid_tile_reflow
                .as_ref()
                .filter(|grid| grid.owner == owner)
                .and_then(|grid| grid.direct.get(&new_position).copied());
            let (child, origin) = if let Some(tile) = transferred_tile {
                self.adopt_detached_element(tile, owner, &widget, false)
                    .map_err(|source| TreeError::InvalidGeneratedChild {
                        owner,
                        child: identity(&key),
                        source: Box::new(source),
                    })?;
                self.grid_tile_reflow
                    .as_mut()
                    .unwrap()
                    .direct
                    .remove(&new_position);
                self.element_live_mut(owner, "adopted grid tile owner")
                    .children
                    .push(tile);
                (tile, ChildProvenance::Reused { moved: true })
            } else if let Some(candidate) = old_at_key
                .filter(|candidate| !retained.contains(candidate))
                .filter(|candidate| {
                    !self.grid_tile_reflow.as_ref().is_some_and(|grid| {
                        grid.owner == owner && grid.replaced_roots.contains(candidate)
                    })
                })
                .filter(|candidate| self.compatible(*candidate, &widget))
            {
                self.update_existing(candidate, &widget).map_err(|source| {
                    TreeError::InvalidGeneratedChild {
                        owner,
                        child: identity(&key),
                        source: Box::new(source),
                    }
                })?;
                let moved = old_positions
                    .get(&candidate)
                    .is_some_and(|old| *old != new_position);
                (candidate, ChildProvenance::Reused { moved })
            } else if let Some(element) = self.take_keyed_move(&mut keyed_index, &widget) {
                // Same declarative identity at a new algorithm index: a
                // reorder moves the element instead of rebuilding it.
                self.update_existing(element, &widget).map_err(|source| {
                    TreeError::InvalidGeneratedChild {
                        owner,
                        child: identity(&key),
                        source: Box::new(source),
                    }
                })?;
                let moved = old_positions
                    .get(&element)
                    .is_some_and(|old| *old != new_position);
                (element, ChildProvenance::Reused { moved })
            } else {
                if account_items {
                    self.diagnostics.items_built += 1;
                }
                let child = self
                    .mount_validated(Some(owner), widget)
                    .map_err(|source| TreeError::InvalidGeneratedChild {
                        owner,
                        child: identity(&key),
                        source: Box::new(source),
                    })?;
                if account_items {
                    self.diagnostics.items_mounted += 1;
                }
                (
                    child,
                    ChildProvenance::Fresh {
                        replaces_slot: old_at_key.is_some(),
                    },
                )
            };
            retained.insert(child);
            next_keys.push(key);
            next_children.push(child);
            provenance.push(origin);
        }

        for &child in old_children.iter() {
            if !retained.contains(&child) {
                self.retire_element(child, owner);
                if account_items {
                    self.diagnostics.items_unmounted += 1;
                }
            } else if account_items {
                self.diagnostics.items_reused += 1;
            }
        }
        scratch.clear();
        self.dynamic_child_scratch.push(scratch);

        Ok(DynamicChildResult {
            keys: next_keys,
            children: next_children,
            provenance,
        })
    }

    /// Pops an unconsumed old element for a keyed desired widget from
    /// the transaction-local index. Popping consumes structurally, so
    /// an element is never handed out twice; each popped candidate is
    /// vetted through [`compatible`](Self::compatible), keeping lookup
    /// work proportional to consumed elements. Same-key candidates of
    /// another type pop-and-discard — sibling keys are unique, so a
    /// discarded element unmounts below.
    fn take_keyed_move(
        &mut self,
        index: &mut FastHashMap<Key, KeyedElements>,
        widget: &Widget,
    ) -> Option<ElementId> {
        let key = widget.key()?;
        self.diagnostics.key_lookups += 1;
        let bucket = index.get_mut(key)?;
        while let Some(candidate) = bucket.pop() {
            if self.compatible(candidate, widget) {
                return Some(candidate);
            }
        }
        None
    }

    pub(super) fn materialize_layout_builder(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        with_recursive_tree_stack(|| self.materialize_layout_builder_inner(id, constraints, false))
    }

    /// Reconcile a built constraint-independent widget before layout. Let
    /// the replacement child determine whether its geometry became dirty.
    pub(super) fn reconcile_retained_builder_before_layout(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        with_recursive_tree_stack(|| self.materialize_layout_builder_inner(id, constraints, true))
    }

    /// Invalidates the retained measurement enclosing a rebuilt builder
    /// child after its content changed. Walks up past the rebuilt element
    /// itself to the nearest enclosing sliver viewport and notifies exactly
    /// the sliver that owns the rebuilt descendant by viewport-scoped child
    /// identity — sibling slivers are untouched. Controller-driven content
    /// changes (text-field content revisions observed in the layout
    /// preamble) enter through this same channel rather than a second walk.
    ///
    /// A shrink-wrapping viewport sizes from its content, so a content
    /// change below one may resize the viewport itself: after notifying the
    /// inner sliver, the walk continues outward to enclosing measurement
    /// owners. Fixed-size viewports (and plain scroll views) report stable
    /// sizes, so propagation stops at their boundary — inner offset changes,
    /// fixed-size viewport activity, and paint-only updates never reach this
    /// walk in the first place.
    ///
    /// Only genuine content changes call this: stateful-builder revision
    /// changes, descriptor replacements, inherited invalidations, and
    /// controller content revisions. Constraints-driven rematerializations
    /// from scrolling, stretch presentation, or measurement passes never call
    /// it (they carry no content signal), so invalidation cannot recurse or
    /// loop: demotion is idempotent, learning passes perform layout only,
    /// and every demotion converges within the viewport's bounded re-layout
    /// passes.
    pub(super) fn invalidate_enclosing_sliver_measurement(&mut self, id: ElementId) {
        let mut child_below = id;
        let mut current = self.elements.get(id.0).and_then(|element| element.parent);
        while let Some(ancestor) = current {
            let Some(element) = self.elements.get(ancestor.0) else {
                return;
            };
            let render = element.render;
            let parent = element.parent;
            if matches!(element.widget.kind(), WidgetKind::SliverViewport { .. }) {
                let Some(position) = element
                    .children
                    .iter()
                    .position(|child| *child == child_below)
                else {
                    return;
                };
                let Some(scoped) = element.sliver_child_ids().get(position).copied() else {
                    return;
                };
                let mut shrink_wrapping = false;
                if let Some(render) = self.renders.get(render.0)
                    && let RenderKind::SliverViewport { config } = render.object.kind()
                {
                    config.delegate.invalidate_sliver_child(scoped);
                    shrink_wrapping = config.shrink_wrap;
                }
                if !shrink_wrapping {
                    return;
                }
                child_below = ancestor;
                current = parent;
                continue;
            }
            child_below = ancestor;
            current = parent;
        }
    }

    fn materialize_layout_builder_inner(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
        before_layout: bool,
    ) -> Result<(), TreeError> {
        let element_id = self.element_for_render(id).unwrap_or_else(|| {
            self.panic_invariant(
                InvariantCategory::Ownership,
                None,
                Some(id),
                "layout-builder render must have a live element owner",
            )
        });
        let _build_guard = self.guard_element(FramePhase::Build, element_id);
        let (
            builder,
            build_context,
            revision_value,
            previous_revision,
            flush_dependencies,
            failure,
            sensitivity,
            sensitivity_ready,
            preview_constraint_callback,
            layout_gesture_replacement_allowed,
            constraint_dependent,
        ) = {
            let element = self.element_live(element_id, "layout-builder element must remain live");
            let WidgetKind::LayoutBuilder {
                builder,
                revision,
                constraint_dependent,
                retained,
                ..
            } = element.widget.kind()
            else {
                return Ok(());
            };
            let revision_value = revision.as_ref().map_or(0, |revision| revision.get());
            let previous_revision = element.layout_builder_revision();
            // A new descriptor or a changed inherited dependency makes the
            // child stale. Checked before copying anything out, since most
            // relayouts of a builder end here.
            let constraints_current = if *constraint_dependent {
                element.layout_builder_built_for(constraints)
            } else {
                element.layout_builder_current()
            };
            if constraints_current
                && previous_revision == revision_value
                && element.children.len() == 1
            {
                return Ok(());
            }
            let sensitivity = element
                .widget
                .environment_value::<incular_config::ContentSensitivity>()
                .copied();
            (
                builder.clone(),
                element.build_context.clone(),
                revision_value,
                previous_revision,
                retained
                    .as_ref()
                    .is_some_and(|slot| slot.flush_dependencies_after_build()),
                element
                    .auxiliary_state
                    .as_ref()
                    .and_then(|state| state.preview_layout_failure.as_deref().cloned()),
                sensitivity,
                sensitivity.is_none_or(|desired| self.sensitive_child_ready(element, desired)),
                self.preview_layout_active && *constraint_dependent,
                !before_layout && *constraint_dependent,
                *constraint_dependent,
            )
        };
        if !before_layout
            && revision_value != previous_revision
            && !self.is_accessory_layout_boundary(id)
        {
            // A revision-driven rebuild carries new content (not new
            // constraints): invalidate the enclosing sliver measurement so it
            // revalidates unbounded. Constraints-driven rebuilds from
            // scrolling, stretch presentation, or measurement passes take the
            // early return above or skip this branch, which is what keeps
            // invalidation from ever looping.
            self.invalidate_enclosing_sliver_measurement(element_id);
        }
        self.run_dependency_effect(element_id);
        // A retained builder can run during layout without receiving a new
        // descriptor. Trace its actual callback, not its dirty request, the
        // dependency effect, or a cached or deferred placeholder.
        #[cfg(feature = "devtools")]
        let build_trace = if sensitivity_ready && failure.is_none() {
            self.devtools_trace_begin_element(element_id, TracePhase::Build)
        } else {
            None
        };
        let build_span = (sensitivity_ready && failure.is_none())
            .then(|| self.debug_build_span(element_id))
            .flatten();
        let pending_gesture_replacement = RefCell::new(None);
        let child = build_context.build(|context| {
            if !sensitivity_ready {
                return Ok(crate::SizedBox::shrink().into());
            }
            if let Some(failure) = failure {
                return Ok(failure.widget());
            }
            #[cfg(debug_assertions)]
            let _active_target = self.build_invalidation.enter(element_id);
            #[cfg(debug_assertions)]
            let _building = super::context::BuildingElement::enter_builder(context, element_id);
            #[cfg(not(debug_assertions))]
            let _building = super::context::BuildingElement::enter(context, element_id);
            let context = BuildContext::for_layout_builder(context, self, element_id);
            let context = if layout_gesture_replacement_allowed {
                context.with_raw_gesture_replacement(&pending_gesture_replacement)
            } else {
                context
            };
            // Flutter builds ordinary Builder children before layout. Even
            // when Incular materializes one here, only a constraint-dependent
            // builder should report a preview layout failure.
            if preview_constraint_callback {
                return self.call_preview_layout(|| builder(&context, constraints));
            }
            // Recover only the mounted callback. Framework validation,
            // retained reconciliation and dependency effects stay outside
            // the fallback boundary.
            Ok(crate::ErrorWidget::recover_build(
                || builder(&context, constraints),
                || {
                    pending_gesture_replacement.take();
                    let widget = &self
                        .element_live(element_id, "layout-builder owner remains live")
                        .widget;
                    let name = widget.ancestry_diagnostic_name();
                    #[cfg(debug_assertions)]
                    let source = match widget.kind() {
                        WidgetKind::LayoutBuilder { build_source, .. } => *build_source,
                        _ => None,
                    };
                    #[cfg(not(debug_assertions))]
                    let source = None;
                    (
                        incular_core::ErrorDescription::new(format!("while building {name}")),
                        source,
                    )
                },
            ))
        });
        #[cfg(feature = "devtools")]
        self.devtools_trace_end(build_trace);
        drop(build_span);
        let child = child?;
        let owner = &self
            .element_live(element_id, "layout-builder element must remain live")
            .widget;
        let child = match super::builder_diagnostics::validate_layout_builder_child(owner, &child) {
            Ok(()) => child,
            Err(error) if preview_constraint_callback => {
                return Err(TreeError::LayoutDiagnostics(error));
            }
            Err(error) => {
                use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};

                pending_gesture_replacement.take();
                // A recursive descriptor is invalid user output, not a
                // reconciliation invariant. Never mount that output.
                let message = error.to_string();
                let name = owner.ancestry_diagnostic_name();
                let details = FlutterErrorDetails::from_flutter_error(error)
                    .library("widgets library")
                    .context(ErrorDescription::new(format!("while building {name}")));
                FlutterError::report_error(&details);
                crate::ErrorWidget::from_build_error(&details, &message)
            }
        };
        if let Some(error) = child.environment_value::<super::context::LayoutConfigurationFailure>()
        {
            return Err(error.to_tree_error());
        }
        self.replace_layout_builder_child(element_id, child)?;
        if let Some(replacement) = pending_gesture_replacement.into_inner() {
            self.apply_layout_gesture_replacement(replacement);
        }
        if flush_dependencies {
            self.apply_inherited_invalidations();
        } else {
            self.apply_descendant_build_invalidations(element_id);
        }
        if before_layout
            && self.render_needs_layout(id) == Some(true)
            && !self.is_accessory_layout_boundary(id)
        {
            self.invalidate_enclosing_sliver_measurement(element_id);
        }
        let confirmed = sensitivity.filter(|_| {
            sensitivity_ready
                && matches!(
                    self.content_sensitivity_delivery,
                    crate::environment::ContentSensitivityDelivery::Managed { .. }
                )
        });
        let element = self.element_live_mut(element_id, "layout-builder element must remain live");
        element.set_layout_builder_built(
            LayoutBuilderState {
                constraints,
                revision: revision_value,
            },
            constraint_dependent,
        );
        if confirmed.is_some() {
            element
                .auxiliary_state_mut()
                .last_visible_content_sensitivity = confirmed;
        } else if let Some(auxiliary) = element.auxiliary_state.as_mut() {
            auxiliary.last_visible_content_sensitivity = None;
        }
        Ok(())
    }

    fn run_dependency_effect(&mut self, id: ElementId) {
        use crate::stateful_builder::DependencyEffectCallback;
        let Some(element) = self.elements.get_mut(id.0) else {
            return;
        };
        let effect = element
            .environment_override
            .as_deref()
            .and_then(|scope| scope.value.downcast_ref::<Rc<DependencyEffectCallback>>())
            .cloned();
        let Some(effect) = effect else {
            let previous = element
                .auxiliary_state
                .as_mut()
                .and_then(|auxiliary| auxiliary.dependency_effect.take());
            if let Some(previous) = previous {
                self.inherited_consumers
                    .remove(&previous.context.consumer_id());
                previous.context.clear_dependencies();
            }
            return;
        };
        let build = element.build_context.clone();
        let state = element
            .auxiliary_state_mut()
            .dependency_effect
            .get_or_insert_with(|| {
                let context = build.for_related_consumer();
                self.inherited_consumers.insert(context.consumer_id(), id);
                Box::new(DependencyEffectState {
                    context,
                    pending: true,
                })
            });
        if !std::mem::take(&mut state.pending) {
            return;
        }
        let context = state.context.clone();
        context.build(|inner| {
            let _building = super::context::BuildingElement::enter(inner, id);
            let context = BuildContext::for_dependency_effect(inner, self, id);
            effect(&context);
        });
    }

    /// Makes `child` the only child of a builder: what
    /// [`Self::reconcile_dynamic_children`] does for one generated child,
    /// without its working sets. Every rebuild of a component ends here.
    pub(super) fn replace_layout_builder_child(
        &mut self,
        owner: ElementId,
        child: Widget,
    ) -> Result<(), TreeError> {
        let invalid = |source| TreeError::InvalidGeneratedChild {
            owner,
            child: GeneratedChildIdentity::LayoutBuilder,
            source: Box::new(source),
        };
        self.with_global_key_transaction(|tree| {
            tree.validate_widget_subtree_with_global_keys(
                &child,
                Some(owner),
                &mut HashMap::new(),
                Some(owner),
            )
            .map_err(invalid)?;
            // A build that failed halfway can leave a second child behind.
            let previous = smallvec::SmallVec::<[ElementId; 1]>::from_slice(
                &tree
                    .element_live(owner, "layout-builder element must remain live")
                    .children,
            );
            let retained = previous
                .last()
                .copied()
                .filter(|&id| tree.compatible(id, &child));
            let next = if let Some(id) = retained {
                tree.update_existing(id, &child).map_err(invalid)?;
                id
            } else {
                tree.mount_validated(Some(owner), child).map_err(invalid)?
            };
            for &id in previous.iter().filter(|&&id| id != next) {
                tree.retire_element(id, owner);
            }
            let children = &mut tree
                .element_live_mut(owner, "layout-builder element must remain live")
                .children;
            if previous.as_slice() != [next] || children.as_slice() != [next] {
                *children = ChildIds::from_slice(&[next]);
                tree.sync_render_children(owner);
            }
            Ok(())
        })
    }

    /// Returns whether the current retained sliver children still cover the
    /// viewport's requested cache window. A small scroll can therefore stay a
    /// compositor-only transform; layout is needed only when a cache boundary
    /// is crossed or the delegate itself changed.
    pub(super) fn sliver_cache_window_is_covered(
        &self,
        render_id: RenderObjectId,
        element: &Element,
        config: &SliverViewportConfig,
    ) -> bool {
        let Some(render) = self.renders.get(render_id.0) else {
            return false;
        };
        let viewport = config.axis.main_extent(render.size).max(0.);
        let cache = config.cache_extent.resolve(viewport);
        let content_end = (config.controller.max_offset() + viewport).max(0.);
        let physical = config.controller.offset().clamp(0., content_end);
        if !physical.is_finite()
            || !viewport.is_finite()
            || !cache.is_finite()
            || !content_end.is_finite()
        {
            return false;
        }
        let retained_origin = config.retained_scroll_origin.get();
        let physical = physical - retained_origin;
        let wanted_start = (physical - cache).max(-retained_origin);
        let wanted_end = (physical + viewport + cache)
            .min(content_end - retained_origin)
            .max(wanted_start);
        let mut materialized_start = f32::INFINITY;
        let mut materialized_end = f32::NEG_INFINITY;
        for child in &element.children {
            let Some(child_element) = self.elements.get(child.0) else {
                return false;
            };
            let Some(child_render) = self.renders.get(child_element.render.0) else {
                return false;
            };
            if child_render.parked {
                continue;
            }
            let child_start = match config.axis {
                Axis::Horizontal => child_render.offset.x,
                Axis::Vertical => child_render.offset.y,
            };
            let child_extent = config.axis.main_extent(child_render.size).max(0.);
            // A reversed axis positions children mirrored inside the content;
            // the cache window is in scroll space.
            let child_start = if config.reverse {
                sliver_mirror_origin(config.controller.content_extent())
                    - child_start
                    - child_extent
            } else {
                child_start
            };
            if !child_start.is_finite() || !child_extent.is_finite() {
                return false;
            }
            let child_end = child_start + child_extent;
            if child_render.sliver_cache_only
                && child_extent > 0.
                && child_end > physical
                && child_start < physical + viewport
            {
                // Keeping a child measured does not make it paintable.
                // Re-entering the visible window needs a layout pass to
                // refresh its sliver placement even if the cache covers it.
                return false;
            }
            // Coverage alone overlooks a page that was mounted during a
            // partial transition and has now moved completely out of cache.
            // Keep the compositor-only path while every page still overlaps.
            if child_end <= wanted_start || child_start >= wanted_end {
                if child_extent > 0.
                    && (config.evict_outside_cache || child_element.widget.keep_alive_request())
                {
                    return false;
                }
                if wanted_start < wanted_end {
                    // An off-window retained box (e.g. a footer after an
                    // unresolved sliver) must not make a gap in the cache
                    // look covered just by extending this bounding interval.
                    continue;
                }
            }
            materialized_start = materialized_start.min(child_start);
            materialized_end = materialized_end.max(child_end);
        }
        if !materialized_start.is_finite() || !materialized_end.is_finite() {
            return content_end == 0.;
        }
        const RANGE_EPSILON: f32 = 0.001;
        materialized_start <= wanted_start + RANGE_EPSILON
            && materialized_end + RANGE_EPSILON >= wanted_end
    }

    /// A controller or sliver delegate can change independently of widget
    /// BUILD. Mark the retained viewport dirty only when its sliver protocol
    /// needs a new cache window or its delegate changed.
    pub(super) fn refresh_sliver_ranges(&mut self) {
        let pending = self
            .tracked
            .sliver_viewports
            .iter()
            .filter_map(|id| {
                let element = self.elements.get(id.0)?;
                let raw = element.render.0;
                let RenderKind::SliverViewport { config } = &self.renders.get(raw)?.object.kind()
                else {
                    return None;
                };
                let delegate_changed =
                    element.sliver_delegate_revision() != config.delegate.revision();
                let scroll_changed =
                    element.sliver_scroll_revision() != config.controller.revision();
                // A fitting viewport has no ordinary scroll range, but
                // an allowed overscroll can change its sliver overflow
                // without materializing a new child.
                let may_change_fit_clip = config.clip_behavior != incular_config::Clip::None
                    && config.controller.min_offset() == config.controller.max_offset();
                (delegate_changed
                    || (scroll_changed
                        && (may_change_fit_clip
                            || self.viewport_needs_debug_padding(config)
                            || config.delegate.scroll_layout_dependency()
                                == crate::scrolling::SliverScrollDependency::ScrollOffset
                            || !self.sliver_cache_window_is_covered(
                                RenderObjectId(raw),
                                element,
                                config,
                            ))))
                .then_some((RenderObjectId(raw), scroll_changed))
            })
            .collect::<Vec<_>>();
        for (render, scroll_changed) in pending {
            self.mark_render_dirty(render, DirtyFlags::LAYOUT, true);
            if scroll_changed {
                // A scroll can relayout a cache window and install its
                // translation before the separate compositor pass sees
                // it. Its semantic descendants still need new bounds.
                self.mark_render_semantics(
                    render,
                    SemanticsDirty::Bounds.union(SemanticsDirty::Node),
                );
            }
        }
    }

    /// Re-prepares retained advanced viewports when their controller windows
    /// or draggable sheet size change without a widget rebuild.
    pub(super) fn refresh_advanced_scroll_ranges(&mut self) {
        let pending = self
            .tracked
            .advanced_scrollers
            .iter()
            .filter_map(|id| {
                let element = self.elements.get(id.0)?;
                let render = self.renders.get(element.render.0)?;
                let changed = match render.object.kind() {
                    RenderKind::ListWheelScrollView { config }
                    | RenderKind::ListWheelViewport { config } => {
                        element.wheel_scroll_revision() != config.controller_revision()
                    }
                    RenderKind::DraggableScrollableSheet { .. } => render
                        .draggable_sheet_state()
                        .and_then(|state| state.state.as_ref())
                        .is_some_and(|state| state.take_layout_dirty()),
                    RenderKind::TwoDimensionalScrollView { .. }
                    | RenderKind::TwoDimensionalViewport { .. } => {
                        Self::two_dimensional_scroll_dirty(render)
                    }
                    _ => false,
                };
                changed.then_some(element.render)
            })
            .collect::<Vec<_>>();
        for render in pending {
            self.mark_render_dirty(render, DirtyFlags::LAYOUT, true);
        }
    }

    pub(super) fn two_dimensional_scroll_dirty(render: &RenderNode) -> bool {
        render
            .two_dimensional_state()
            .and_then(|state| state.viewport.as_ref())
            .is_some_and(|viewport| viewport.scroll_window_is_dirty())
    }

    fn check_scroll_notification_source_change(
        &mut self,
        render: RenderObjectId,
        next: &RenderKind,
    ) {
        let previous = self
            .render_live(render, "updated render must remain live")
            .object
            .kind();
        if keyboard_dismiss_sources(previous) != keyboard_dismiss_sources(next)
            || overscroll_notification_source(previous) != overscroll_notification_source(next)
            || grid_overscroll_sources(previous) != grid_overscroll_sources(next)
            || wheel_notification_controller(previous) != wheel_notification_controller(next)
            || two_dimensional_notification_controllers(previous)
                != two_dimensional_notification_controllers(next)
            || (cfg!(debug_assertions)
                && match (previous, next) {
                    (
                        RenderKind::RawScrollbar {
                            notification_snapshot: old,
                            ..
                        },
                        RenderKind::RawScrollbar {
                            notification_snapshot: new,
                            ..
                        },
                    ) => old != new,
                    _ => false,
                })
        {
            self.tracked.notification_subscriptions_dirty = true;
        }
    }

    /// Refreshes notification subscriptions when their inputs changed. A
    /// sliver viewport owns its materialized children, so installing these
    /// subscriptions after materialization lets an ancestor listener observe
    /// both ordinary and newly visible nested viewports without rebuilding the
    /// application widget description.
    pub(super) fn refresh_notification_listeners(&mut self) {
        if !self.tracked.notification_subscriptions_dirty {
            return;
        }
        let mut listeners = self
            .tracked
            .notification_listeners
            .iter()
            .filter_map(|&id| {
                let WidgetKind::NotificationListener {
                    callback: Some(callback),
                    ..
                } = self.elements.get(id.0)?.widget.kind()
                else {
                    return None;
                };
                Some((id, callback.clone(), self.element_depth(id)))
            })
            .collect::<Vec<_>>();

        for &owner in &self.tracked.scroll_views {
            let Some(render) = self.render_id(owner) else {
                continue;
            };
            if self
                .renders
                .get(render.0)
                .and_then(|node| keyboard_dismiss_sources(node.object.kind()))
                .is_none()
            {
                continue;
            }
            let depth = self.element_depth(owner);
            let requests = self
                .input
                .keyboard_dismissals
                .get_or_insert_with(Rc::default)
                .clone();
            let listen: Rc<dyn Fn(ScrollNotification) -> bool> = Rc::new(move |notification| {
                // Neither a pure overscroll nor a wheel, jump or ballistic
                // update supplies the pointer drag's details.
                if notification.kind == incular_scroll::ScrollNotificationType::Update
                    && notification.drag_position.is_some()
                {
                    let mut pending = requests.borrow_mut();
                    if pending.last() != Some(&owner) {
                        pending.push(owner);
                    }
                }
                false
            });
            listeners.push((owner, listen, depth));
        }

        #[cfg(debug_assertions)]
        for &owner in &self.tracked.raw_scrollbars {
            let Some(WidgetKind::RawScrollbar {
                controller,
                notification_snapshot: Some(snapshot),
                ..
            }) = self
                .elements
                .get(owner.0)
                .map(|element| element.widget.kind())
            else {
                continue;
            };
            // A custom predicate already uses a NotificationListener wrapper.
            // The default path watches real depth-zero movement without adding
            // a wrapper or changing how geometry reads the bound position.
            if snapshot.uses_default_predicate() {
                let snapshot = snapshot.clone();
                let controller = controller.clone();
                let check: Rc<dyn Fn(ScrollNotification) -> bool> = Rc::new(move |notification| {
                    snapshot.accept_default(&controller, notification);
                    false
                });
                listeners.push((owner, check, self.element_depth(owner)));
            }
        }

        // Drop old registrations first. This also removes listeners for
        // children that left a lazy cache window.
        // Retain the index until every old subscription is gone. Dropping the
        // last callback can run an application-owned destructor; if it unwinds,
        // the next pass must still find the remaining old registrations.
        for id in self.tracked.notification_subscribers.iter().copied() {
            if let Some(auxiliary) = self
                .elements
                .get_mut(id.0)
                .and_then(|element| element.auxiliary_state.as_mut())
            {
                auxiliary.notification_subscriptions.clear();
            }
        }
        self.tracked.notification_subscribers.clear();

        // Controller dispatch is stop-on-true. Register the deepest wrapper
        // first so an inner listener gets first refusal, matching bubbling up
        // through Flutter's notification tree.
        listeners.compact_sort_by_key(|(_, _, depth)| std::cmp::Reverse(*depth));
        let leading = if listeners.is_empty() {
            FastHashSet::default()
        } else {
            self.elements_leading_to_scroll_sources()
        };
        let mut sources = Vec::new();
        let mut work = Vec::new();
        for (listener, callback, _) in listeners {
            self.collect_scroll_sources(listener, &leading, &mut sources, &mut work);
            let subscriptions = sources
                .drain(..)
                .map(|(controller, depth, viewport)| {
                    let callback = callback.clone();
                    let context = incular_scroll::ScrollNotificationContext::from_viewport(
                        self.tree_id(),
                        viewport.0,
                    );
                    controller.add_listener(move |mut notification| {
                        notification.depth = depth;
                        notification.context = Some(context);
                        callback(notification)
                    })
                })
                .collect::<Vec<_>>();
            if !subscriptions.is_empty()
                && let Some(element) = self.elements.get_mut(listener.0)
            {
                element.auxiliary_state_mut().notification_subscriptions = subscriptions;
                self.tracked.notification_subscribers.insert(listener);
            }
        }
        self.refresh_overscroll_indicators();
        self.tracked.notification_subscriptions_dirty = false;
    }

    /// Keeps each scroll view's overscroll indicator in step with its
    /// behavior. An indicator listens to its own controller only (Flutter's
    /// `defaultScrollNotificationPredicate`: depth zero), and is a separate
    /// registration from the notification listeners rebuilt above.
    fn refresh_overscroll_indicators(&mut self) {
        let scroll_views = self
            .tracked
            .scroll_views
            .iter()
            .copied()
            .collect::<Vec<_>>();
        for id in scroll_views {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let render_id = element.render;
            let Some(render) = self.renders.get(render_id.0) else {
                continue;
            };
            let viewport = render.size;
            let kind = render.object.shared_kind();
            let single = overscroll_notification_source(&kind)
                .filter(|(_, style, _)| *style != OverscrollStyle::None);
            let grid = grid_overscroll_sources(&kind);
            let has_grid = grid.iter().any(Option::is_some);
            let has_source = single.is_some() || has_grid;
            let dispatcher = if has_source {
                crate::NotificationDispatcher::of(&BuildContext::new(&element.build_context))
            } else {
                Default::default()
            };
            let Some(element) = self.elements.get_mut(id.0) else {
                continue;
            };
            let auxiliary = if has_source {
                element.auxiliary_state_mut()
            } else if let Some(auxiliary) = element.auxiliary_state.as_mut() {
                auxiliary
            } else {
                continue;
            };
            let mut paint_changed = refresh_overscroll_registration(
                &mut auxiliary.overscroll_indicator,
                single,
                viewport,
                &dispatcher,
            );
            if has_grid {
                let pair = auxiliary
                    .grid_overscroll_indicators
                    .get_or_insert_with(|| Box::new([None, None]));
                for (slot, source) in pair.iter_mut().zip(grid) {
                    paint_changed |=
                        refresh_overscroll_registration(slot, source, viewport, &dispatcher);
                }
            } else if auxiliary.grid_overscroll_indicators.take().is_some() {
                paint_changed = true;
                if let Some(render) = self.renders.get_mut(render_id.0) {
                    render.object.layers.update_grid_stretch(
                        &mut self.compositor,
                        viewport,
                        [None, None],
                        false,
                    );
                }
            }
            if paint_changed {
                self.mark_render_paint(render_id);
            }
            // A policy inherited by an unchanged grid can add or remove the
            // compositor work without reconciling the widget descriptor.
            if matches!(&*kind, RenderKind::TwoDimensionalScrollView { .. })
                && self.tracked.compositor_nodes.contains(&id) != has_grid
            {
                self.retrack(id);
            }
        }
    }

    pub(super) fn element_depth(&self, mut id: ElementId) -> usize {
        let mut depth = 0;
        while let Some(parent) = self.elements.get(id.0).and_then(|element| element.parent) {
            depth += 1;
            id = parent;
        }
        depth
    }

    /// Claims `controller` for the viewport at `element`, enforcing the
    /// single-live-attachment contract: a second live viewport fails
    /// before overwriting shared geometry. Authority lives in the
    /// controller as one attachment slot; this tree's lease map holds
    /// the handles and resolves the same-tree owner element on the
    /// failure path only. Steady-state layouts hit the fast path below:
    /// one map lookup, no controller traffic, no scans. Cloned handles
    /// compare equal to their source (never new attachments); read-only
    /// coordination never calls here.
    pub(super) fn claim_scroll_viewport(
        &mut self,
        element: ElementId,
        controller: &ScrollController,
        page_position: Option<bool>,
    ) -> Result<(), TreeError> {
        self.claim_scroll_viewport_with_startup(
            element,
            controller,
            page_position,
            false,
            ScrollActivityHandoff::None,
        )
    }

    pub(super) fn claim_scroll_viewport_with_startup(
        &mut self,
        element: ElementId,
        controller: &ScrollController,
        page_position: Option<bool>,
        start_fresh_scroll_position: bool,
        activity_handoff: ScrollActivityHandoff,
    ) -> Result<(), TreeError> {
        // Fast path: this element already drives this controller,
        // including same-controller reuse across updates. The stored
        // lease is the live attachment, so reuse claims nothing and
        // disturbs neither ownership nor activity.
        if let Some(leases) = self.scroll_attachments.get(&element)
            && let [lease] = leases.as_slice()
            && lease.controller() == controller
        {
            lease.set_page_viewport(page_position);
            return Ok(());
        }
        // Claim before replacing this element's previous lease. Failed
        // acquisition must not overwrite either viewport's geometry.
        let owner = MetricOwner::of_tree(self.tree_id);
        let fresh = start_fresh_scroll_position
            && page_position.is_none()
            && !self.scroll_attachments.contains_key(&element);
        let claim = || {
            if fresh {
                controller.try_attach_fresh_scroll_position(owner)
            } else {
                controller.try_attach_position(owner, page_position)
            }
        };
        let attachment = match claim() {
            Ok(attachment) => attachment,
            Err(conflict) => {
                if !self.yield_outgoing_primary(conflict, controller) {
                    return Err(self.attachment_conflict(conflict, element));
                }
                claim().map_err(|conflict| self.attachment_conflict(conflict, element))?
            }
        };
        if let std::collections::hash_map::Entry::Vacant(e) = self.scroll_attachments.entry(element)
        {
            e.insert(vec![attachment]);
            if page_position.is_none() {
                self.bind_scroll_storage(element, controller, true);
                self.register_nested_body_position(element, controller);
                self.bind_draggable_extent_notifications(element, controller);
            }
            self.announce_viewport_attachments(element);
        } else {
            self.install_replacement_viewport_lease(
                element,
                attachment,
                page_position.is_none(),
                activity_handoff,
            );
        }
        Ok(())
    }

    fn yield_outgoing_primary(
        &mut self,
        conflict: AttachmentConflict,
        controller: &ScrollController,
    ) -> bool {
        if conflict.owner_tree() != self.tree_id {
            return false;
        }
        let Some((owner, slot)) = self.scroll_attachments.iter().find_map(|(&owner, leases)| {
            leases
                .iter()
                .position(|lease| {
                    lease.id() == conflict.attachment_id() && lease.controller() == controller
                })
                .map(|slot| (owner, slot))
        }) else {
            return false;
        };
        let Some(element) = self.elements.get(owner.0) else {
            return false;
        };
        let Some(scope) = element
            .render_context
            .read_shared::<crate::environment::PrimaryScrollScope>()
        else {
            return false;
        };
        // Keep the normal ownership rule: only a render now resolved to
        // a private outgoing position can release a transition's primary.
        let Some(outgoing) = scope
            .outgoing
            .as_ref()
            .filter(|outgoing| &outgoing.from == controller)
        else {
            return false;
        };
        let shadow = &outgoing.local;
        let render = self.render_live(element.render, "outgoing viewport render must remain live");
        let (page, two_dimensional) = match render.object.kind() {
            RenderKind::Scroll {
                controller: resolved,
                ..
            } if resolved == shadow => (None, false),
            RenderKind::SliverViewport { config } if &config.controller == shadow => {
                (config.physics.page_geometry_fraction().map(|_| true), false)
            }
            RenderKind::TwoDimensionalScrollView { config }
                if config
                    .scroll_interactions()
                    .get(slot)
                    .is_some_and(|(resolved, ..)| *resolved == shadow) =>
            {
                (None, true)
            }
            _ => return false,
        };
        let Ok(replacement) = shadow.try_attach_position(MetricOwner::of_tree(self.tree_id), page)
        else {
            return false;
        };
        if two_dimensional {
            // The other axis still belongs to the outgoing viewport. Do
            // not replace the complete pair or disturb its scroll state.
            let previous = std::mem::replace(
                &mut self
                    .scroll_attachments
                    .get_mut(&owner)
                    .expect("outgoing lease owner")[slot],
                replacement,
            );
            previous.detach();
            self.announce_viewport_attachments(owner);
        } else {
            self.install_replacement_viewport_lease(
                owner,
                replacement,
                page.is_none(),
                ScrollActivityHandoff::None,
            );
        }
        true
    }

    fn claim_2d_axis(
        &mut self,
        owner: MetricOwner,
        controller: &ScrollController,
    ) -> Result<MetricAttachment, AttachmentConflict> {
        match controller.try_attach(owner) {
            Err(conflict) if self.yield_outgoing_primary(conflict, controller) => {
                controller.try_attach(owner)
            }
            result => result,
        }
    }

    /// Retain all mounted vertical bodies for outer controller commands;
    /// the first live body also seeds header-originated gestures.
    fn register_nested_body_position(&self, element: ElementId, controller: &ScrollController) {
        if !controller.participates_in_nested_scope() {
            return;
        }
        let Some(element) = self.elements.get(element.0) else {
            return;
        };
        let Some(coordinator) = element
            .render_context
            .read_shared::<incular_scroll::NestedScrollViewCoordinator>()
        else {
            return;
        };
        if controller.has_drive_delegate() && coordinator.inner().as_ref() != Some(controller) {
            return;
        }
        let Some(render) = self.renders.get(element.render.0) else {
            return;
        };
        let axis = match render.object.kind() {
            RenderKind::Scroll { axis, .. } => *axis,
            RenderKind::SliverViewport { config } => config.axis,
            _ => return,
        };
        if axis != Axis::Vertical {
            return;
        }
        // A nested vertical scrollable inside one body is not another
        // primary position of the outer view. Horizontal page wrappers do
        // not introduce a competing vertical position.
        let outer = coordinator.outer();
        let mut ancestor = element.parent;
        while let Some(parent) = ancestor.and_then(|id| self.elements.get(id.0)) {
            let Some(render) = self.renders.get(parent.render.0) else {
                return;
            };
            match render.object.kind() {
                RenderKind::Scroll {
                    controller: position,
                    axis: Axis::Vertical,
                    ..
                } => {
                    if outer.as_ref() == Some(position) {
                        coordinator.mount_body_position(controller);
                    }
                    return;
                }
                RenderKind::SliverViewport { config } if config.axis == Axis::Vertical => {
                    if outer.as_ref() == Some(&config.controller) {
                        coordinator.mount_body_position(controller);
                    }
                    return;
                }
                RenderKind::ListWheelScrollView { .. } => return,
                _ => {}
            }
            ancestor = parent.parent;
        }
    }

    /// Attaches a built PageView under an opaque, unmeasured route. A
    /// controller change still transfers authority while the route stays
    /// covered, before callers can send a new page command.
    pub(super) fn claim_covered_page_viewport(
        &mut self,
        element: ElementId,
        controller: &ScrollController,
        fraction: f32,
    ) -> Result<(), TreeError> {
        let previous = self
            .scroll_attachments
            .get(&element)
            .and_then(|leases| leases.first())
            .map(|lease| lease.controller().clone());
        let Some(previous) = previous else {
            return self.claim_scroll_viewport(element, controller, Some(true));
        };
        if previous == *controller {
            return Ok(());
        }
        let replacement = controller
            .try_attach_position(MetricOwner::of_tree(self.tree_id), Some(true))
            .map_err(|conflict| self.attachment_conflict(conflict, element))?;
        replacement.inherit_covered_page(&previous, fraction);
        self.install_replacement_viewport_lease(
            element,
            replacement,
            false,
            ScrollActivityHandoff::None,
        );
        Ok(())
    }

    fn install_replacement_viewport_lease(
        &mut self,
        element: ElementId,
        replacement: MetricAttachment,
        bind_storage: bool,
        activity_handoff: ScrollActivityHandoff,
    ) {
        // Commit new ownership before notifying old listeners. A failed
        // claim never enters this function and leaves the old lease intact.
        let controller = bind_storage.then(|| replacement.controller().clone());
        let previous = self.scroll_attachments.insert(element, vec![replacement]);
        let storage = self.scroll_storage.remove(&element);
        let mut inherited_measurement = false;
        if !matches!(activity_handoff, ScrollActivityHandoff::None)
            && let Some([detached]) = previous.as_deref()
            && let Some([replacement]) = self.scroll_attachments.get(&element).map(Vec::as_slice)
        {
            let new_revision = replacement.controller().revision();
            detached.announce_detach();
            if replacement.controller().revision() == new_revision {
                Self::retarget_scroll_drive(
                    &mut self.input,
                    detached,
                    replacement,
                    matches!(
                        activity_handoff,
                        ScrollActivityHandoff::SingleChildPosition {
                            released_fling: true
                        }
                    ),
                );
                if matches!(
                    activity_handoff,
                    ScrollActivityHandoff::SingleChildPosition { .. }
                ) {
                    Self::retarget_scroll_contact(&mut self.input, detached, replacement);
                    inherited_measurement = replacement.inherit_measured_box_position(detached);
                }
            }
        }
        if let Some(previous) = previous {
            for detached in previous {
                detached.detach();
            }
        }
        drop(storage);
        if let Some(controller) = controller {
            self.bind_scroll_storage(element, &controller, !inherited_measurement);
            self.register_nested_body_position(element, &controller);
            self.bind_draggable_extent_notifications(element, &controller);
        }
        self.announce_viewport_attachments(element);
    }

    fn refresh_reparented_scroll_storage(&mut self, element: ElementId, render: RenderObjectId) {
        let Some(leases) = self.scroll_attachments.get(&element) else {
            return;
        };
        let [lease] = leases.as_slice() else { return };
        let ordinary = match self.renders.get(render.0).map(|node| node.object.kind()) {
            Some(RenderKind::Scroll { .. }) => true,
            Some(RenderKind::SliverViewport { config }) => {
                config.physics.page_geometry_fraction().is_none()
            }
            _ => false,
        };
        if ordinary {
            let controller = lease.controller().clone();
            self.bind_scroll_storage(element, &controller, false);
            self.bind_draggable_extent_notifications(element, &controller);
        }
    }

    fn bind_draggable_extent_notifications(
        &self,
        viewport: ElementId,
        controller: &ScrollController,
    ) {
        // Only the builder's actual attached sheet controller is a source.
        // Do not scan ancestors of ordinary viewports.
        if !controller.has_drive_delegate() {
            return;
        }
        let ancestors =
            || std::iter::successors(self.parent(viewport), |parent| self.parent(*parent));
        let Some(sheet) = ancestors().find_map(|ancestor| {
            let render = self.render_id(ancestor)?;
            let state = self
                .renders
                .get(render.0)?
                .draggable_sheet_state()?
                .state
                .as_ref()?;
            (state.inner_controller() == *controller).then(|| state.clone())
        }) else {
            return;
        };
        let route = std::iter::once(viewport)
            .chain(
                ancestors().filter(|parent| self.scroll_controller_for_element(*parent).is_some()),
            )
            .filter_map(|id| {
                let element = self.elements.get(id.0)?;
                let context = BuildContext::new(&element.build_context);
                Some(crate::NotificationDispatcher::of(&context))
            })
            .collect();
        sheet.bind_notification_route(route);
    }

    pub(super) fn page_storage_identifier(
        &self,
        element: ElementId,
    ) -> Option<crate::PageStorageIdentifier> {
        // Include the mounted widget itself and stop at the nearest bucket,
        // including a PageStorageKey on the scope widget itself.
        let mut keys = Vec::new();
        let mut current = Some(element);
        while let Some(id) = current {
            let entry = self.elements.get(id.0)?;
            if let Some(Key::PageStorage(key)) = entry.widget.key() {
                keys.push(key.clone());
            }
            if entry
                .environment_override
                .as_deref()
                .is_some_and(|scope| scope.value.is::<crate::PageStorageBucket>())
            {
                return (!keys.is_empty()).then(|| crate::PageStorageIdentifier::new(keys));
            }
            current = entry.parent;
        }
        None
    }

    fn bind_scroll_storage(
        &mut self,
        element: ElementId,
        controller: &ScrollController,
        restore_initial: bool,
    ) {
        self.scroll_storage.remove(&element);
        if !controller.keep_scroll_offset() {
            return;
        }
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        let context = entry.build_context.clone();
        let Some(bucket) = context.read::<crate::PageStorageBucket>() else {
            return;
        };
        if entry
            .parent
            .and_then(|parent| self.elements.get(parent.0))
            .and_then(|parent| parent.environment_override.as_deref())
            .is_some_and(|scope| scope.value.is::<crate::scrolling::ExplicitScrollStorage>())
        {
            return;
        }
        let Some(key) = self.page_storage_identifier(element) else {
            return;
        };
        if restore_initial
            && let Some(offset) = bucket
                .read_state(key.clone())
                .and_then(|value| value.as_f64())
        {
            // A saved value replaces initialScrollOffset; a deferred jump
            // leaves the old initial value queued for the next metrics pass.
            controller.configure_initial_scroll_offset(offset as f32);
        }
        let live = controller.clone();
        let subscription = controller.add_listener(move |notification| {
            let settled = match notification.kind {
                incular_scroll::ScrollNotificationType::End => true,
                incular_scroll::ScrollNotificationType::Update => {
                    live.current_activity_id().is_none()
                }
                _ => false,
            };
            // In-place bucket updates change this retained scope's value,
            // without reallocating the context or walking its descendants.
            if settled && let Some(bucket) = context.read::<crate::PageStorageBucket>() {
                bucket.write_state(key.clone(), f64::from(live.offset()));
            }
            false
        });
        self.scroll_storage.insert(element, subscription);
    }

    /// Claims both axis controllers for the two-dimensional viewport at
    /// `element`, treating the entry as a set of owned positions rather
    /// than fixed slots. Each desired axis reuses a stored lease driving
    /// the same controller — wherever it sits — and acquires only when
    /// no stored lease matches. Consequences: an axis swap (`[H, V]` to
    /// `[V, H]`) moves both leases with no detach and no notifications
    /// (the following layout refreshes axis context coherently); a
    /// duplicate assignment (`[X, X]`) fails because the second axis
    /// finds its controller already consumed; a failure anywhere
    /// releases newcomers acquired in this call and leaves the stored
    /// set exactly as it was. Planning touches nothing, so failures
    /// never need restoration.
    pub(super) fn claim_2d_viewport(
        &mut self,
        element: ElementId,
        horizontal: &ScrollController,
        vertical: &ScrollController,
    ) -> Result<(), TreeError> {
        // Fast path: this element already drives this exact pair.
        if let Some(leases) = self.scroll_attachments.get(&element)
            && let [first, second] = leases.as_slice()
            && first.controller() == horizontal
            && second.controller() == vertical
        {
            return Ok(());
        }
        let owner = MetricOwner::of_tree(self.tree_id);
        // Plan against the stored set without mutating it: match each
        // desired axis to an unconsumed stored lease, acquiring only on
        // a miss. Each stored lease moves at most once, so a swap finds
        // both axes and a duplicate finds the second axis consumed.
        // Nothing below mutates the tree, so any failure returns with
        // the stored set exactly as it was.
        let stored_len = self.scroll_attachments.get(&element).map_or(0, Vec::len);
        let mut used = vec![false; stored_len];
        let horizontal_use = self.find_unused_lease(element, &used, horizontal);
        let horizontal_newcomer = match horizontal_use {
            Some(index) => {
                used[index] = true;
                None
            }
            None => match self.claim_2d_axis(owner, horizontal) {
                Ok(attachment) => Some(attachment),
                Err(conflict) => return Err(self.attachment_conflict(conflict, element)),
            },
        };
        // Re-check after the horizontal acquisition: a duplicate desired
        // controller is now owned (by this call's newcomer or the stored
        // set) and correctly refuses.
        let vertical_use = self.find_unused_lease(element, &used, vertical);
        let vertical_newcomer = match vertical_use {
            Some(index) => {
                used[index] = true;
                None
            }
            None => match self.claim_2d_axis(owner, vertical) {
                Ok(attachment) => Some(attachment),
                Err(conflict) => {
                    // Release a horizontal newcomer acquired above (a
                    // planned stored move was never taken).
                    if let Some(acquired) = horizontal_newcomer {
                        let _ = acquired.release();
                    }
                    return Err(self.attachment_conflict(conflict, element));
                }
            },
        };
        // Commit: drain planned leases in descending index order (so
        // positions stay valid), pair them with newcomers in axis order,
        // store the new pair, and detach leftovers outside any borrow.
        let mut stored = self.scroll_attachments.remove(&element).unwrap_or_default();
        let mut moved: [Option<MetricAttachment>; 2] = [None, None];
        let mut drains: Vec<(usize, usize)> = Vec::new();
        if let Some(index) = horizontal_use {
            drains.push((0, index));
        }
        if let Some(index) = vertical_use {
            drains.push((1, index));
        }
        drains.compact_sort_by_key(|drain| std::cmp::Reverse(drain.1));
        for (axis, index) in drains {
            moved[axis] = Some(stored.remove(index));
        }
        let horizontal_lease = moved[0].take().or(horizontal_newcomer);
        let vertical_lease = moved[1].take().or(vertical_newcomer);
        let pair = vec![
            horizontal_lease.expect("horizontal axis resolved"),
            vertical_lease.expect("vertical axis resolved"),
        ];
        self.scroll_attachments.insert(element, pair);
        for stale in stored {
            stale.detach();
        }
        self.announce_viewport_attachments(element);
        Ok(())
    }

    fn announce_viewport_attachments(&self, element: ElementId) {
        if let Some(leases) = self.scroll_attachments.get(&element) {
            for lease in leases {
                lease.announce_attached();
            }
        }
    }

    /// Finds an unconsumed stored lease driving `controller`, if any.
    /// Plan-phase helper for the 2D set reconciliation above.
    fn find_unused_lease(
        &self,
        element: ElementId,
        used: &[bool],
        controller: &ScrollController,
    ) -> Option<usize> {
        self.scroll_attachments.get(&element).and_then(|leases| {
            leases
                .iter()
                .enumerate()
                .find(|(index, lease)| {
                    !used.get(*index).copied().unwrap_or(true) && lease.controller() == controller
                })
                .map(|(index, _)| index)
        })
    }

    /// Publishes one viewport's complete metrics for a layout pass. A
    /// live lease publishes geometry and axis context together through
    /// its attachment; a render without an element has no lease to
    /// publish through, so it attempts the checked unattached write
    /// instead: a free controller publishes exactly as before, while a
    /// controller owned elsewhere keeps its geometry and context — an
    /// unattributed render must never clobber a live owner's record.
    /// The lease is live whenever the caller claimed above: only this
    /// tree releases its handles, and no releasing code runs between
    /// claim and publication.
    pub(super) fn publish_scroll_extents(
        &mut self,
        element: Option<ElementId>,
        controller: &ScrollController,
        update: ViewportMetricsUpdate,
    ) {
        // A Builder or a lazy child may have mounted this viewport inside
        // the current layout. Register its ancestor routes before its first
        // extents are published, rather than losing that metrics event.
        self.refresh_notification_listeners();
        let update = ViewportMetricsUpdate {
            physics: update
                .physics
                .with_device_pixel_ratio(self.environment.scale_factor as f32),
            ..update
        };
        let has_scroll_contacts = !self.input.scroll_brackets.is_empty();
        let changes_axis = has_scroll_contacts
            && update.context.is_some_and(|(axis, _)| {
                controller
                    .viewport_axis_context()
                    .is_some_and(|(old, _)| old != axis)
            });
        let disables_drag = has_scroll_contacts
            && update.physics.scrollability == incular_scroll::Scrollability::Never;
        match element.and_then(|element| {
            self.scroll_attachments
                .get(&element)
                .and_then(|leases| leases.first())
        }) {
            Some(lease) => {
                let attachment = lease.id();
                lease
                    .update_extents(update)
                    .expect("viewport lease claimed above is live");
                let loses_range = has_scroll_contacts && !controller.accepts_viewport_drag();
                if changes_axis || disables_drag || loses_range {
                    // A reoriented drag's samples and velocity belong to the
                    // old axis. A viewport that stops accepting drags disarms
                    // its press-time route, even if it regains extent before
                    // the next pointer sample.
                    let mut retired = Vec::new();
                    let mut activities = Vec::new();
                    let mut retire_links = |links: &mut Vec<NestedDrive>| {
                        links.retain_mut(|link| {
                            if link.attachment != attachment {
                                return true;
                            }
                            activities.extend(link.activity.take());
                            false
                        });
                    };
                    for (&key, bracket) in &mut self.input.scroll_brackets {
                        let owns_route = bracket.attachment == attachment
                            || bracket
                                .parallel_grid
                                .as_ref()
                                .is_some_and(|drive| drive.attachment == attachment);
                        if owns_route {
                            // A combined grid contact spans two positions:
                            // disabling one is not disabling the other.
                            if changes_axis || bracket.parallel_grid.is_none() {
                                retired.push(key);
                            }
                            continue;
                        }
                        // Removing an ancestor route must not end the
                        // same-axis child drag that supplied its remainder.
                        retire_links(&mut bracket.outer);
                        if bracket
                            .cross
                            .as_ref()
                            .is_some_and(|cross| cross.attachment == attachment)
                        {
                            // The pending alternate route belonged to the
                            // old configuration; a later rebuild cannot
                            // make it valid for this contact again.
                            bracket.cross = None;
                        } else if let Some(cross) = &mut bracket.cross {
                            retire_links(&mut cross.outer);
                        }
                    }
                    for activity in activities {
                        activity.finish();
                    }
                    for key in retired {
                        if changes_axis || disables_drag {
                            self.cancel_gesture_stream(key, true);
                        } else {
                            self.retire_scroll_contact_for_extent(key);
                        }
                    }
                }
            }
            None => {
                let bare =
                    ViewportMetricsUpdate::new(update.content, update.viewport, update.physics)
                        .with_open_leading_extent(update.open_leading_extent)
                        .with_open_trailing_extent(update.open_trailing_extent);
                match controller.try_publish_viewport_metrics(bare) {
                    Ok(()) => {}
                    Err(_) => {
                        // Owned by a live viewport elsewhere: drop the
                        // unattributed write rather than overwriting it.
                    }
                }
            }
        }
    }

    /// Reports a failed attach with the owning viewport element when the
    /// owner lives in this tree. Failure path only: routine claims never
    /// scan the lease map.
    fn attachment_conflict(&self, conflict: AttachmentConflict, attempted: ElementId) -> TreeError {
        let owner = (conflict.owner_tree() == self.tree_id).then(|| {
            self.scroll_attachments
                .iter()
                .find_map(|(candidate, leases)| {
                    (leases
                        .iter()
                        .any(|lease| lease.id() == conflict.attachment_id())
                        && self.element_exists(*candidate))
                    .then_some(*candidate)
                })
        });
        TreeError::DuplicateScrollAttachment {
            owner_tree: conflict.owner_tree(),
            owner: owner.flatten(),
            attempted,
        }
    }

    pub(super) fn scroll_controller_for_element(&self, id: ElementId) -> Option<ScrollController> {
        let render = self.elements.get(id.0)?.render;
        match &self.renders.get(render.0)?.object.kind() {
            RenderKind::Scroll { controller, .. } => Some(controller.clone()),
            RenderKind::SliverViewport { config } => Some(config.controller.clone()),
            _ => None,
        }
    }

    /// Every element that can be a scroll source, and all of their ancestors.
    fn elements_leading_to_scroll_sources(&self) -> FastHashSet<ElementId> {
        let mut leading = FastHashSet::default();
        for &source in self
            .tracked
            .scroll_views
            .iter()
            .chain(&self.tracked.advanced_scrollers)
        {
            let mut current = Some(source);
            while let Some(id) = current
                && leading.insert(id)
            {
                current = self.parent(id);
            }
        }
        leading
    }

    /// The scroll positions at and below `listener` in tree order, each with
    /// the number of viewports between them. The walk enters only `leading`
    /// elements: a listener often wraps a whole page, and lazy lists refresh
    /// it for every row they mount.
    fn collect_scroll_sources(
        &self,
        listener: ElementId,
        leading: &FastHashSet<ElementId>,
        out: &mut Vec<(ScrollController, usize, ElementId)>,
        work: &mut Vec<(ElementId, usize)>,
    ) {
        work.clear();
        if leading.contains(&listener) {
            work.push((listener, 0));
        }
        while let Some((current, depth)) = work.pop() {
            let Some(element) = self.elements.get(current.0) else {
                continue;
            };
            let mut add = |controller: &ScrollController| {
                if !out.iter().any(|(existing, _, _)| existing == controller) {
                    out.push((controller.clone(), depth, current));
                }
            };
            let rendered = self
                .renders
                .get(element.render.0)
                .map(|node| node.object.kind());
            let next_depth = if let Some(controllers) =
                rendered.and_then(two_dimensional_notification_controllers)
            {
                for controller in controllers {
                    add(controller);
                }
                depth + 1
            } else if let Some(controller) = self.scroll_controller_for_element(current) {
                add(&controller);
                depth + 1
            } else if let Some(controller) = rendered.and_then(wheel_notification_controller) {
                add(controller);
                depth + 1
            } else {
                depth
            };
            work.extend(
                element
                    .children
                    .iter()
                    .rev()
                    .copied()
                    .filter(|child| leading.contains(child))
                    .map(|child| (child, next_depth)),
            );
        }
    }

    pub(super) fn unmount(&mut self, id: ElementId) -> Result<(), TreeError> {
        if !self.elements.contains(id.0) {
            return Err(TreeError::MissingElement(id));
        }
        self.unmount_element(id);
        if self.root == Some(id) {
            self.root = None;
        }
        self.refresh_selection_states();
        Ok(())
    }
    pub(super) fn unmount_element(&mut self, id: ElementId) {
        enum UnmountWork {
            Enter(ElementId, bool),
            Exit(
                ElementId,
                RenderObjectId,
                Option<incular_platform::autofill::AutofillContextAction>,
            ),
        }

        // Attachments whose viewports go away below: an app-driven
        // activity left open must end with the viewport, not linger as a
        // stuck flag that swallows the next gesture's Start. Only owned
        // leases trigger this — taking the handle here proves this
        // viewport drove the controller, so a render merely carrying one
        // (rejected duplicate, replaced-but-unlaid-out) holds no lease
        // and cannot end another viewport's activity. Taken here, ended
        // and released after the work loop so no listener observes a
        // half-removed tree.
        let mut detached: Vec<MetricAttachment> = Vec::new();
        let outside_parent = self.parent(id);
        let mut outside_group = self.take_parked_autofill_ancestor(id).then_some(true);
        let mut work = vec![UnmountWork::Enter(id, false)];
        while let Some(next) = work.pop() {
            match next {
                UnmountWork::Enter(id, ancestor_group_removed) => {
                    self.raw_input_unmounted(id);
                    if !self.departures.active.is_empty() {
                        self.departures.active.remove(&id);
                    }
                    self.external_drop_target_unmounted(id);
                    remove_rare(&mut self.input.mounted_tap_contacts, &id);
                    remove_rare(&mut self.scroll_storage, &id);
                    remove_rare(&mut self.overlay_portal_leases, &id);
                    if let Some(leases) = remove_rare(&mut self.scroll_attachments, &id) {
                        detached.extend(leases);
                    }
                    let Some(mut element) = self.elements.remove(id.0) else {
                        continue;
                    };
                    #[cfg(debug_assertions)]
                    self.build_invalidation.remove(id);
                    self.feedback_targets.unmount(id);
                    self.update_content_sensitivity_registration(
                        element.environment_override.as_deref(),
                        None,
                    );
                    if let Some(layers) = element
                        .scrolling_state
                        .as_mut()
                        .and_then(|state| state.sliver_layer_scopes.take())
                    {
                        layers.remove_all(&mut self.compositor);
                    }
                    if let WidgetKind::LayoutBuilder {
                        retained: Some(slot),
                        ..
                    } = element.widget.kind()
                    {
                        self.retiring_image_streams
                            .extend(crate::provider_image::take_retiring_image_stream(slot));
                        // User lifecycle callbacks may still hold setters for
                        // other elements mounted on this tree.
                        #[cfg(debug_assertions)]
                        let _state_lock = self.build_invalidation.enter_disposal();
                        slot.change_attachment(false);
                        slot.dispose();
                    }
                    super::editable_overlays::dispose(&element.widget);
                    let group = element.widget.autofill_action();
                    let completion = group.filter(|_| {
                        !ancestor_group_removed
                            && !*outside_group.get_or_insert_with(|| {
                                outside_parent
                                    .and_then(|parent| self.autofill_scope(parent))
                                    .is_some()
                            })
                    });
                    let nested = ancestor_group_removed || group.is_some();
                    self.unregister_autofill_element(id, &element.widget);
                    let previous_semantics_demand = self.painter_semantics_demand_before_change();
                    self.tracked.untrack(id, element.tracked);
                    self.notify_painter_semantics_demand_change(previous_semantics_demand);
                    self.focus_change_bindings.remove(&id);
                    if !self.raw_observer_elements.is_empty() {
                        self.raw_observer_elements.remove(&id);
                    }
                    self.requested_focus_parents.remove(&id);
                    if let Some(nodes) = &mut self.standalone_focus_geometry {
                        nodes.remove(&id);
                    }
                    if let Some(bindings) = &mut self.focus_semantics_bindings {
                        bindings.unbind(id);
                    }
                    if let Some(hosted) = self.hosted_focus_nodes.as_mut()
                        && hosted.remove(&id).is_some()
                    {
                        self.hosted_focus_chain.dirty = true;
                        self.hosted_scope_membership_dirty = true;
                    }
                    self.unregister_global_key(id, &element.widget);
                    let render = element.render;
                    if !self.semantic_bounds_insets.is_empty() {
                        self.semantic_bounds_insets.remove(&render);
                    }
                    self.absorbed_semantics.remove(id);
                    if let Some(semantic) = remove_rare(&mut self.parked_mounted_semantic_ids, &id)
                    {
                        let _ = self.semantics.remove(semantic);
                    }
                    if let Some(semantic) = remove_rare(&mut self.semantic_ids, &id) {
                        self.semantic_parking_candidates.remove(&semantic);
                        self.semantic_reveal_bounds.remove(&id);
                        let _ = self.semantics.remove(semantic);
                        self.semantic_point_order.remove(&Some(semantic));
                    }
                    if let Some(pane) = remove_rare(&mut self.viewport_semantic_panes, &id) {
                        let _ = self.semantics.remove(pane);
                        self.semantic_point_order.remove(&Some(pane));
                    }
                    if let Some(wrappers) = remove_rare(&mut self.table_semantic_wrappers, &id) {
                        for node in wrappers.into_ids() {
                            let _ = self.semantics.remove(node);
                        }
                    }
                    if matches!(
                        element.widget.kind(),
                        WidgetKind::Text {
                            pointer_spans: Some(_),
                            ..
                        }
                    ) {
                        self.forget_paragraph_gestures(id);
                    }
                    if let Some(parts) = remove_rare(&mut self.paragraph_semantic_nodes, &id) {
                        for part in parts {
                            self.paragraph_semantic_targets.remove(&part);
                            let _ = self.semantics.remove(part);
                        }
                    }
                    let build_consumer = element.build_context.consumer_id();
                    DependencyContext::retire_pair(element.build_context, element.render_context);
                    self.inherited_consumers.remove(&build_consumer);
                    if let Some(effect) = element
                        .auxiliary_state
                        .as_ref()
                        .and_then(|auxiliary| auxiliary.dependency_effect.as_ref())
                    {
                        effect.context.clear_dependencies();
                        self.inherited_consumers
                            .remove(&effect.context.consumer_id());
                    }
                    remove_rare(&mut self.selection_keep_alives, &id);
                    if !self.paragraph_word_origins.is_empty() {
                        self.paragraph_word_origins.remove(&id);
                    }
                    if !self.pending_pointer_selection_edges.is_empty() {
                        self.pending_pointer_selection_edges.remove(&id);
                    }
                    match element.widget.kind() {
                        WidgetKind::SelectionListener {
                            notifier, delegate, ..
                        } => {
                            notifier.unregister();
                            self.static_selections.remove(&id);
                            self.selection_paint_order.remove(&id);
                            let controller = delegate.controller();
                            controller.set_registered_child_count(0);
                            controller.clear_selection();
                        }
                        WidgetKind::SelectionArea { controller, .. } => {
                            self.static_selections.remove(&id);
                            self.keyboard_selection_carets.remove(&id);
                            self.selection_paint_order.remove(&id);
                            controller.set_registered_child_count(0);
                            controller.clear_selection();
                        }
                        WidgetKind::SelectionContainer { delegate, .. } => {
                            self.selection_registrations.remove(&id);
                            self.static_selections.remove(&id);
                            self.selection_paint_order.remove(&id);
                            let controller = delegate.controller();
                            controller.set_registered_child_count(0);
                            controller.clear_selection();
                        }
                        WidgetKind::DragTarget { .. } => self.detach_drag_target(id),
                        _ => {}
                    }
                    self.detach_gesture_member(id);
                    let stale_pan_zoom: Vec<_> = self
                        .input
                        .active_pan_zoom
                        .iter()
                        .filter_map(|(key, active)| active.contains_element(id).then_some(*key))
                        .collect();
                    for key in stale_pan_zoom {
                        self.cancel_pointer_pan_zoom(key);
                    }
                    let stale_trackpad_streams = self
                        .input
                        .active_trackpad_gestures
                        .iter()
                        .filter_map(|(key, active)| (active.element == id).then_some(*key))
                        .collect::<Vec<_>>();
                    for key in stale_trackpad_streams {
                        let _ = self.input.gesture_arena.cancel(key);
                        self.input.active_trackpad_gestures.remove(&key);
                    }
                    self.input
                        .pointer_captures
                        .retain(|_, target| *target != id);
                    remove_rare(&mut self.input.scale_gestures, &id);
                    // On the way down, so that only the topmost layer has
                    // to be found and blanked in the published scene.
                    if let Some(node) = self.renders.get_mut(render.0) {
                        node.object.layers.remove(&mut self.compositor);
                        if let Some(wheel) = node.wheel_state() {
                            if let Some(group) = wheel.band_group {
                                self.compositor.remove(group);
                            }
                            for row in &wheel.projected_rows {
                                self.compositor.remove(row.layer);
                            }
                        }
                    }

                    work.push(UnmountWork::Exit(id, render, completion));
                    work.extend(
                        element
                            .children
                            .into_iter()
                            .rev()
                            .map(|child| UnmountWork::Enter(child, nested)),
                    );
                }
                UnmountWork::Exit(id, render_id, autofill) => {
                    if let Some(action) = autofill {
                        self.autofill_context_completions.push(action);
                    }
                    self.detach_custom_painter_repaint(render_id);
                    if !self.snapshot_boundaries.is_empty() {
                        self.snapshot_boundaries.remove(&render_id);
                    }
                    self.forget_frozen_snapshot(render_id);
                    #[cfg(debug_assertions)]
                    self.forget_flex_overflow(render_id);
                    self.forget_explicit_scrollbar(render_id);
                    remove_rare(&mut self.layout_checks, &render_id);
                    remove_rare(self.render_measurements.get_mut(), &render_id);
                    if !self.precise_sliver_placements.is_empty() {
                        self.precise_sliver_placements.remove(&render_id);
                    }
                    if !self.paragraphs_with_omitted_children.is_empty() {
                        self.paragraphs_with_omitted_children.remove(&render_id);
                    }
                    self.renders.remove(render_id.0);
                    // Leases leave with their viewport in Enter above; a
                    // handle stranded here (never in practice) tears
                    // itself down silently on drop.
                    drop(remove_rare(&mut self.scroll_attachments, &id));
                    // An in-flight thumb drag dies with its scrollbar:
                    // close the press-time token like a normal detach so
                    // no flag strands — stale tokens stay silent instead
                    // of ending a newer activity. Unrelated drags (other
                    // scrollbars) are untouched — only the removed
                    // render matches.
                    if self
                        .input
                        .scrollbar_drag
                        .as_ref()
                        .is_some_and(|drag| drag.render == render_id)
                        && let Some(drag) = self.input.scrollbar_drag.take()
                    {
                        drag.activity.finish();
                    }
                    self.unmounted.push(id);
                    self.diagnostics.unmounts += 1;
                }
            }
        }
        // Normal detach: ownership releases before notifying, so a
        // listener reattaching the same controller during End finds it
        // free, and no trailing cleanup may cancel an activity the
        // listener starts. Only live attachments notify — a stale handle
        // can never end another owner's activity.
        for attachment in detached {
            attachment.detach();
        }
    }
    fn check_widget_child_keys(
        &self,
        parent: Option<ElementId>,
        widget: &Widget,
        siblings: WidgetChildren<'_>,
    ) -> Result<(), TreeError> {
        if let WidgetKind::Table {
            columns,
            explicit_row_keys: Some(keys),
            row_decoration_slots,
            children,
            ..
        } = widget.kind()
        {
            let mut seen = HashSet::new();
            for key in keys.iter().flatten() {
                if !seen.insert(key) {
                    return Err(TreeError::InvalidWidgetConfiguration {
                        widget: "Table",
                        reason: format!("duplicate TableRow key {key:?}"),
                    });
                }
            }
            // Local cell keys are siblings only within a row. Global keys
            // still go through the tree-wide validation and graft registry.
            let (decorations, cells) =
                children.split_at(row_decoration_slots.as_ref().map_or(0, |slots| slots.len()));
            self.check_keys_borrowed(parent, Some(widget), decorations.iter())?;
            for row in cells.chunks((*columns).max(1)) {
                self.check_keys_borrowed(parent, Some(widget), row.iter())?;
            }
            Ok(())
        } else {
            self.check_keys_borrowed(parent, Some(widget), siblings)
        }
    }

    pub(super) fn check_keys_borrowed<'a>(
        &self,
        parent: Option<ElementId>,
        descriptor: Option<&Widget>,
        widgets: impl IntoIterator<Item = &'a Widget, IntoIter: Clone>,
    ) -> Result<(), TreeError> {
        let Some(key) = super::global_keys::first_duplicate_widget_key(widgets) else {
            return Ok(());
        };
        Err(TreeError::DuplicateKey {
            key: key.clone(),
            parent,
            parent_description: descriptor
                .or_else(|| parent.and_then(|id| self.elements.get(id.0).map(|node| &node.widget)))
                .map(super::global_keys::sibling_parent_description),
        })
    }

    /// Validates immutable widget topology without allocating retained state.
    /// Generated builders use this before reconciliation so malformed output
    /// cannot leave half-mounted elements or compositor layers behind.
    /// The nearest ancestor `Directionality` value at `parent`, if any. A
    /// parent's stored context already includes the scope it provides itself.
    pub(super) fn ambient_text_direction(
        &self,
        parent: Option<ElementId>,
    ) -> Option<TextDirection> {
        match parent.and_then(|id| self.elements.get(id.0)) {
            Some(element) => element.render_context.read::<TextDirection>(),
            None => self.dependency_root.read::<TextDirection>(),
        }
    }

    pub(super) fn validate_widget_subtree(
        &mut self,
        widget: &Widget,
        parent: Option<ElementId>,
    ) -> Result<(), TreeError> {
        self.validate_widget_subtree_with_global_keys(widget, parent, &mut HashMap::new(), None)
    }

    fn validate_widget_subtree_with_global_keys(
        &mut self,
        widget: &Widget,
        parent: Option<ElementId>,
        global_keys: &mut HashMap<GlobalKey, Option<Widget>>,
        generated_scope: Option<ElementId>,
    ) -> Result<(), TreeError> {
        let ambient_direction = self.ambient_text_direction(parent);
        self.validate_widget_subtree_under(
            widget,
            parent,
            ambient_direction,
            global_keys,
            generated_scope,
        )
    }

    /// [`Self::validate_widget_subtree_with_global_keys`] with the ambient
    /// direction at `parent` already read, so a caller validating many
    /// siblings looks it up once.
    fn validate_widget_subtree_under(
        &mut self,
        widget: &Widget,
        parent: Option<ElementId>,
        ambient_direction: Option<TextDirection>,
        global_keys: &mut HashMap<GlobalKey, Option<Widget>>,
        generated_scope: Option<ElementId>,
    ) -> Result<(), TreeError> {
        // Each entry carries the ambient direction its widget sees. Static
        // scopes (`environment_scope`, `environment_boundary`) are lazily
        // built nodes, but their child is fixed, so validation descends
        // through them: a `TextDirection` scope provides its value, a
        // boundary hides every ambient value and any other scope passes
        // its own through. Other builder output is validated when it
        // mounts.
        // Complete a node only after its children have passed. This lets a
        // reused immutable subtree skip validation while keeping failed
        // descriptions and subtrees containing global keys out of the cache.
        // The latter must be checked against keys in every sibling branch.
        #[derive(Clone, Copy)]
        enum Entry<'w> {
            Visit(&'w Widget, Option<&'w Widget>, Option<TextDirection>),
            Finish(&'w Widget, bool, usize),
        }
        // Depth-first with an inline stack: common shallow subtrees never
        // allocate work storage. Deep trees use overflow rather than recursion.
        const INLINE: usize = 32;
        let mut inline: [Option<Entry<'_>>; INLINE] = [None; INLINE];
        let mut inline_len = 0usize;
        let mut overflow: Vec<Entry<'_>> = Vec::new();
        let mut next = Some(Entry::Visit(widget, None, ambient_direction));
        while let Some(entry) = next.take().or_else(|| {
            overflow.pop().or_else(|| {
                inline_len = inline_len.checked_sub(1)?;
                inline[inline_len].take()
            })
        }) {
            let (current, static_parent, direction) = match entry {
                Entry::Visit(current, static_parent, direction) => {
                    (current, static_parent, direction)
                }
                Entry::Finish(current, has_direction, keys_before) => {
                    if global_keys.len() == keys_before {
                        current.cache_validation(has_direction);
                    }
                    continue;
                }
            };
            self.diagnostics.prevalidation_visits += 1;
            if current.validation_cached(direction.is_some()) {
                continue;
            }
            let keys_before = global_keys.len();
            if let Some(declared) = current.key()
                && let Some(identity) = declared.global_identity()
            {
                let actual_parent = static_parent.or_else(|| {
                    parent.and_then(|id| self.elements.get(id.0).map(|node| &node.widget))
                });
                if let Some(scope) = generated_scope {
                    self.check_generated_global_key_claim(scope, identity, actual_parent)?;
                }
                match global_keys.entry(identity) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        return Err(super::global_keys::static_duplicate_global_key(
                            declared,
                            entry.get().as_ref(),
                            actual_parent,
                        ));
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(actual_parent.cloned());
                    }
                }
            }
            if direction.is_none()
                && let Some(need) = direction_need(current.kind())
                && (need.always || cfg!(debug_assertions))
            {
                return Err(TreeError::MissingDirectionality {
                    widget: need.widget,
                    reason: need.reason,
                });
            }
            if cfg!(debug_assertions)
                && let WidgetKind::IndexedStack {
                    index: Some(index),
                    children,
                    ..
                } = current.kind()
                && !(*index == 0 && children.is_empty())
                && *index >= children.len()
            {
                return Err(TreeError::InvalidWidgetConfiguration {
                    widget: "IndexedStack",
                    reason: format!(
                        "index {index} is outside the range of {} children; pass None to hide all children",
                        children.len()
                    ),
                });
            }
            if let WidgetKind::TextField(field) = current.kind()
                && field.obscure_text
                && field.multiline
            {
                return Err(TreeError::InvalidWidgetConfiguration {
                    widget: "EditableText",
                    reason: "obscured text must be a single line; set max_lines(Some(1))".into(),
                });
            }
            if matches!(
                current.kind(),
                WidgetKind::Table {
                    default_vertical_alignment:
                        incular_layout::TableCellVerticalAlignment::Baseline,
                    text_baseline: None,
                    ..
                }
            ) {
                return Err(TreeError::InvalidWidgetConfiguration {
                    widget: "Table",
                    reason: "baseline alignment requires a text baseline".into(),
                });
            }
            let children = current.children_refs();
            self.check_widget_child_keys(
                parent.filter(|_| static_parent.is_none()),
                current,
                children,
            )?;
            // A leaf has no later validation work to wait for. Complete it
            // here instead of pushing and dispatching a Finish entry; fresh
            // wide trees should not pay a second work-loop visit per leaf.
            if children.is_empty()
                && !matches!(
                    current.kind(),
                    WidgetKind::LayoutBuilder {
                        static_child: Some(_),
                        ..
                    }
                )
            {
                if global_keys.len() == keys_before {
                    current.cache_validation(direction.is_some());
                }
                continue;
            }
            let mut push = |entry| {
                if inline_len < INLINE {
                    inline[inline_len] = Some(entry);
                    inline_len += 1;
                } else {
                    overflow.push(entry);
                }
            };
            push(Entry::Finish(current, direction.is_some(), keys_before));
            if let WidgetKind::LayoutBuilder {
                static_child: Some(child),
                environment,
                environment_boundary,
                ..
            } = current.kind()
            {
                let below = if *environment_boundary {
                    None
                } else {
                    match environment {
                        Some(scope)
                            if scope.value_type() == std::any::TypeId::of::<TextDirection>() =>
                        {
                            scope.value.downcast_ref::<TextDirection>().copied()
                        }
                        _ => direction,
                    }
                };
                push(Entry::Visit(child, Some(current), below));
                continue;
            }
            // Descendants do not have retained IDs yet. Keep the actual
            // incoming parent descriptor, and pop children in declaration
            // order so diagnostics list the first claimant first.
            for child in children.into_iter().rev() {
                push(Entry::Visit(child, Some(current), direction));
            }
        }
        Ok(())
    }
    pub(super) fn sync_render_children(&mut self, id: ElementId) {
        self.sync_render_children_with_clip_phase(id, false);
    }

    fn sync_render_children_with_clip_phase(&mut self, id: ElementId, measuring_sliver: bool) {
        let (mut render_children, mut previous_children) =
            std::mem::take(&mut self.child_list_scratch);
        let element = self.element_live(id, "mounted element must remain live");
        let render = element.render;
        render_children.clear();
        render_children.extend(
            element
                .children
                .iter()
                .filter_map(|child| self.render_id(*child)),
        );
        // Sliver viewports paint whole slivers in their `SliverPaintOrder`
        // (Flutter `RenderViewport.childrenInPaintOrder`). Indexed like
        // `render_children`.
        let paint_slots = match self.renders.get(render.0).map(|node| node.object.kind()) {
            Some(RenderKind::SliverViewport { config }) => element
                .sliver_paint_slots(config.paint_order)
                .map(<[usize]>::to_vec),
            _ => None,
        };
        let children_changed = {
            let node = self.render_live_mut(render, "mounted render must remain live");
            let changed = node.children.as_slice() != render_children.as_slice();
            if changed {
                previous_children.clear();
                previous_children.extend_from_slice(&node.children);
                assign_child_ids(&mut node.children, &render_children);
                if let crate::render_object::RenderFeatureState::Flow(order) =
                    &mut node.object.feature
                {
                    order.children.clear();
                }
                node.dirty.insert(DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            }
            if matches!(
                node.object.feature,
                crate::render_object::RenderFeatureState::Slotted(_)
            ) {
                let kind = node.object.shared_kind();
                if let (
                    RenderKind::CustomLayout {
                        delegate: crate::custom_layout::CustomLayoutDelegate::Slotted(slotted),
                    },
                    crate::render_object::RenderFeatureState::Slotted(order),
                ) = (&*kind, &mut node.object.feature)
                {
                    order.children.clear();
                    if let Some(slots) = slotted.paint_order() {
                        order.children.extend(
                            slots
                                .iter()
                                .filter_map(|&index| render_children.get(index).copied()),
                        );
                    } else {
                        order.children.extend_from_slice(&render_children);
                    }
                }
            }
            changed
        };
        if children_changed {
            self.layout_checks.remove(&render);
            self.invalidate_child_hit_index(Some(render));
            // Descendant insertions/removals change dry results even before
            // the next layout pass (including lazy and global-key moves).
            if !self.render_measurements.get_mut().is_empty() {
                let mut current = Some(render);
                while let Some(id) = current {
                    self.render_measurements.get_mut().remove(&id);
                    current = self.renders.get(id.0).and_then(|node| node.parent);
                }
            }
            if self
                .hosted_focus_nodes
                .as_ref()
                .is_some_and(|nodes| !nodes.is_empty())
            {
                self.hosted_focus_chain.dirty = true;
                self.hosted_scope_membership_dirty = true;
            }
            self.mark_child_list_semantics(render, &previous_children, &render_children);
        }
        // Reused between calls.
        let mut child_layers = std::mem::take(&mut self.spare_child_layers);
        let layer_for_child = |index: usize| {
            let child = self.render_live(
                *render_children.get(index)?,
                "mounted child render must remain live",
            );
            child
                .participates_in_paint()
                .then_some(child.object.layers.root)
        };
        if let Some(order) = self
            .render_live(render, "mounted render must remain live")
            .ordered_paint_children()
        {
            child_layers.extend(order.iter().filter_map(|child| {
                let node = self.render_live(*child, "mounted flow child render must remain live");
                node.participates_in_paint()
                    .then_some(node.object.layers.root)
            }));
        } else if let Some(visible) = self
            .render_live(render, "mounted paragraph must remain live")
            .inline_visible_children()
        {
            child_layers.extend(render_children.iter().filter_map(|child| {
                if !visible.contains(child) {
                    return None;
                }
                let node = self.render_live(*child, "mounted inline child must remain live");
                node.participates_in_paint()
                    .then_some(node.object.layers.root)
            }));
        } else if let Some(wheel) = self
            .render_live(render, "mounted wheel must remain live")
            .wheel_state()
        {
            child_layers.extend(wheel.front_facing_children.iter().filter_map(|id| {
                // The structural pass may still hold the preceding
                // layout's subset until this wheel republishes it.
                let child = self.renders.get(id.0)?;
                if child.parent != Some(render) || !child.participates_in_paint() {
                    return None;
                }
                wheel
                    .projected_rows
                    .iter()
                    .find(|row| row.render == *id)
                    .map(|row| row.layer)
            }));
        } else if matches!(
            self.render_live(render, "decorated render must remain live")
                .object
                .kind(),
            RenderKind::Decorated {
                paint_position: crate::DecorationPosition::Background,
                has_content: true,
                has_paint_child: true,
                ..
            },
        ) {
            child_layers.extend([1, 0].into_iter().filter_map(layer_for_child));
        } else if let Some(slots) = paint_slots {
            child_layers.extend(slots.into_iter().filter_map(layer_for_child));
        } else {
            child_layers.extend((0..render_children.len()).filter_map(layer_for_child));
        }
        if let Some(group) = self
            .renders
            .get(render.0)
            .and_then(RenderNode::wheel_state)
            .and_then(|wheel| wheel.band_group)
        {
            self.compositor.set_children(group, &child_layers);
            child_layers.clear();
            child_layers.push(group);
        }
        let scoped = self.sliver_layer_scopes_present(id);
        if !measuring_sliver && scoped {
            child_layers = self.arrange_sliver_layer_scopes(id, &render_children, child_layers);
        }
        let node = self
            .renders
            .get(render.0)
            .expect("render verified live above");
        let object = &node.object;
        match *object.kind() {
            RenderKind::SliverViewport { .. } | RenderKind::Flex { .. }
                if super::painting::children_hidden_by_empty_extent(node) =>
            {
                // Retain the child layouts but submit none of their
                // pictures or effects while the viewport paints nothing.
                child_layers.clear();
            }
            RenderKind::FittedBox { .. } if !self.fitted_content_is_visible(render) => {
                // Retain the measured render child, but do not submit its
                // painting or effects while the FittedBox draws nothing.
                child_layers.clear();
            }
            RenderKind::IndexedStack { index, .. } => {
                let selected = index.and_then(|slot| child_layers.get(slot)).copied();
                child_layers.clear();
                child_layers.extend(selected);
            }
            _ => {}
        }
        if !measuring_sliver || !scoped {
            if let Some(picture) = self.snapshot_output_picture(render) {
                self.compositor.set_children(object.layers.root, [picture]);
            } else {
                let overlay = editable_overlay_child_layer(&self.renders, node);
                object.layers.set_render_children(
                    &mut self.compositor,
                    object.kind(),
                    &mut child_layers,
                    overlay,
                );
            }
        }
        child_layers.clear();
        self.spare_child_layers = child_layers;
        // Do not move pictures out of retained clip/opacity scopes for
        // intermediate measurements. The final layout assigns their layers;
        // temporary reparenting would invalidate a reused scope's back links.
        let mut child_needs_paint = false;
        for &id in &render_children {
            let child = self.render_live_mut(id, "mounted child render must remain live");
            let moved = child.parent.replace(render) != Some(render);
            child_needs_paint |= child.participates_in_paint() && child.subtree_needs_paint;
            if moved {
                self.end_marked_path(id);
            }
        }
        self.child_list_scratch = (render_children, previous_children);
        if children_changed {
            // An element that is being mounted has no parent to report to
            // yet, and its render starts out with every mark.
            let node = self.render_live(render, "synced render must remain live");
            let mounting = node.parent.is_none()
                && node.dirty.contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT)
                && node.subtree_needs_paint
                && node.semantics_dirty.own_content()
                && !node.measured.get();
            if !mounting {
                self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
            }
        } else if child_needs_paint {
            // A newly adopted child keeps its pending paint, so its new
            // ancestors must lead the paint pass to it.
            self.propagate_subtree_paint(render);
        }
    }
}

/// The old elements with one widget key. Sibling keys are unique, so there is
/// rarely more than one.
type KeyedElements = smallvec::SmallVec<[ElementId; 1]>;

/// What a widget requires from an ambient `Directionality`.
struct DirectionNeed {
    widget: &'static str,
    reason: &'static str,
    /// Flutter resolves these with `Directionality.of`, which fails in every
    /// build mode. Otherwise the requirement mirrors a debug-only assertion
    /// (`Directionality.maybeOf` plus `assert(textDirection != null)`), and a
    /// release build lays out left-to-right.
    always: bool,
}

/// The direction requirement of a widget whose explicit direction is unset.
///
/// Rules are ported from Flutter 3.41.7: `RichText`/`EditableText`/`Banner`
/// (`Directionality.of`), `RenderFlex._debugHasNecessaryDirections`
/// (`rendering/flex.dart`) and `RenderWrap._debugHasNecessaryDirections`
/// (`rendering/wrap.dart`).
fn direction_need(kind: &WidgetKind) -> Option<DirectionNeed> {
    use incular_config::{
        CrossAxisAlignment, MainAxisAlignment, WrapAlignment, WrapCrossAlignment,
    };
    match kind {
        WidgetKind::Decorated {
            hit_decoration:
                Some(DecorationHitGeometry::Box {
                    decoration,
                    is_container_background,
                }),
            ..
        } => decoration
            .direction_requirement(*is_container_background)
            .map(|requirement| DirectionNeed {
                widget: requirement.widget,
                reason: requirement.reason,
                always: true,
            }),
        WidgetKind::Decorated {
            hit_decoration:
                Some(DecorationHitGeometry::Shape {
                    needs_direction: true,
                    ..
                }),
            ..
        } => Some(DirectionNeed {
            widget: "DecoratedShapeBox",
            reason: "No TextDirection found. A logical shape border or shader requires Directionality",
            always: true,
        }),
        WidgetKind::LayoutBuilder {
            direction_requirement: Some(requirement),
            ..
        } => Some(DirectionNeed {
            widget: requirement.widget,
            reason: requirement.reason,
            always: true,
        }),
        WidgetKind::Padding { padding, .. }
            if !matches!(padding, incular_config::EdgeInsetsGeometry::Physical(_)) =>
        {
            Some(DirectionNeed {
                widget: "Padding",
                reason: "directional insets require an inherited Directionality",
                always: true,
            })
        }
        WidgetKind::Align {
            alignment,
            child: Some(_),
            ..
        } if !matches!(alignment, crate::AlignmentGeometry::Physical(_)) => Some(DirectionNeed {
            widget: "Align",
            reason: "a logical alignment requires an inherited text direction",
            always: true,
        }),
        WidgetKind::Fractional {
            alignment,
            child: Some(_),
            ..
        }
        | WidgetKind::Overflow {
            alignment,
            child: Some(_),
            ..
        } if !matches!(alignment, crate::AlignmentGeometry::Physical(_)) => Some(DirectionNeed {
            widget: if matches!(kind, WidgetKind::Fractional { .. }) {
                "FractionallySizedBox"
            } else {
                "OverflowBox"
            },
            reason: "a logical alignment requires an inherited text direction",
            always: true,
        }),
        WidgetKind::Unconstrained {
            alignment,
            text_direction: None,
            transform,
            child: Some(_),
            ..
        } if !matches!(alignment, crate::AlignmentGeometry::Physical(_)) => Some(DirectionNeed {
            widget: if transform.is_some() {
                "ConstraintsTransformBox"
            } else {
                "UnconstrainedBox"
            },
            reason: "a logical alignment requires an explicit or inherited text direction",
            always: true,
        }),
        WidgetKind::Text {
            text_direction: None,
            ..
        } => Some(DirectionNeed {
            widget: "Text",
            reason: "Text/RichText resolve their paragraph direction with Directionality.of",
            always: true,
        }),
        WidgetKind::Image {
            alignment,
            match_text_direction,
            ..
        } if *match_text_direction
            || !matches!(alignment, crate::AlignmentGeometry::Physical(_)) =>
        {
            Some(DirectionNeed {
                widget: "RawImage",
                reason: "directional alignment or matchTextDirection requires Directionality",
                always: true,
            })
        }
        WidgetKind::TextField(spec) if spec.text_direction.is_none() => Some(DirectionNeed {
            widget: "EditableText",
            reason: "EditableText resolves its direction with Directionality.of",
            always: true,
        }),
        WidgetKind::Banner {
            text_direction,
            layout_direction,
            ..
        } if text_direction.is_none() || layout_direction.is_none() => Some(DirectionNeed {
            widget: "Banner",
            reason: "Banner resolves its text and layout direction with Directionality.of",
            always: true,
        }),
        WidgetKind::Flex {
            axis,
            main_axis_alignment,
            cross_axis_alignment,
            text_direction: None,
            children,
            ..
        } => {
            let start_or_end_main = matches!(
                main_axis_alignment,
                MainAxisAlignment::Start | MainAxisAlignment::End
            );
            let start_or_end_cross = matches!(
                cross_axis_alignment,
                CrossAxisAlignment::Start | CrossAxisAlignment::End
            );
            let (needed, reason) = match axis {
                incular_config::Axis::Horizontal => (
                    children.len() > 1 || start_or_end_main,
                    "a horizontal flex needs a text direction to order multiple children or \
                     to resolve start/end main-axis alignment",
                ),
                incular_config::Axis::Vertical => (
                    start_or_end_cross,
                    "a vertical flex needs a text direction to resolve start/end \
                     cross-axis alignment",
                ),
            };
            needed.then_some(DirectionNeed {
                widget: "Flex",
                reason,
                always: false,
            })
        }
        WidgetKind::ListBody {
            axis: Axis::Horizontal,
            ..
        } => Some(DirectionNeed {
            widget: "ListBody",
            reason: "a horizontal ListBody resolves the reading direction with Directionality.of",
            always: true,
        }),
        WidgetKind::OverflowBar {
            text_direction: None,
            ..
        } => Some(DirectionNeed {
            widget: "OverflowBar",
            reason: "OverflowBar resolves its text direction with Directionality.of",
            always: true,
        }),
        WidgetKind::Wrap {
            axis,
            alignment,
            run_alignment,
            cross_axis_alignment,
            text_direction: None,
            children,
            ..
        } => {
            let start_or_end =
                |value: &WrapAlignment| matches!(value, WrapAlignment::Start | WrapAlignment::End);
            let (needed, reason) = match axis {
                incular_config::Axis::Horizontal => (
                    children.len() > 1 || start_or_end(alignment),
                    "a horizontal wrap needs a text direction to order multiple children or \
                     to resolve start/end alignment",
                ),
                incular_config::Axis::Vertical => (
                    start_or_end(run_alignment)
                        || matches!(
                            cross_axis_alignment,
                            WrapCrossAlignment::Start | WrapCrossAlignment::End
                        ),
                    "a vertical wrap needs a text direction to resolve start/end run or \
                     cross-axis alignment",
                ),
            };
            needed.then_some(DirectionNeed {
                widget: "Wrap",
                reason,
                always: false,
            })
        }
        _ => None,
    }
}

impl WidgetTree {
    /// A re-lowered viewport descriptor starts with fresh sliver estimates
    /// and row identities. Hand compatible retained state to the replacement
    /// before it lays out, so replacing a header during overscroll keeps its
    /// true size, and a directionality swap keeps every row element mounted.
    /// Stretched presentation is never inherited.
    fn adopt_viewport_state(&mut self, old_kind: &RenderKind, new_kind: &RenderKind) {
        let (
            RenderKind::SliverViewport { config: previous },
            RenderKind::SliverViewport { config: next },
        ) = (old_kind, new_kind)
        else {
            return;
        };
        if Rc::ptr_eq(&previous.delegate, &next.delegate) {
            return;
        }
        let preserve_anchor = previous.axis == next.axis
            && previous.reverse == next.reverse
            && (previous.controller == next.controller || next.preserve_scroll_position_on_rebuild);
        next.delegate.adopt_compatible_state(
            &*previous.delegate,
            &mut self.diagnostics.transfer_probes,
            preserve_anchor,
        );
    }
}

/// The element-keyed working sets of one `reconcile_dynamic_children`
/// pass, pooled on the tree so a sliver's scroll steps do not allocate them.
#[derive(Default)]
pub(super) struct DynamicChildScratch {
    old_children: Vec<ElementId>,
    old_positions: FastHashMap<ElementId, usize>,
    retained: FastHashSet<ElementId>,
}

impl DynamicChildScratch {
    fn clear(&mut self) {
        self.old_children.clear();
        self.old_positions.clear();
        self.retained.clear();
    }
}

impl WidgetTree {
    /// Returns an element-ID list to the pool `update_existing_inner` and
    /// `reconcile_children` draw from. Long lists are dropped rather than
    /// kept, so one large child list does not pin its capacity.
    fn recycle_element_id_list(&mut self, mut list: Vec<ElementId>) {
        const MAX_POOLED: usize = 32;
        const MAX_CAPACITY: usize = 64;
        if list.capacity() == 0
            || list.capacity() > MAX_CAPACITY
            || self.element_id_lists.len() >= MAX_POOLED
        {
            return;
        }
        list.clear();
        self.element_id_lists.push(list);
    }
}

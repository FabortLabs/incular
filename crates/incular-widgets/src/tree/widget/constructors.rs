//! Opaque `Widget` transport operations and built-in lowering constructors.
//!
//! Public authoring should normally enter through concrete descriptors; crate-private constructors here are the lowering boundary into `WidgetKind`.

use std::mem::ManuallyDrop;

use super::super::*;
use super::{Widget, WidgetAllocation, WidgetChildren, WidgetNode};
use crate::tree::specs::{
    EditChanged, EditTransform, SemanticBoundsInsets, TextParagraphPolicy, TextStyleSource,
};

impl Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from_node(node: WidgetNode) -> Self {
        Self {
            node: ManuallyDrop::new(Rc::new(WidgetAllocation {
                node,
                validation: Cell::new(0),
                widget_type: Cell::new(None),
                is_container: false,
                is_raw_keyboard_listener: false,
                implicit_keep_alive_scope: false,
                #[cfg(debug_assertions)]
                inspector_source: Some(std::panic::Location::caller()),
                #[cfg(all(not(debug_assertions), feature = "devtools"))]
                inspector_source: None,
                #[cfg(any(debug_assertions, feature = "devtools"))]
                inspector_source_is_framework: false,
                #[cfg(debug_assertions)]
                written_as: None,
            })),
        }
    }

    /// Returns the immutable descriptor node backing this handle.
    #[must_use]
    pub(crate) fn node(&self) -> &WidgetNode {
        &self.node.node
    }

    #[must_use]
    pub(crate) fn node_mut(&mut self) -> &mut WidgetNode {
        let allocation = Rc::make_mut(&mut self.node);
        // This also covers mutation while uniquely owned: Rc::make_mut need
        // not clone, but changing keys, kind or children invalidates validation.
        allocation.validation.set(0);
        allocation.widget_type.set(None);
        &mut allocation.node
    }

    /// Success is cached separately with and without ambient Directionality.
    /// A descriptor valid beneath a scope may be invalid beneath a boundary.
    /// Ambient direction only relaxes checks, so success without one also
    /// covers validation beneath a scope.
    pub(in crate::tree) fn validation_cached(&self, has_direction: bool) -> bool {
        let validation = &self.node.validation;
        let accepted = if has_direction { 0b11 } else { 0b01 };
        validation.get() & accepted != 0
    }

    pub(in crate::tree) fn cache_validation(&self, has_direction: bool) {
        let validation = &self.node.validation;
        validation.set(validation.get() | (1 << u8::from(has_direction)));
    }

    /// Returns whether two handles refer to the exact same declarative
    /// descriptor allocation.
    ///
    /// Descriptor identity is only an optimization hint; retained identity
    /// still belongs to `Element` and reconciliation continues to honor keys
    /// and widget type compatibility.
    #[must_use]
    pub(crate) fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.node, &other.node)
    }

    /// Whether this is a fresh wrapper around the same child handles as
    /// `other`, equal but for its allocation. Looks no deeper than that.
    #[must_use]
    pub(in crate::tree) fn can_skip_update(&self, other: &Self) -> bool {
        if self.ptr_eq(other) {
            return true;
        }
        let children = self.kind().structure().children;
        let other_children = other.kind().structure().children;
        children.len() == other_children.len()
            && children
                .into_iter()
                .zip(other_children)
                .all(|(child, other_child)| child.ptr_eq(other_child))
            && self.describes_same(other)
    }

    /// Returns the framework-internal descriptor kind by borrow.
    ///
    /// This is intentionally hidden from the Flutter-facing prelude. Plan 16
    /// removes the remaining workspace consumers that inspect built-in kinds.
    #[must_use]
    pub(crate) fn kind(&self) -> &WidgetKind {
        &self.node().kind
    }

    #[must_use]
    /// Marks a scroll view that set no physics of its own: lowering gives it
    /// the ambient `ScrollBehavior`'s physics, with page snapping on top
    /// when `page` (Flutter's `PageView`).
    pub(crate) fn inherit_scroll_physics(mut self, page: bool) -> Self {
        match self.kind_mut() {
            WidgetKind::Scroll {
                inherit_physics, ..
            } => *inherit_physics = Some(page),
            WidgetKind::SliverViewport { config } => {
                Rc::make_mut(config).inherit_physics = Some(page);
            }
            _ => {}
        }
        self
    }

    pub(crate) fn kind_mut(&mut self) -> &mut WidgetKind {
        &mut self.node_mut().kind
    }

    pub(crate) fn with_transform_source_matrix(
        mut self,
        matrix: Option<Rc<incular_core::Matrix4>>,
    ) -> Self {
        if matrix.is_some()
            && let WidgetKind::Transform { source_matrix, .. } = self.kind_mut()
        {
            *source_matrix = matrix;
        }
        self
    }

    /// Sets Flutter's `filterQuality` on a transform, scale or rotation
    /// descriptor; other descriptors are returned unchanged.
    #[must_use]
    pub(crate) fn with_transform_filter_quality(
        mut self,
        quality: Option<incular_rendering::FilterQuality>,
    ) -> Self {
        match self.kind_mut() {
            WidgetKind::Transform { filter_quality, .. }
            | WidgetKind::Scale { filter_quality, .. }
            | WidgetKind::Rotation { filter_quality, .. } => *filter_quality = quality,
            _ => {}
        }
        self
    }

    #[must_use]
    pub(crate) fn with_transform_hit_geometry(
        mut self,
        pivot: Option<Alignment>,
        enabled: bool,
    ) -> Self {
        if (pivot.is_some() || !enabled)
            && let WidgetKind::Transform {
                alignment,
                transform_hit_tests,
                ..
            } = self.kind_mut()
        {
            *alignment = pivot;
            *transform_hit_tests = enabled;
        }
        self
    }

    #[must_use]
    pub(crate) fn semantic_properties(&self) -> &SemanticProperties {
        self.node()
            .semantics
            .as_deref()
            .unwrap_or(SemanticProperties::EMPTY)
    }

    /// Whether any semantic or focus metadata was ever set on this widget.
    #[must_use]
    pub(crate) fn has_semantic_properties(&self) -> bool {
        self.node().semantics.is_some()
    }

    /// Whether both descriptors carry equal semantic, focus and keep-alive
    /// metadata.
    ///
    /// Most descriptors set none, and two absent or shared records are equal
    /// without visiting their fields. Comparing through
    /// [`Self::semantic_properties`] instead walked every field of the shared
    /// default against itself, once per child on every rebuild.
    #[must_use]
    pub(crate) fn same_semantic_properties(&self, other: &Self) -> bool {
        self.has_implicit_keep_alive_scope() == other.has_implicit_keep_alive_scope()
            && match (&self.node().semantics, &other.node().semantics) {
                (None, None) => true,
                (Some(left), Some(right)) if Rc::ptr_eq(left, right) => true,
                _ => self.semantic_properties() == other.semantic_properties(),
            }
    }

    /// Arranges mergeable child semantics without rebuilding their visuals.
    #[must_use]
    pub fn with_child_semantics_configurations_delegate(
        mut self,
        delegate: crate::ChildSemanticsConfigurationsDelegate,
    ) -> Self {
        self.semantic_properties_mut().child_configurations_delegate = Some(delegate);
        self
    }

    #[must_use]
    pub(crate) fn with_semantic_child_tag(mut self, tag: incular_semantics::SemanticsTag) -> Self {
        self.semantic_properties_mut().tag_for_children = Some(tag);
        self
    }

    pub(crate) fn semantic_properties_mut(&mut self) -> &mut SemanticProperties {
        Rc::make_mut(
            self.node_mut()
                .semantics
                .get_or_insert_with(|| Rc::new(SemanticProperties::default())),
        )
    }

    /// Returns typed metadata stored directly on an inherited-scope widget.
    /// This does not walk descendants; callers use it only when a descriptor
    /// contract intentionally wraps its child in a metadata scope.
    pub(crate) fn environment_value<T: Any>(&self) -> Option<&T> {
        match self.kind() {
            WidgetKind::LayoutBuilder {
                environment: Some(scope),
                ..
            } => scope.value.downcast_ref::<T>(),
            _ => None,
        }
    }

    pub(crate) fn with_semantic_locale(mut self, locale: std::sync::Arc<str>) -> Self {
        self.semantic_properties_mut().locale_for_subtree = Some(locale);
        self
    }

    pub(crate) fn set_key(&mut self, key: Option<Key>) {
        self.node_mut().key = key;
    }

    /// Creates a widget from a internal kind descriptor.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn from_kind(kind: WidgetKind) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind,
            semantics: None,
        })
    }

    /// Attaches retained focus traversal metadata to a transparent wrapper.
    /// This is crate-internal because public callers use the Flutter-shaped
    /// `FocusTraversal*` widgets.
    #[doc(hidden)]
    pub(crate) fn with_focus_traversal_policy(mut self, policy: FocusTraversalPolicyKind) -> Self {
        self.semantic_properties_mut().focus_traversal_policy = Some(policy);
        self
    }

    pub(crate) fn with_owned_focus_group(
        mut self,
        callback: Option<Rc<dyn Fn(incular_gestures::FocusNode)>>,
        custom_policy: Option<crate::CustomFocusTraversalPolicy>,
        custom_request: Option<crate::focus_keyboard::CustomFocusRequest>,
    ) -> Self {
        let properties = self.semantic_properties_mut();
        properties.owns_focus_group = true;
        properties.custom_focus_policy = custom_policy;
        properties.custom_focus_request = custom_request;
        properties.owned_focus_creation = callback.map(super::super::specs::OwnedFocusCreation);
        self
    }

    /// Keeps this sliver's semantics outside the viewport's scrolling pane.
    #[doc(hidden)]
    pub(crate) fn with_sliver_scroll_exclusion(mut self, excluded: bool) -> Self {
        if self.semantic_properties().sliver_scroll_excluded != excluded {
            self.semantic_properties_mut().sliver_scroll_excluded = excluded;
        }
        self
    }

    pub(crate) fn with_sliver_layer(
        mut self,
        placement: crate::scrolling::sliver_layer::SliverLayerPlacement,
    ) -> Self {
        let properties = self.semantic_properties_mut();
        let mut chain = vec![placement];
        chain.extend(
            properties
                .sliver_layer_placements
                .iter()
                .flat_map(|old| old.iter().cloned()),
        );
        properties.sliver_layer_placements = Some(chain.into());
        self
    }

    pub(crate) fn take_sliver_layers(
        &mut self,
    ) -> Option<Rc<[crate::scrolling::sliver_layer::SliverLayerPlacement]>> {
        self.semantic_properties()
            .sliver_layer_placements
            .as_ref()?;
        self.semantic_properties_mut()
            .sliver_layer_placements
            .take()
    }

    pub(crate) fn restore_sliver_layers(
        mut self,
        clips: Option<Rc<[crate::scrolling::sliver_layer::SliverLayerPlacement]>>,
    ) -> Self {
        if clips.is_some() {
            self.semantic_properties_mut().sliver_layer_placements = clips;
        }
        self
    }

    pub(crate) fn with_semantic_child_order(mut self) -> Self {
        self.semantic_properties_mut()
            .preserves_semantic_child_order = true;
        self
    }

    pub(crate) fn with_ensured_sliver_semantics(mut self) -> Self {
        if !self.semantic_properties().ensures_sliver_semantics {
            self.semantic_properties_mut().ensures_sliver_semantics = true;
        }
        self
    }

    pub(crate) fn with_keep_alive_request(mut self, keep_alive: bool) -> Self {
        if self.semantic_properties().keep_alive != keep_alive {
            self.semantic_properties_mut().keep_alive = keep_alive;
        }
        self
    }

    pub(crate) fn with_focus_keep_alive_request(mut self, keep_alive: bool) -> Self {
        if self.semantic_properties().focus_keep_alive != keep_alive {
            self.semantic_properties_mut().focus_keep_alive = keep_alive;
        }
        self
    }

    #[must_use]
    pub(crate) fn focus_keep_alive_request(&self) -> bool {
        self.semantic_properties().focus_keep_alive
    }

    #[must_use]
    pub(crate) fn explicit_keep_alive_request(&self) -> bool {
        self.semantic_properties().keep_alive
    }

    pub(crate) fn with_automatic_keep_alive_scope(mut self) -> Self {
        self.semantic_properties_mut().automatic_keep_alive_scope = true;
        self
    }

    #[must_use]
    pub(crate) fn has_automatic_keep_alive_scope(&self) -> bool {
        self.semantic_properties().automatic_keep_alive_scope
            || self.has_implicit_keep_alive_scope()
    }

    /// Attaches the delegate's listener without replacing the descriptor's
    /// kind, dimensions or key (especially a descendant GlobalKey).
    pub(crate) fn with_implicit_keep_alive_scope(mut self) -> Self {
        if !self.semantic_properties().automatic_keep_alive_scope {
            Rc::make_mut(&mut self.node).implicit_keep_alive_scope = true;
        }
        self
    }

    pub(crate) fn has_implicit_keep_alive_scope(&self) -> bool {
        self.node.implicit_keep_alive_scope
    }

    pub(crate) fn with_automatic_keep_alive_request(mut self, keep_alive: bool) -> Self {
        if self.automatic_keep_alive_request() != keep_alive {
            self.semantic_properties_mut().automatic_keep_alive = keep_alive;
        }
        self
    }

    #[must_use]
    pub(crate) fn automatic_keep_alive_request(&self) -> bool {
        self.semantic_properties().automatic_keep_alive
    }

    /// Whether this descriptor asks its sliver to keep it alive.
    #[must_use]
    pub(crate) fn keep_alive_request(&self) -> bool {
        self.explicit_keep_alive_request()
            || self.focus_keep_alive_request()
            || self.automatic_keep_alive_request()
    }

    #[doc(hidden)]
    pub(crate) fn with_excluded_focus(mut self, excluding: bool) -> Self {
        if excluding || self.node().semantics.is_some() {
            self.semantic_properties_mut().exclude_focus = excluding;
        }
        self
    }

    #[doc(hidden)]
    pub(crate) fn with_excluded_focus_traversal(mut self, excluding: bool) -> Self {
        if excluding || self.node().semantics.is_some() {
            self.semantic_properties_mut().exclude_focus_traversal = excluding;
        }
        self
    }

    /// Attaches the retained undo-history capacity to a text-field subtree.
    /// The runtime consumes this metadata without making Widgets depend on
    /// the runtime crate.
    #[doc(hidden)]
    pub(crate) fn autofill_action(
        &self,
    ) -> Option<incular_platform::autofill::AutofillContextAction> {
        self.node()
            .semantics
            .as_deref()
            .and_then(|properties| properties.autofill_group)
    }

    pub(crate) fn with_autofill_group(
        mut self,
        action: incular_platform::autofill::AutofillContextAction,
    ) -> Self {
        self.semantic_properties_mut().autofill_group = Some(action);
        self
    }

    pub(crate) fn with_undo_history_max_entries(mut self, max_entries: usize) -> Self {
        self.semantic_properties_mut().undo_history_max_entries = Some(max_entries);
        self
    }

    pub(crate) fn with_undo_action_controller(
        mut self,
        controller: crate::UndoHistoryController,
    ) -> Self {
        self.semantic_properties_mut().undo_action_controller = Some(controller);
        self
    }

    pub(crate) fn with_focus_scope_wrapper(mut self) -> Self {
        self.semantic_properties_mut().wraps_focus_scope = true;
        self
    }

    /// Marks this retained subtree as the initial focus scope.
    #[doc(hidden)]
    pub(crate) fn with_focus_scope_autofocus(
        mut self,
        autofocus: crate::focus_keyboard::ScopeAutofocus,
    ) -> Self {
        if autofocus != crate::focus_keyboard::ScopeAutofocus::Off
            || self.node().semantics.is_some()
        {
            self.semantic_properties_mut().focus_scope_autofocus = autofocus;
        }
        self
    }

    /// Requests the routing scope itself after explicit focus requests.
    pub(crate) fn with_navigation_scope_autofocus(mut self) -> Self {
        self.semantic_properties_mut().navigation_scope_autofocus = true;
        self
    }

    /// An incoming route's ordinary builders run before covered routes
    /// rebuild from the navigation status change. The stack still lays
    /// out and paints its children in the usual order.
    #[doc(hidden)]
    #[must_use]
    pub fn with_navigation_prebuild_slot(mut self, slot: usize) -> Self {
        self.semantic_properties_mut().navigation_prebuild_slot = Some(slot);
        self
    }

    /// Attaches native text-input hints to the retained editor without making
    /// the renderer-neutral widget depend on a platform window handle.
    #[doc(hidden)]
    pub(crate) fn with_text_input_hints(
        mut self,
        input_type: Option<TextInputTypeHint>,
        input_action: TextInputActionHint,
    ) -> Self {
        let semantics = self.semantic_properties_mut();
        semantics.text_input_type = input_type;
        semantics.text_input_action = Some(input_action);
        self
    }

    pub(crate) fn with_gesture_semantic_policy(mut self, policy: GestureSemanticPolicy) -> Self {
        if policy != GestureSemanticPolicy::default() {
            self.semantic_properties_mut().callbacks.gesture_policy = Some(policy);
        }
        self
    }

    #[doc(hidden)]
    pub(crate) fn with_semantic_bounds_insets(
        mut self,
        insets: Rc<incular_core::ValueNotifier<EdgeInsets>>,
    ) -> Self {
        self.semantic_properties_mut().bounds_insets = Some(SemanticBoundsInsets(insets));
        self
    }

    pub(crate) fn with_semantic_callback(
        mut self,
        action: SemanticActionKind,
        callback: Rc<dyn Fn() + 'static>,
    ) -> Self {
        let callbacks = &mut *self.semantic_properties_mut().callbacks;
        match action {
            SemanticActionKind::Activate => callbacks.activate = Some(callback),
            SemanticActionKind::Increment => callbacks.increment = Some(callback),
            SemanticActionKind::Decrement => callbacks.decrement = Some(callback),
            SemanticActionKind::ScrollForward => callbacks.scroll_forward = Some(callback),
            SemanticActionKind::ScrollBackward => callbacks.scroll_backward = Some(callback),
            SemanticActionKind::LongPress => callbacks.long_press = Some(callback),
            SemanticActionKind::Dismiss => callbacks.dismiss = Some(callback),
            SemanticActionKind::Focus
            | SemanticActionKind::SetText
            | SemanticActionKind::SetSelection
            | SemanticActionKind::Copy
            | SemanticActionKind::Cut
            | SemanticActionKind::Paste
            | SemanticActionKind::Expand
            | SemanticActionKind::Collapse
            | SemanticActionKind::MoveCursorForwardByCharacter
            | SemanticActionKind::MoveCursorBackwardByCharacter
            | SemanticActionKind::MoveCursorForwardByWord
            | SemanticActionKind::MoveCursorBackwardByWord
            | SemanticActionKind::DidGainAccessibilityFocus
            | SemanticActionKind::DidLoseAccessibilityFocus
            | SemanticActionKind::ScrollToOffset
            | SemanticActionKind::ShowOnScreen
            | SemanticActionKind::Custom => {}
            SemanticActionKind::ScrollLeft
            | SemanticActionKind::ScrollRight
            | SemanticActionKind::ScrollUp
            | SemanticActionKind::ScrollDown => callbacks.set_directional_scroll(action, callback),
        }
        self
    }

    pub(crate) fn with_semantic_bound_callbacks(
        mut self,
        bindings: Vec<crate::semantics::BoundSemanticAction>,
    ) -> Self {
        let bound = &mut self.semantic_properties_mut().callbacks.bound;
        if bound.is_empty() {
            *bound = bindings;
        } else {
            for binding in bindings {
                bound.retain(|existing| existing.kind != binding.kind);
                bound.push(binding);
            }
        }
        self
    }

    pub(crate) fn with_custom_semantic_actions(
        mut self,
        bindings: Vec<crate::semantics::CustomActionBinding>,
    ) -> Self {
        let custom = &mut self.semantic_properties_mut().callbacks.custom;
        for binding in bindings {
            if binding.callback.is_none() {
                custom.retain(|existing| {
                    existing.callback.is_some()
                        || existing.action.action() != binding.action.action()
                });
            }
            if let Some(existing) = custom
                .iter_mut()
                .find(|existing| existing.action == binding.action)
            {
                // A descriptor set as a hint does not discard an explicitly
                // registered callback with the same description.
                if binding.callback.is_some() || existing.callback.is_none() {
                    *existing = binding;
                }
            } else {
                custom.push(binding);
            }
        }
        self
    }

    /// Text content when this widget is text-like (DevTools labels only).
    pub fn text_if_any(&self) -> Option<String> {
        match self.kind() {
            WidgetKind::Text { text, .. } | WidgetKind::SelectableText { text, .. } => {
                Some(text.clone())
            }
            _ => None,
        }
    }

    /// Returns the best text label exposed by this widget or a transparent
    /// semantic/layout wrapper around it.
    ///
    /// Control crates use this when a Flutter-shaped control accepts a custom
    /// child instead of a dedicated `label` argument. The visual child and
    /// the accessible name are separate concepts, but text children provide a
    /// safe default for ordinary custom-content controls.
    #[doc(hidden)]
    pub fn semantic_text(&self) -> Option<String> {
        self.semantic_properties()
            .label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .or_else(|| {
                self.semantic_properties()
                    .explicit
                    .as_ref()
                    .and_then(|semantics| semantics.label.clone())
                    .filter(|label| !label.trim().is_empty())
            })
            .or_else(|| widget_text(self))
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn box_(size: Size, color: Color) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Box { size, color },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(in crate::tree) fn shape(
        path: Arc<Path>,
        fill: Option<Brush>,
        stroke: Option<(Brush, Stroke)>,
        size: Option<Size>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Shape {
                path,
                fill,
                stroke: stroke.map(Box::new),
                size,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn decorated(
        size: Option<Size>,
        background: Option<Brush>,
        border: Option<Border>,
        radius: CornerRadii,
        child: Widget,
    ) -> Self {
        Self::decorated_with_hit(size, background, border, radius, Some(child), None)
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn decorated_with_hit(
        size: Option<Size>,
        background: Option<Brush>,
        border: Option<Border>,
        radius: CornerRadii,
        child: Option<Widget>,
        hit_decoration: Option<Rc<crate::BoxDecoration>>,
    ) -> Self {
        Self::decorated_with_geometry(
            size,
            background,
            border,
            radius,
            child,
            hit_decoration.map(|decoration| DecorationHitGeometry::Box {
                decoration,
                is_container_background: false,
            }),
        )
    }

    /// Keeps Container's diagnostic owner on the actual paint descriptor,
    /// even when sizing or margin wraps that descriptor.
    pub(crate) fn into_container_background(mut self, resolve_directional_radius: bool) -> Self {
        if let WidgetKind::Decorated {
            hit_decoration:
                Some(DecorationHitGeometry::Box {
                    is_container_background,
                    ..
                }),
            resolve_paint_radius,
            ..
        } = self.kind_mut()
        {
            *is_container_background = true;
            *resolve_paint_radius = resolve_directional_radius;
        }
        self
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn decorated_with_geometry(
        size: Option<Size>,
        background: Option<Brush>,
        border: Option<Border>,
        radius: CornerRadii,
        child: Option<Widget>,
        hit_decoration: Option<DecorationHitGeometry>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Decorated {
                size,
                background,
                border,
                radius,
                resolve_paint_radius: false,
                paint_position: crate::DecorationPosition::Background,
                hit_decoration,
                child,
                paint_child: None,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn button(size: Size, color: Color, action: ActionId) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Button(Box::new(ButtonSpec {
                size,
                color,
                hover_color: None,
                pressed_color: None,
                focused_color: None,
                disabled_color: None,
                border_radius: CornerRadii::uniform(4.),
                enabled: true,
                focusable_when_disabled: false,
                autofocus: false,
                action,
                callback: None,
                hover_action: ActionId(0),
                hover_callback: None,
                exit_action: ActionId(0),
                exit_callback: None,
                has_callback: false,
                child: None,
                interaction: None,
                policy: crate::internal::ActionPolicy::default(),
                mouse_cursor: crate::MouseCursor::Defer,
            })),
            semantics: None,
        })
    }

    /// Builds the retained action surface shared by sibling control crates.
    ///
    /// This is crate-internal plumbing rather than a Flutter-facing widget;
    /// applications should use `GestureDetector` or a Material button.
    #[doc(hidden)]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn action_surface(surface: crate::internal::ActionSurface) -> Self {
        let (label, semantic_label) = match surface.content {
            Some(content) => {
                let semantic_label = if surface.label.is_empty() {
                    content.semantic_text()
                } else {
                    Some(surface.label)
                };
                let content = if surface.padding == EdgeInsets::ZERO {
                    content
                } else {
                    Self::padding(surface.padding, content)
                };
                (content, semantic_label)
            }
            None => {
                // The label is both semantic text and visible text here.
                let semantic_label = (!surface.label.is_empty()).then(|| surface.label.clone());
                let label = Widget::padding(
                    surface.padding,
                    Widget::text_styled(surface.label, surface.label_style, TextAlign::Start),
                );
                (label, semantic_label)
            }
        };
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Button(Box::new(ButtonSpec {
                size: surface.size,
                color: surface.color,
                hover_color: surface.hover_color,
                pressed_color: surface.pressed_color,
                focused_color: surface.focused_color,
                disabled_color: surface.disabled_color,
                border_radius: surface.border_radius,
                enabled: surface.enabled,
                focusable_when_disabled: surface.focusable_when_disabled,
                autofocus: surface.autofocus,
                action: ActionId(0),
                callback: surface.callback,
                hover_action: ActionId(0),
                hover_callback: surface.hover_callback,
                exit_action: ActionId(0),
                exit_callback: surface.exit_callback,
                has_callback: false,
                child: Some(label),
                interaction: surface.interaction,
                policy: surface.policy,
                mouse_cursor: surface.mouse_cursor,
            })),
            // Custom content can be unlabeled; allocate metadata only when a
            // useful accessible name was actually found.
            semantics: semantic_label.map(|label| {
                Rc::new(SemanticProperties {
                    label: Some(label),
                    ..SemanticProperties::default()
                })
            }),
        })
    }
    pub fn bind_callbacks(&mut self, allocate: &mut impl FnMut(Rc<dyn Fn()>) -> ActionId) {
        // `kind_mut` copies a shared descriptor, so only take it when there is
        // something to bind.
        let unbound = matches!(
            self.kind(),
            WidgetKind::Button(spec) if spec.callback.is_some()
                || spec.hover_callback.is_some()
                || spec.exit_callback.is_some()
        );
        if !unbound {
            return;
        }
        if let WidgetKind::Button(spec) = self.kind_mut() {
            if let Some(callback) = spec.callback.take() {
                spec.action = allocate(callback);
                spec.has_callback = true;
            }
            if let Some(callback) = spec.hover_callback.take() {
                spec.hover_action = allocate(callback);
            }
            if let Some(callback) = spec.exit_callback.take() {
                spec.exit_action = allocate(callback);
            }
        }
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn text_styled(text: impl Into<String>, style: TextStyle, align: TextAlign) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Text {
                text: text.into(),
                style: Arc::new(style),
                style_source: TextStyleSource::Inherited,
                align: Some(align),
                text_width_basis: Some(incular_text::TextWidthBasis::Parent),
                soft_wrap: Some(true),
                max_lines: Some(None),
                overflow: Some(TextOverflow::Clip),
                selection_color: None,
                device_pixel_ratio: None,
                text_direction: None,
                text_height_behavior: None,
                hyphens: incular_text::Hyphens::Manual,
                text_scaler: None,
                spans: None,
                pointer_spans: None,
                inline: None,
                strut: None,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "text descriptor lowering passes every paragraph field explicitly"
    )]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn text_configured(
        text: impl Into<String>,
        style: Arc<TextStyle>,
        paragraph: TextParagraphPolicy,
        text_direction: Option<incular_config::TextDirection>,
        text_height_behavior: Option<incular_text::TextHeightBehavior>,
        text_scaler: Option<TextScaler>,
        spans: Option<Arc<[StyledTextRun]>>,
        inline: Option<Box<(crate::tree::InlinePlaceholders, Vec<Widget>)>>,
        strut: Option<Box<incular_text::StrutStyle>>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Text {
                text: text.into(),
                style,
                style_source: paragraph.style_source,
                align: paragraph.align,
                text_width_basis: paragraph.text_width_basis,
                soft_wrap: paragraph.soft_wrap,
                max_lines: paragraph.max_lines,
                overflow: paragraph.overflow,
                selection_color: paragraph.selection_color,
                device_pixel_ratio: paragraph.device_pixel_ratio,
                hyphens: paragraph.hyphens,
                text_direction,
                text_height_behavior,
                text_scaler: text_scaler.map(Box::new),
                spans,
                pointer_spans: None,
                inline,
                strut,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn selectable_text_styled(
        text: impl Into<String>,
        style: TextStyle,
        align: TextAlign,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::SelectableText {
                text: text.into(),
                style: Arc::new(style),
                align,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn selection_area(controller: SelectionAreaController, child: Self) -> Self {
        Self::configured_selection_area(controller, child, None, None, None, Default::default())
    }

    /// A selection area whose secondary click opens the menu `builder`
    /// draws (Flutter's `SelectableRegion.contextMenuBuilder`).
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn selection_area_with_context_menu(
        controller: SelectionAreaController,
        child: Self,
        builder: crate::EditableTextContextMenuBuilder,
    ) -> Self {
        Self::configured_selection_area(
            controller,
            child,
            None,
            Some(builder),
            None,
            Default::default(),
        )
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn configured_selection_area(
        controller: SelectionAreaController,
        child: Self,
        focus_node: Option<crate::FocusNode>,
        builder: Option<crate::EditableTextContextMenuBuilder>,
        handle_builder: Option<crate::TextSelectionHandleBuilder>,
        magnifier: crate::TextMagnifierConfiguration,
    ) -> Self {
        let create = move |context_menu, selection_handles| {
            Self::from_node(WidgetNode {
                key: None,
                kind: WidgetKind::SelectionArea {
                    controller: controller.clone(),
                    focus_node: focus_node.clone(),
                    child: child.clone(),
                    context_menu,
                    selection_handles,
                },
                semantics: None,
            })
        };
        if let Some(handle_builder) = handle_builder {
            return super::super::editable_overlays::with_region_accessories(
                move |menu, handles| create(menu, Some(handles)),
                builder,
                handle_builder,
                magnifier,
            );
        }
        if let Some(builder) = builder {
            crate::context_menu::with_text_context_menu(
                move |menu| create(Some(menu), None),
                builder,
            )
        } else {
            create(None, None)
        }
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn selection_container(delegate: SelectionContainerDelegate, child: Self) -> Self {
        Self::selection_container_in(delegate, None, child)
    }
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn selection_container_in(
        delegate: SelectionContainerDelegate,
        registrar: Option<crate::SelectionRegistrar>,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::SelectionContainer {
                delegate,
                registrar,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn selection_listener(notifier: SelectionListenerNotifier, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::SelectionListener {
                delegate: SelectionContainerDelegate::with_controller(notifier.controller()),
                notifier,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn indexed_semantics(index: usize, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::IndexedSemantics { index, child },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn semantics_debugger(
        label_style: TextStyle,
        max_nodes: usize,
        child: Self,
        input: Rc<crate::semantics_debugger::SemanticsDebuggerInput>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::SemanticsDebugger {
                label_style: Box::new(label_style),
                max_nodes,
                input,
                child,
            },
            semantics: None,
        })
    }
    pub(crate) fn without_sliver_collection_index(mut self) -> Self {
        self.semantic_properties_mut()
            .sliver_collection_index_excluded = true;
        self
    }

    pub(crate) fn omits_sliver_collection_index(&self) -> bool {
        self.semantic_properties().sliver_collection_index_excluded
    }

    pub(crate) fn semantic_index(&self) -> Option<usize> {
        match self.kind() {
            WidgetKind::IndexedSemantics { index, .. } => Some(*index),
            _ => None,
        }
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn image(image: Option<ImageHandle>, options: ImageOptions) -> Self {
        let fit = options.fit.unwrap_or(if options.center_slice.is_some() {
            ImageFit::Fill
        } else {
            ImageFit::ScaleDown
        });
        let opacity_animation = options.opacity_animation;
        let mut widget = Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Image {
                image,
                debug_image_label: options.debug_image_label,
                width: options.width,
                height: options.height,
                scale: options.scale,
                fit,
                repeat: options.repeat,
                alignment: options.alignment,
                sampling: options.sampling,
                is_anti_alias: options.is_anti_alias,
                blend_mode: options.destination_blend_mode,
                center_slice: options.center_slice,
                match_text_direction: options.match_text_direction,
                opacity_animation: opacity_animation.clone(),
                source_effects: RasterSourceEffects {
                    color: options.color,
                    color_blend_mode: options.color_blend_mode,
                    invert_colors: options.invert_colors,
                    opacity: options.opacity,
                    paint_opacity: options.paint_opacity,
                },
            },
            semantics: None,
        });
        if let Some(opacity) = opacity_animation {
            for controller in opacity.controllers().into_iter().rev() {
                widget = Self::animation_ticker(controller, widget);
            }
        }
        widget
    }
    #[doc(hidden)]
    #[must_use]
    pub fn with_edit_callbacks(
        mut self,
        transform: Option<EditTransform>,
        changed: Option<EditChanged>,
    ) -> Self {
        if let WidgetKind::TextField(spec) = self.kind_mut() {
            spec.edit_transform = transform;
            spec.edit_changed = changed;
        }
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn padding(padding: EdgeInsets, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Padding {
                padding: padding.into(),
                custom_border: None,
                child: Some(child),
            },
            semantics: None,
        })
    }
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn repaint_boundary_with(
        child: Self,
        enabled: Option<bool>,
        snapshot: Option<crate::painting_effects::SnapshotConfig>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::RepaintBoundary {
                child,
                enabled,
                snapshot,
            },
            semantics: None,
        })
    }
    /// Retains an animation controller in the frame scheduler while `child`
    /// consumes its dependency-tracked value during build.
    #[doc(hidden)]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn animation_ticker(controller: AnimationController, child: impl Into<Self>) -> Self {
        Self::animation_ticker_with_revision(controller, false, Rc::new(Cell::new(0)), child)
    }

    #[doc(hidden)]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn animation_ticker_with_revision(
        controller: AnimationController,
        auto_start: bool,
        revision: Rc<Cell<u64>>,
        child: impl Into<Self>,
    ) -> Self {
        Self::animation_ticker_with_policy(controller, auto_start, None, revision, None, child)
    }

    #[doc(hidden)]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn animation_ticker_with_retarget(
        controller: AnimationController,
        auto_start: bool,
        revision: Rc<Cell<u64>>,
        retarget: Option<AnimationRetargetBridge>,
        child: impl Into<Self>,
    ) -> Self {
        Self::animation_ticker_with_policy(controller, auto_start, None, revision, retarget, child)
    }

    /// Retains a controller as a repeating frame source. `reverse` mirrors
    /// [`AnimationController::repeat`]: when true, every other cycle runs
    /// backwards. The repeat begins on the runtime-provided animation clock,
    /// never at descriptor-construction wall-clock time.
    #[doc(hidden)]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn animation_ticker_repeating_with_retarget(
        controller: AnimationController,
        reverse: bool,
        revision: Rc<Cell<u64>>,
        retarget: Option<AnimationRetargetBridge>,
        child: impl Into<Self>,
    ) -> Self {
        Self::animation_ticker_with_policy(
            controller,
            false,
            Some(reverse),
            revision,
            retarget,
            child,
        )
    }

    /// Ticks `delegate` on the tree's animation clock while it is active,
    /// without rebuilding `child`.
    #[doc(hidden)]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn frame_ticker(delegate: FrameDelegate, child: impl Into<Self>) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::AnimationTicker {
                controller: delegate.idle.clone(),
                auto_start: false,
                repeat: None,
                revision: delegate.revision.clone(),
                retarget: None,
                frame: Some(delegate),
                child: child.into(),
            },
            semantics: None,
        })
    }

    #[doc(hidden)]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    fn animation_ticker_with_policy(
        controller: AnimationController,
        auto_start: bool,
        repeat: Option<bool>,
        revision: Rc<Cell<u64>>,
        retarget: Option<AnimationRetargetBridge>,
        child: impl Into<Self>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::AnimationTicker {
                controller,
                auto_start,
                repeat,
                revision,
                retarget,
                frame: None,
                child: child.into(),
            },
            semantics: None,
        })
    }
    /// Reports `child`'s laid-out size to `observer` after each layout.
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn size_observer(observer: impl Fn(Size) + 'static, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::SizeObserver {
                observer: super::super::SizeObserver(Rc::new(observer)),
                child,
            },
            semantics: None,
        })
    }
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn draggable(
        source: Rc<dyn RetainedDragSource>,
        behavior: crate::gestures::HitTestBehavior,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Draggable {
                source,
                behavior,
                child,
            },
            semantics: None,
        })
    }
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn drag_target(
        target: Rc<dyn RetainedDragTarget>,
        behavior: crate::gestures::HitTestBehavior,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::DragTarget {
                target,
                behavior,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn layout_builder(
        builder: impl for<'a> Fn(&BuildContext<'a>, Constraints) -> Self + 'static,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::LayoutBuilder {
                preview_layout: Default::default(),
                rebuild_when: None,
                builder: Rc::new(builder),
                environment: None,
                environment_boundary: false,
                revision: None,
                constraint_dependent: true,
                retained: None,
                static_child: None,
                direction_requirement: None,
                #[cfg(debug_assertions)]
                build_source: None,
            },
            semantics: None,
        })
    }

    pub(crate) fn with_preview_layout_policy(
        mut self,
        policy: super::super::PreviewLayoutPolicy,
    ) -> Self {
        let WidgetKind::LayoutBuilder { preview_layout, .. } = self.kind_mut() else {
            unreachable!("preview layout policies are applied to builders");
        };
        *preview_layout = policy;
        self
    }

    /// Wraps a child in a retained typed inherited scope. The wrapper is
    /// transparent to layout and paint; descendant builders read the value
    /// through their explicit [`BuildContext`].
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn environment_scope<T: Any>(value: T, child: Self) -> Self {
        Self::scope_value(InheritedScopeValue::new(value), child)
    }

    /// Publishes a value whose readers hear only about a different one, as
    /// most of Flutter's inherited widgets do. A parent that rebuilds with an
    /// equal value leaves them alone.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn compared_environment_scope<T: Any + PartialEq>(
        value: Rc<T>,
        child: Self,
    ) -> Self {
        Self::scope_value(InheritedScopeValue::from_comparable(value), child)
    }

    /// Publishes an inherited value with a caller-supplied notification policy.
    /// Like Flutter's `InheritedWidget.updateShouldNotify`, the policy compares
    /// the previous and replacement values. Returning false keeps existing
    /// dependents quiet, while subsequent reads still see the replacement.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn environment_scope_with_notification<T: Any>(
        value: T,
        child: Self,
        should_notify: impl Fn(&T, &T) -> bool + 'static,
    ) -> Self {
        Self::scope_value(
            InheritedScopeValue::with_notification(value, should_notify),
            child,
        )
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn scope_value(scope: InheritedScopeValue, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::LayoutBuilder {
                preview_layout: Default::default(),
                rebuild_when: None,
                builder: Rc::new({
                    let child = child.clone();
                    move |_, _| child.clone()
                }),
                environment: Some(scope),
                environment_boundary: false,
                revision: None,
                constraint_dependent: false,
                retained: None,
                static_child: Some(child),
                direction_requirement: None,
                #[cfg(debug_assertions)]
                build_source: None,
            },
            semantics: None,
        })
    }

    /// Adds navigation's drag feedback backend to the original Overlay
    /// scope without inserting another retained layout or semantics node.
    #[must_use]
    #[doc(hidden)]
    pub fn with_drag_feedback_host(mut self, host: crate::DragFeedbackHost) -> Self {
        let WidgetKind::LayoutBuilder {
            environment: Some(scope),
            ..
        } = self.kind_mut()
        else {
            panic!("drag feedback requires an inherited overlay scope");
        };
        scope.drag_feedback = Some(host);
        self
    }

    pub(crate) fn drag_feedback_host(&self) -> Option<&crate::DragFeedbackHost> {
        if let WidgetKind::LayoutBuilder {
            environment: Some(scope),
            ..
        } = self.kind()
        {
            scope.drag_feedback.as_ref()
        } else {
            None
        }
    }

    /// The values this widget publishes to the builders below it.
    pub(crate) fn published_values(&self) -> impl Iterator<Item = &InheritedScopeValue> {
        let scope = match self.kind() {
            WidgetKind::LayoutBuilder { environment, .. } => environment.as_ref(),
            _ => None,
        };
        scope.into_iter().flat_map(InheritedScopeValue::values)
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn shared_environment_scope<T: Any>(value: Rc<T>, child: Self) -> Self {
        Self::scope_value(InheritedScopeValue::from_shared(value), child)
    }

    /// Gives a composition widget its own key slot without changing layout.
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn with_separate_identity(child: Self) -> Self {
        Self::from_kind(WidgetKind::LayoutBuilder {
            preview_layout: Default::default(),
            rebuild_when: None,
            builder: Rc::new({
                let child = child.clone();
                move |_, _| child.clone()
            }),
            environment: None,
            environment_boundary: false,
            revision: None,
            constraint_dependent: false,
            retained: None,
            static_child: Some(child),
            direction_requirement: None,
            #[cfg(debug_assertions)]
            build_source: None,
        })
    }

    /// True when this widget is a lookup-only ancestor boundary, not a
    /// hard inherited environment reset.
    #[must_use]
    pub fn is_lookup_boundary(&self) -> bool {
        matches!(
            self.kind(),
            WidgetKind::LayoutBuilder { environment: Some(scope), .. }
                if scope.value.is::<crate::environment::LookupBoundaryScope>()
        )
    }

    /// Creates a transparent retained node that prevents descendants from
    /// reading typed environments installed above it.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn environment_boundary(child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::LayoutBuilder {
                preview_layout: Default::default(),
                rebuild_when: None,
                builder: Rc::new({
                    let child = child.clone();
                    move |_, _| child.clone()
                }),
                environment: None,
                environment_boundary: true,
                revision: None,
                constraint_dependent: false,
                retained: None,
                static_child: Some(child),
                direction_requirement: None,
                #[cfg(debug_assertions)]
                build_source: None,
            },
            semantics: None,
        })
    }

    /// Creates a retained layout builder backed by an explicit local state
    /// revision.  A callback can increment `revision` and the next frame will
    /// rebuild only this builder's child, preserving the rest of the tree.
    /// This is the primitive used by uncontrolled controls such as checkbox,
    /// switch, toggle, and slider.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn stateful_layout_builder(
        revision: Rc<Cell<u64>>,
        builder: impl for<'a> Fn(&BuildContext<'a>, Constraints) -> Self + 'static,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::LayoutBuilder {
                preview_layout: Default::default(),
                rebuild_when: None,
                builder: Rc::new(builder),
                environment: None,
                environment_boundary: false,
                revision: Some(revision),
                constraint_dependent: true,
                retained: None,
                static_child: None,
                direction_requirement: None,
                #[cfg(debug_assertions)]
                build_source: None,
            },
            semantics: None,
        })
    }

    /// Creates a retained builder backed by an explicit local state revision
    /// that, unlike [`Widget::stateful_layout_builder`], ignores layout: its
    /// child is rebuilt when `revision` changes, when the descriptor is
    /// replaced, or when an inherited value it read through `context` changes,
    /// but never because the incoming constraints changed.
    #[must_use]
    /// A builder whose state, created by `init` on first build, survives
    /// descriptor updates at the same place in the tree (Flutter's
    /// `StatefulWidget`). The state receives the builder's revision: bumping
    /// it rebuilds. `constraint_dependent` builders also rebuild when their
    /// constraints change.
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn retained_builder<S: super::super::RetainedState>(
        init: impl Fn(Rc<Cell<u64>>) -> S + 'static,
        build: impl for<'a> Fn(&Rc<S>, &BuildContext<'a>, Constraints) -> Self + 'static,
        constraint_dependent: bool,
    ) -> Self {
        Self::retained_builder_with_direction_requirement(init, build, constraint_dependent, None)
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn retained_builder_with_direction_requirement<S: super::super::RetainedState>(
        init: impl Fn(Rc<Cell<u64>>) -> S + 'static,
        build: impl for<'a> Fn(&Rc<S>, &BuildContext<'a>, Constraints) -> Self + 'static,
        constraint_dependent: bool,
        direction_requirement: Option<&'static super::super::DirectionRequirement>,
    ) -> Self {
        let revision = Rc::new(Cell::new(0_u64));
        let slot = Rc::new(super::super::retained_state::RetainedSlot::new::<S>(
            revision.clone(),
        ));
        let builder_slot = slot.clone();
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::LayoutBuilder {
                preview_layout: Default::default(),
                rebuild_when: None,
                builder: Rc::new(move |context, constraints| {
                    let state = builder_slot.get_or_init(&init);
                    build(&state, context, constraints)
                }),
                environment: None,
                environment_boundary: false,
                revision: Some(revision),
                constraint_dependent,
                retained: Some(slot),
                static_child: None,
                direction_requirement,
                #[cfg(debug_assertions)]
                build_source: None,
            },
            semantics: None,
        })
    }

    pub(crate) fn with_retained_dry_size(
        self,
        measure: impl Fn(Constraints) -> Option<Size> + 'static,
    ) -> Self {
        let WidgetKind::LayoutBuilder {
            retained: Some(slot),
            constraint_dependent: false,
            ..
        } = self.kind()
        else {
            unreachable!("a retained dry measurement belongs to a constraint-independent builder");
        };
        slot.set_dry_size(measure);
        self
    }

    /// A retained builder whose descriptor may be cloned across independent
    /// mounts. The attached state is created at the element, not shared by
    /// the immutable descriptor. Its builder is not constraint dependent.
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn mount_scoped_builder<S: super::super::RetainedState>(
        init: impl Fn(Rc<Cell<u64>>) -> S + 'static,
        build: impl for<'a> Fn(&Rc<S>, &BuildContext<'a>) -> Self + 'static,
    ) -> Self {
        Self::mount_scoped_layout_builder(
            init,
            move |state, context, _| build(state, context),
            false,
        )
    }

    /// A mount-scoped builder that can also react to the current constraints.
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn mount_scoped_layout_builder<S: super::super::RetainedState>(
        init: impl Fn(Rc<Cell<u64>>) -> S + 'static,
        build: impl for<'a> Fn(&Rc<S>, &BuildContext<'a>, Constraints) -> Self + 'static,
        constraint_dependent: bool,
    ) -> Self {
        use super::super::{context::LayoutBuilderCallback, retained_state::RetainedSlot};
        let init = Rc::new(init);
        let build = Rc::new(build);
        let factory = Rc::new(move |slot: Rc<RetainedSlot>| -> Rc<LayoutBuilderCallback> {
            let init = init.clone();
            let build = build.clone();
            Rc::new(move |context, constraints| {
                let state = slot.get_or_init(|revision| init(revision));
                build(&state, context, constraints)
            })
        });
        let revision = Rc::new(Cell::new(0));
        let slot =
            Rc::new(RetainedSlot::new::<S>(revision.clone()).with_mount_factory(factory.clone()));
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::LayoutBuilder {
                preview_layout: Default::default(),
                rebuild_when: None,
                builder: factory(slot.clone()),
                environment: None,
                environment_boundary: false,
                revision: Some(revision),
                constraint_dependent,
                retained: Some(slot),
                static_child: None,
                direction_requirement: None,
                #[cfg(debug_assertions)]
                build_source: None,
            },
            semantics: None,
        })
    }

    pub(in crate::tree) fn instantiate_mount_scoped_builder(&self) -> Option<Self> {
        let WidgetKind::LayoutBuilder {
            retained: Some(template),
            ..
        } = self.kind()
        else {
            return None;
        };
        let (slot, instance) = template.mount_instance()?;
        let mut mounted = self.clone();
        let WidgetKind::LayoutBuilder {
            builder,
            revision,
            retained,
            ..
        } = mounted.kind_mut()
        else {
            unreachable!("mount-scoped state belongs to a builder");
        };
        *revision = Some(slot.revision());
        *builder = instance;
        *retained = Some(slot);
        Some(mounted)
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn stateful_builder(
        revision: Rc<Cell<u64>>,
        builder: impl for<'a> Fn(&BuildContext<'a>) -> Self + 'static,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::LayoutBuilder {
                preview_layout: Default::default(),
                rebuild_when: None,
                builder: Rc::new(move |context, _| builder(context)),
                environment: None,
                environment_boundary: false,
                revision: Some(revision),
                constraint_dependent: false,
                retained: None,
                static_child: None,
                direction_requirement: None,
                #[cfg(debug_assertions)]
                build_source: None,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn scroll_view(controller: ScrollController, child: Self) -> Self {
        Self::scroll_view_with_config(
            controller,
            child,
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
        )
    }

    /// Creates a retained viewport with its complete scroll policy.  The
    /// public `scroll_view` helper intentionally keeps its historical
    /// vertical/clamping defaults; scroll descriptors use this crate-local
    /// constructor so axis, reverse, and physics survive lowering.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn scroll_view_with_config(
        controller: ScrollController,
        child: Self,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
    ) -> Self {
        Self::scroll_view_with_options(
            controller,
            child,
            axis,
            reverse,
            physics,
            Clip::HardEdge,
            DragStartBehavior::Start,
            crate::gestures::HitTestBehavior::Opaque,
        )
    }

    /// [`Self::scroll_view_with_config`] with Flutter's `clipBehavior` and
    /// `dragStartBehavior` (defaults `Clip.hardEdge` and
    /// `DragStartBehavior.start`).
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors the Flutter ScrollView constructor parameters; a config struct would split the lowering path"
    )]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn scroll_view_with_options(
        controller: ScrollController,
        child: Self,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
        clip_behavior: Clip,
        drag_start_behavior: DragStartBehavior,
        hit_test_behavior: crate::gestures::HitTestBehavior,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Scroll {
                controller,
                restoration_id: None,
                primary_selection: crate::scrolling::PrimaryScrollSelection::Local,
                owns_scroll_position: false,
                axis,
                reverse,
                physics,
                increment_calculator: None,
                inherit_physics: None,
                keyboard_dismiss: None,
                clip_behavior,
                drag_start_behavior,
                hit_test_behavior,
                child,
            },
            semantics: None,
        })
    }
    /// Creates a raw scrollbar with explicit renderer-independent styling.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn raw_scrollbar_with_style(
        controller: ScrollController,
        style: RawScrollbarStyle,
        cursor: Option<crate::advanced_scrolling::ScrollbarCursor>,
        shape: Option<crate::advanced_scrolling::raw_scrollbar::ScrollbarThumbShape>,
        notification_snapshot: Option<
            crate::advanced_scrolling::raw_scrollbar::ScrollbarNotificationSnapshot,
        >,
        child: impl Into<Self>,
    ) -> Self {
        let child = child.into();
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::RawScrollbar {
                controller,
                style: Rc::new(style),
                cursor,
                shape,
                notification_snapshot,
                child,
            },
            semantics: None,
        })
    }

    /// Creates a retained list-wheel viewport from its focused model.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn list_wheel_viewport(viewport: ListWheelViewport<Self>) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::ListWheelViewport {
                config: Rc::new(viewport.into_retained_config()),
            },
            semantics: None,
        })
    }

    /// Creates a retained list-wheel scroll view from its focused model.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn list_wheel_scroll_view(view: ListWheelScrollView<Self>) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::ListWheelScrollView {
                config: Rc::new(view.into_retained_config()),
            },
            semantics: None,
        })
    }

    /// Creates a retained draggable sheet from its focused model.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn draggable_scrollable_sheet(sheet: DraggableScrollableSheet<Self>) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::DraggableScrollableSheet {
                config: Rc::new(sheet.into_retained_config()),
            },
            semantics: None,
        })
    }

    /// Creates an actuator wrapper which resets the nearest descendant sheets.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn draggable_scrollable_actuator(
        actuator: DraggableScrollableActuator,
        child: impl Into<Self>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::DraggableScrollableActuator {
                actuator,
                child: child.into(),
            },
            semantics: None,
        })
    }

    /// Creates a retained two-dimensional viewport from its focused model.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn two_dimensional_viewport(viewport: TwoDimensionalViewport<Self>) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::TwoDimensionalViewport {
                config: Rc::new(viewport.into_retained_config()),
            },
            semantics: None,
        })
    }

    /// Creates a retained two-dimensional scroll view from its focused model.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn two_dimensional_scroll_view(view: TwoDimensionalScrollView<Self>) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::TwoDimensionalScrollView {
                config: Rc::new(view.into_retained_config()),
            },
            semantics: None,
        })
    }
    /// Keeps this flow child at the leading edge of `controller`'s viewport
    /// once it reaches that edge. Consecutive persistent headers push their
    /// predecessors away instead of visually overlapping them.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn persistent_header(controller: ScrollController, child: Self) -> Self {
        Self::persistent_header_with_config(controller, child, Axis::Vertical, false, true)
    }
    /// Creates a persistent header with the axis and direction of its sliver
    /// viewport.  The plain helper retains the historical vertical defaults;
    /// sliver descriptors use this configured form during lowering.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn persistent_header_with_config(
        controller: ScrollController,
        child: Self,
        axis: Axis,
        reverse: bool,
        pinned: bool,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::PersistentHeader {
                controller,
                axis,
                reverse,
                pinned,
                child,
            },
            semantics: None,
        })
    }

    /// Creates a retained notification-listener wrapper. The wrapper has no
    /// visual effect; the tree installs the callback on descendant scroll
    /// positions after those positions are mounted.
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn notification_listener(
        callback: Option<Rc<dyn Fn(ScrollNotification) -> bool>>,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::NotificationListener { callback, child },
            semantics: None,
        })
    }

    /// Creates a retained sliver viewport. Sliver children are materialized by
    /// the viewport delegate during layout, so they are not represented as a
    /// declarative `Column` child list.
    #[expect(
        clippy::too_many_arguments,
        reason = "ten Flutter viewport parameters are lowered together; grouping them would only move the list"
    )]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn sliver_viewport_with_delegate_options(
        controller: ScrollController,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
        cache_extent: f32,
        shrink_wrap: bool,
        clip_behavior: Clip,
        drag_start_behavior: DragStartBehavior,
        hit_test_behavior: crate::gestures::HitTestBehavior,
        delegate: Rc<dyn SliverViewportDelegate>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::SliverViewport {
                config: Rc::new(SliverViewportConfig {
                    controller,
                    retained_scroll_origin: Default::default(),
                    primary_selection: Default::default(),
                    uses_primary_scope: false,
                    primary_delegate: None,
                    preserve_scroll_position_on_rebuild: false,
                    start_fresh_scroll_position: false,
                    restoration_id: None,
                    restoration_bucket: None,
                    axis,
                    reverse,
                    cross_axis_direction: None,
                    text_direction: None,
                    safe_insets: EdgeInsets::ZERO,
                    media_axis_padding: Default::default(),
                    axis_resolution: Default::default(),
                    physics,
                    increment_calculator: None,
                    cache_extent: crate::ScrollCacheExtent::pixels(cache_extent.max(0.)),
                    evict_outside_cache: false,
                    shrink_wrap,
                    clip_behavior,
                    drag_start_behavior,
                    hit_test_behavior,
                    paint_order: Default::default(),
                    delegate,
                    child_layout_observer: None,
                    semantic_child_count: None,
                    semantic_indices_skip_separators: false,
                    inherit_physics: None,
                    default_always_scrollable: false,
                    keyboard_dismissal: Default::default(),
                    behavior: Default::default(),
                }),
            },
            semantics: None,
        })
    }
    pub(crate) fn with_sliver_cross_axis_direction(
        mut self,
        direction: Option<AxisDirection>,
    ) -> Self {
        if direction.is_some()
            && let WidgetKind::SliverViewport { config } = self.kind_mut()
        {
            Rc::make_mut(config).cross_axis_direction = direction;
        }
        self
    }

    pub(crate) fn with_sliver_restoration_id(
        mut self,
        restoration_id: Option<incular_core::RestorationKey>,
    ) -> Self {
        if restoration_id.is_some()
            && let WidgetKind::SliverViewport { config } = self.kind_mut()
        {
            Rc::make_mut(config).restoration_id = restoration_id;
        }
        self
    }

    pub(crate) fn with_sliver_keyboard_dismissal(
        mut self,
        policy: Option<crate::ScrollViewKeyboardDismissBehavior>,
    ) -> Self {
        use crate::scrolling::SliverKeyboardDismissal;
        if let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).keyboard_dismissal = policy.map_or(
                SliverKeyboardDismissal::Inherited,
                SliverKeyboardDismissal::Explicit,
            );
        }
        self
    }

    pub(crate) fn with_scroll_increment_calculator(
        mut self,
        calculator: Option<crate::ScrollIncrementCalculator>,
    ) -> Self {
        if calculator.is_some() {
            match self.kind_mut() {
                WidgetKind::Scroll {
                    increment_calculator,
                    ..
                } => *increment_calculator = calculator,
                WidgetKind::SliverViewport { config } => {
                    Rc::make_mut(config).increment_calculator = calculator;
                }
                _ => {}
            }
        }
        self
    }

    pub(crate) fn with_sliver_semantic_child_count(mut self, count: Option<usize>) -> Self {
        if let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).semantic_child_count = count;
        }
        self
    }

    pub(crate) fn with_sliver_child_layout_observer(
        mut self,
        observer: Option<Rc<dyn crate::SliverChildDelegate>>,
    ) -> Self {
        if observer.is_some()
            && let WidgetKind::SliverViewport { config } = self.kind_mut()
        {
            Rc::make_mut(config).child_layout_observer = observer;
        }
        self
    }

    pub(crate) fn with_ambient_sliver_media_padding(mut self, enabled: bool) -> Self {
        if enabled && let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).media_axis_padding = crate::scrolling::MediaAxisPadding::Missing;
        }
        self
    }

    pub(crate) fn with_sliver_default_scrollability(mut self, always_scrollable: bool) -> Self {
        if always_scrollable && let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).default_always_scrollable = true;
        }
        self
    }

    pub(crate) fn with_sliver_primary_selection(
        mut self,
        selection: crate::scrolling::PrimaryScrollSelection,
    ) -> Self {
        if let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).primary_selection = selection;
        }
        self
    }

    pub(crate) fn with_sliver_separated_semantics(mut self, separated: bool) -> Self {
        if separated && let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).semantic_indices_skip_separators = true;
        }
        self
    }

    pub(crate) fn with_exact_sliver_cache_window(mut self) -> Self {
        if let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).evict_outside_cache = true;
        }
        self
    }

    pub(crate) fn with_ambient_sliver_axis(mut self) -> Self {
        if let WidgetKind::SliverViewport { config } = self.kind_mut()
            && config.axis == Axis::Horizontal
        {
            Rc::make_mut(config).axis_resolution =
                crate::scrolling::SliverAxisResolution::Inherited;
        }
        self
    }

    pub(crate) fn with_sliver_cache_extent(
        mut self,
        cache_extent: crate::ScrollCacheExtent,
    ) -> Self {
        if let WidgetKind::SliverViewport { config } = self.kind_mut() {
            Rc::make_mut(config).cache_extent = cache_extent;
        }
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn translate(controller: TranslationController, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Translate { controller, child },
            semantics: None,
        })
    }
    /// Applies an arbitrary affine transform after layout, with a center
    /// pivot unless the caller supplies an origin.
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn transform_optional(
        transform: crate::Property<CoreTransform>,
        origin: Option<Offset>,
        child: Option<Self>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Transform {
                transform,
                source_matrix: None,
                origin: origin.map(Offset::finite_or_zero),
                alignment: None,
                fraction: None,
                transform_hit_tests: true,
                slot: None,
                filter_quality: None,
                child,
            },
            semantics: None,
        })
    }
    /// Applies a child-size fractional translation after layout, retaining
    /// the fraction and hit-test policy instead of freezing pixels at
    /// conversion time, when the child size is not yet known.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn fractional_translation(
        fraction: Offset,
        transform_hit_tests: bool,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Transform {
                transform: CoreTransform::IDENTITY.into(),
                source_matrix: None,
                origin: None,
                alignment: None,
                fraction: Some(fraction),
                transform_hit_tests,
                slot: None,
                filter_quality: None,
                child: Some(child),
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn fitted_box(
        fit: ImageFit,
        alignment: crate::AlignmentGeometry,
        clip_behavior: Clip,
        child: Option<Self>,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::FittedBox {
                fit,
                alignment,
                clip_behavior,
                child,
            },
            semantics: None,
        })
    }
    /// A compositor-only transform whose parts follow `controller`.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn controlled_affine(controller: AffineController, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Affine { controller, child },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn controlled_scale(controller: ScaleController, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Scale {
                controller,
                origin: None,
                filter_quality: None,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn controlled_rotation(controller: RotationController, child: Self) -> Self {
        Self::controlled_rotation_with_alignment(controller, None, child)
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn controlled_rotation_with_alignment(
        controller: RotationController,
        alignment: Option<Alignment>,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Rotation {
                controller,
                origin: None,
                alignment,
                filter_quality: None,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn opacity(alpha: impl Into<crate::Property<f32>>, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Opacity {
                alpha: alpha.into().project(normalize_opacity),
                controller: None,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn controlled_opacity(controller: OpacityController, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Opacity {
                alpha: controller.opacity().into(),
                controller: Some(controller),
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn blur(sigma: f32, child: Self) -> Self {
        Self::blur_stage(
            sigma,
            sigma,
            None,
            incular_rendering::TileMode::Decal,
            None,
            true,
            child,
        )
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn asymmetric_blur(sigma_x: f32, sigma_y: f32, child: Self) -> Self {
        Self::blur_stage(
            sigma_x,
            sigma_y,
            None,
            incular_rendering::TileMode::Decal,
            None,
            true,
            child,
        )
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn controlled_blur(controller: BlurController, child: Self) -> Self {
        let sigma = controller.sigma();
        Self::blur_stage(
            sigma,
            sigma,
            Some(controller),
            incular_rendering::TileMode::Decal,
            None,
            true,
            child,
        )
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn tight_picture(size: Size, display_list: DisplayList, bounds: Rect) -> Self {
        Self::from_kind(WidgetKind::CustomPaint {
            size: Some(size),
            drawing: Some(Rc::new(crate::painting_effects::FixedDrawing {
                list: display_list,
                bounds: Some(bounds),
            })),
            painter: None,
            foreground_painter: None,
            children: smallvec::SmallVec::new(),
            child: None,
        })
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn shadow_mask_blur(
        sigma: f32,
        profile: incular_rendering::BlurProfile,
        child: Self,
    ) -> Self {
        Self::blur_stage_with_profile(
            [sigma; 2],
            None,
            profile,
            incular_rendering::TileMode::Decal,
            None,
            true,
            child,
        )
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn blur_stage(
        sigma_x: f32,
        sigma_y: f32,
        controller: Option<BlurController>,
        tile_mode: incular_rendering::TileMode,
        sample_bounds: Option<Rect>,
        enabled: bool,
        child: Self,
    ) -> Self {
        Self::blur_stage_with_profile(
            [sigma_x, sigma_y],
            controller,
            incular_rendering::BlurProfile::Gaussian,
            tile_mode,
            sample_bounds,
            enabled,
            child,
        )
    }

    pub(crate) fn blur_stage_with_profile(
        [sigma_x, sigma_y]: [f32; 2],
        controller: Option<BlurController>,
        profile: incular_rendering::BlurProfile,
        tile_mode: incular_rendering::TileMode,
        sample_bounds: Option<Rect>,
        enabled: bool,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Blur {
                sigma_x: normalize_sigma(sigma_x),
                sigma_y: normalize_sigma(sigma_y),
                controller,
                profile,
                tile_mode,
                sample_bounds,
                enabled,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn drop_shadow(offset: Offset, sigma: f32, color: Color, child: Self) -> Self {
        Self::drop_shadow_with_mode(offset, sigma, color, false, child)
    }
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn drop_shadow_with_mode(
        offset: Offset,
        sigma: f32,
        color: Color,
        shadow_only: bool,
        child: Self,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::DropShadow {
                offset: Offset::finite_or_zero(offset),
                sigma_x: normalize_sigma(sigma),
                sigma_y: normalize_sigma(sigma),
                color,
                shadow_only,
                controller: None,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn controlled_drop_shadow(controller: DropShadowController, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::DropShadow {
                offset: controller.offset(),
                sigma_x: controller.sigma(),
                sigma_y: controller.sigma(),
                color: controller.color(),
                shadow_only: false,
                controller: Some(controller),
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn color_filtered(filter: ColorFilter, child: Self) -> Self {
        Self::color_filtered_with_child(filter, None, Some(child))
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn color_filtered_with_child(
        filter: ColorFilter,
        controller: Option<ColorFilterController>,
        child: Option<Self>,
    ) -> Self {
        Self::configured_color_filter(filter, controller, child, false)
    }
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn source_color_filter(filter: ColorFilter, child: Self) -> Self {
        Self::configured_color_filter(filter, None, Some(child), true)
    }
    #[cfg_attr(debug_assertions, track_caller)]
    fn configured_color_filter(
        filter: ColorFilter,
        controller: Option<ColorFilterController>,
        child: Option<Self>,
        source_bounded: bool,
    ) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::ColorFiltered {
                filter: Box::new(filter),
                source_bounded,
                controller,
                child,
            },
            semantics: None,
        })
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn color_matrix(filter: ColorFilter, child: Self) -> Self {
        Self::color_filtered(filter, child)
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn controlled_color_filtered(controller: ColorFilterController, child: Self) -> Self {
        Self::color_filtered_with_child(controller.filter(), Some(controller), Some(child))
    }
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn blend(mode: BlendMode, child: Self) -> Self {
        Self::from_node(WidgetNode {
            key: None,
            kind: WidgetKind::Blend { mode, child },
            semantics: None,
        })
    }
    /// Returns a typed layout error instead of building invalid geometry.
    #[doc(hidden)]
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn layout_configuration_failure(widget: &'static str, reason: &'static str) -> Self {
        let failure = crate::tree::context::LayoutConfigurationFailure::Message { widget, reason };
        Self::environment_scope(failure, crate::SizedBox::shrink().into())
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub(crate) fn layout_diagnostic_failure(error: incular_core::FlutterError) -> Self {
        let failure = crate::tree::context::LayoutConfigurationFailure::Diagnostic(error);
        Self::environment_scope(failure, crate::SizedBox::shrink().into())
    }

    /// Detects a statically known Positioned root for overlay sizing.
    /// Ordinary transparent scopes preserve the child's parent data.
    #[doc(hidden)]
    #[must_use]
    pub fn has_stack_position(&self) -> bool {
        let mut widget = self;
        loop {
            match widget.kind() {
                WidgetKind::Positioned {
                    left,
                    top,
                    right,
                    bottom,
                    width,
                    height,
                    ..
                } => {
                    return left.is_some()
                        || top.is_some()
                        || right.is_some()
                        || bottom.is_some()
                        || width.is_some()
                        || height.is_some();
                }
                WidgetKind::LayoutBuilder {
                    static_child: Some(child),
                    ..
                } => widget = child,
                _ => return false,
            }
        }
    }

    /// Sets this widget's retained identity. Typed value keys compare their
    /// concrete value type as well as the value; a string and a typed
    /// `String` key share the same identity.
    ///
    /// ```
    /// use incular_widgets::{SizedBox, ValueKey, Widget};
    /// let _ = Widget::from(SizedBox::square(20.0)).with_key(ValueKey::new(3_i32));
    /// ```
    ///
    /// Value types used as keys must have reflexive equality and a compatible
    /// hash. Raw floating-point values do not satisfy that contract:
    ///
    /// ```compile_fail,E0277
    /// use incular_widgets::{SizedBox, ValueKey, Widget};
    /// let _ = Widget::from(SizedBox::square(20.0)).with_key(ValueKey::new(f64::NAN));
    /// ```
    #[must_use]
    pub fn with_key(mut self, key: impl Into<Key>) -> Self {
        self.set_key(Some(key.into()));
        self
    }
    /// Overrides the accessible label contributed by this meaningful widget.
    #[must_use]
    pub fn accessibility_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_properties_mut().label = Some(label.into());
        self
    }
    /// Adds a screen-reader description without changing visible text.
    #[must_use]
    pub fn accessibility_description(mut self, description: impl Into<String>) -> Self {
        self.semantic_properties_mut().description = Some(description.into());
        self
    }
    pub(crate) fn has_explicit_semantics(&self) -> bool {
        self.semantic_properties().explicit.is_some()
    }

    /// Supplies explicit Incular semantic metadata for this visual widget.
    /// This is useful for icon-only controls, meaningful images, headings,
    /// dialogs, and custom-painted controls; it never exposes native adapter
    /// types to application code.
    #[must_use]
    pub fn semantics(mut self, semantics: ExplicitSemantics) -> Self {
        self.semantic_properties_mut().explicit = Some(Box::new(semantics));
        self
    }
    /// Flutter's `alwaysIncludeSemantics` for an opacity widget. By default a
    /// zero-alpha opacity hides its child's semantics, as Flutter does.
    #[must_use]
    pub fn always_include_semantics(mut self, include: bool) -> Self {
        self.semantic_properties_mut().always_include_semantics = include;
        self
    }
    pub(crate) fn with_blocked_semantic_user_actions(mut self) -> Self {
        self.semantic_properties_mut().block_user_actions = true;
        self
    }

    pub(crate) fn excludes_semantics_subtree(&self) -> bool {
        self.semantic_properties().hidden
    }

    /// Excludes this widget and its implementation-detail subtree from semantics.
    #[must_use]
    pub fn exclude_semantics(mut self) -> Self {
        self.semantic_properties_mut().hidden = true;
        self
    }
    /// Merges meaningful descendants into one logical accessible node. The
    /// widget itself must have explicit semantics or a meaningful built-in
    /// role; descendants are not exposed separately.
    #[must_use]
    pub fn merge_semantics(mut self) -> Self {
        self.semantic_properties_mut().merge_descendants = true;
        self
    }
    /// Orders a navigator's barrier after the dialog in semantic traversal,
    /// without changing the barrier's paint order or what it blocks.
    #[doc(hidden)]
    #[must_use]
    pub fn with_navigation_barrier_after_content(mut self) -> Self {
        self.semantic_properties_mut()
            .navigation_barrier_after_content = true;
        self
    }

    pub(crate) fn blocks_preceding_semantic_siblings(&self) -> bool {
        self.semantic_properties().block_previous_siblings
    }

    /// Suppresses preceding semantic siblings at this stacking level. Use it
    /// for a modal/dialog region so screen-reader traversal cannot fall through
    /// to visual content behind the active modal.
    #[must_use]
    pub fn block_semantics(mut self) -> Self {
        self.semantic_properties_mut().block_previous_siblings = true;
        self
    }
    #[must_use]
    pub fn key(&self) -> Option<&Key> {
        self.node().key.as_ref()
    }
    /// Stable diagnostic name for the concrete widget represented by this
    /// opaque transport value.
    ///
    /// This intentionally exposes no layout/render taxonomy or payload data.
    #[must_use]
    pub fn debug_type_name(&self) -> &'static str {
        self.type_().name()
    }
    pub(crate) fn with_container_diagnostic_identity(mut self) -> Self {
        Rc::make_mut(&mut self.node).is_container = true;
        self
    }

    pub(super) fn is_container_descriptor(&self) -> bool {
        self.node.is_container
    }

    pub(crate) fn with_raw_keyboard_listener(mut self) -> Self {
        Rc::make_mut(&mut self.node).is_raw_keyboard_listener = true;
        self
    }

    pub(in crate::tree) fn is_raw_keyboard_listener(&self) -> bool {
        self.node.is_raw_keyboard_listener
    }

    /// Name of the public descriptor used in ancestor-query diagnostics.
    #[doc(hidden)]
    #[must_use]
    pub fn ancestry_diagnostic_name(&self) -> &'static str {
        if self.is_container_descriptor() {
            return "Container";
        }
        if self.is_lookup_boundary() {
            return "LookupBoundary";
        }
        if let WidgetKind::LayoutBuilder {
            constraint_dependent: false,
            retained: None,
            static_child: None,
            environment: None,
            ..
        } = self.kind()
        {
            return "Builder";
        }
        self.debug_type_name()
    }

    /// Flutter's `Widget.canUpdate`: the same widget type and key, so an
    /// element can take the other descriptor.
    pub(crate) fn can_update(&self, other: &Self) -> bool {
        self.has_same_type(other) && self.key() == other.key()
    }
    /// Whether both are the same kind of widget. Builders share one kind, so
    /// those that are a widget type of their own also compare that: like two
    /// Dart widget classes, they never share an element.
    pub(in crate::tree) fn has_same_type(&self, other: &Self) -> bool {
        let kind = self.type_();
        kind == other.type_()
            && (kind != WidgetType::LayoutBuilder
                || self.own_widget_type() == other.own_widget_type())
    }
    fn own_widget_type(&self) -> Option<std::any::TypeId> {
        match self.kind() {
            WidgetKind::LayoutBuilder {
                retained: Some(slot),
                ..
            } => slot.own_widget_type(),
            _ => None,
        }
    }
    pub(in crate::tree) fn type_(&self) -> WidgetType {
        let cache = &self.node.widget_type;
        cache.get().unwrap_or_else(|| {
            // A group registers its fields from its mount to its disposal, so
            // it never shares an element with another scope.
            let widget_type = if self.autofill_action().is_some() {
                WidgetType::AutofillGroup
            } else {
                self.kind().structure().widget_type
            };
            cache.set(Some(widget_type));
            widget_type
        })
    }
    /// Shallow child view for reconciliation. Deep per-child clones were the
    /// measured allocation fire on wide trees (Task 15); reconciliation only
    /// needs references because cloning happens once per *created* element.
    pub(in crate::tree) fn children_refs(&self) -> WidgetChildren<'_> {
        self.kind().structure().children
    }
}

impl RawScrollbar {
    /// Lowers this stateful scrollbar model into a retained widget overlay.
    #[must_use]
    pub fn into_widget(self, child: impl Into<Widget>) -> Widget {
        self.into_widget_with_source(
            child.into(),
            crate::advanced_scrolling::raw_scrollbar::ScrollbarControllerSource::Explicit,
        )
    }

    /// Creates a retained bar that looks up its viewport's primary
    /// controller instead of taking an explicit controller.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn using_primary_controller(style: RawScrollbarStyle, child: impl Into<Widget>) -> Widget {
        use crate::advanced_scrolling::raw_scrollbar::ScrollbarControllerSource;

        let child = child.into();
        let fallback = ScrollController::new();
        crate::Builder::new(move |context| {
            let (controller, source) = match crate::PrimaryScrollController::maybe_of(context) {
                Some(controller) => (controller, ScrollbarControllerSource::Primary),
                None => (fallback.clone(), ScrollbarControllerSource::MissingPrimary),
            };
            let mut bar = Self::new(controller);
            bar.set_style(style);
            bar.into_widget_with_source(child.clone(), source)
        })
        .into()
    }

    fn into_widget_with_source(
        self,
        child: Widget,
        source: crate::advanced_scrolling::raw_scrollbar::ScrollbarControllerSource,
    ) -> Widget {
        let controller = self.controller();
        let predicate = self.notification_predicate_callback();
        let snapshot = (predicate.is_some() || cfg!(debug_assertions)).then(|| {
            crate::advanced_scrolling::raw_scrollbar::ScrollbarNotificationSnapshot::new(
                predicate.is_some(),
                source,
            )
        });
        let scrollbar = Widget::raw_scrollbar_with_style(
            controller.clone(),
            self.style(),
            self.cursor_resolver(),
            self.thumb_shape(),
            snapshot.clone(),
            child,
        );
        if let (Some(predicate), Some(snapshot)) = (predicate, snapshot) {
            crate::NotificationListener::new(scrollbar)
                .on_notification(move |notification| {
                    snapshot.accept(&controller, &predicate, notification);
                    false
                })
                .into()
        } else {
            scrollbar
        }
    }

    /// Alias for [`Self::into_widget`] with Flutter-style wrapper wording.
    #[must_use]
    pub fn with_child(self, child: impl Into<Widget>) -> Widget {
        self.into_widget(child)
    }
}

impl From<RawScrollbar> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RawScrollbar) -> Self {
        value.into_widget(Widget::box_(Size::ZERO, Color::TRANSPARENT))
    }
}

impl From<ListWheelViewport<Widget>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ListWheelViewport<Widget>) -> Self {
        Widget::list_wheel_viewport(value)
    }
}

impl From<ListWheelScrollView<Widget>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ListWheelScrollView<Widget>) -> Self {
        Widget::list_wheel_scroll_view(value)
    }
}

impl From<DraggableScrollableSheet<Widget>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DraggableScrollableSheet<Widget>) -> Self {
        Widget::draggable_scrollable_sheet(value)
    }
}

impl DraggableScrollableActuator {
    /// Lowers this reset channel into a transparent retained wrapper.
    #[must_use]
    pub fn with_child(self, child: impl Into<Widget>) -> Widget {
        Widget::draggable_scrollable_actuator(self, child)
    }
}

impl From<DraggableScrollableActuator> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: DraggableScrollableActuator) -> Self {
        value.with_child(Widget::box_(Size::ZERO, Color::TRANSPARENT))
    }
}

impl From<TwoDimensionalViewport<Widget>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: TwoDimensionalViewport<Widget>) -> Self {
        Widget::two_dimensional_viewport(value)
    }
}

impl From<TwoDimensionalScrollView<Widget>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: TwoDimensionalScrollView<Widget>) -> Self {
        Widget::two_dimensional_scroll_view(value)
    }
}

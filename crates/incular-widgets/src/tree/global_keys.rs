//! Tree-wide [`GlobalKey`] identity: moving a keyed element to a new parent.
//!
//! Flutter's `Element._retakeInactiveElement` vocabulary: a global-keyed
//! element removed from one parent is parked
//! instead of unmounted, a mount of the same key under another parent takes
//! the parked (or still attached) element over, and whatever is still
//! parked when the layout pass ends is unmounted. Layout ends the window
//! because builders materialize their children during layout, so a move
//! into or out of a builder spans both phases.

use super::*;

/// A retained transition reported for an already mounted global key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalKeyLifecyclePhase {
    Deactivated,
    Adopted,
    Discarded,
}

/// The retained identity and element involved in a global-key transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalKeyLifecycleEvent {
    pub phase: GlobalKeyLifecyclePhase,
    pub key: GlobalKey,
    pub element: ElementId,
}

impl std::fmt::Display for GlobalKeyLifecycleEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.phase {
            GlobalKeyLifecyclePhase::Deactivated => {
                write!(f, "Deactivated {:?} ({:?}).", self.element, self.key)
            }
            GlobalKeyLifecyclePhase::Adopted => {
                write!(f, "Adopted {:?} ({:?}).", self.element, self.key)
            }
            GlobalKeyLifecyclePhase::Discarded => {
                write!(
                    f,
                    "Discarding {:?} ({:?}) from inactive elements list.",
                    self.element, self.key
                )
            }
        }
    }
}

/// A bounded drain of observed transitions. Events contain only copyable
/// identities, so tracing never keeps a widget or its object key alive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalKeyLifecycleTrace {
    pub events: Vec<GlobalKeyLifecycleEvent>,
    pub dropped: usize,
}

#[derive(Default)]
pub(super) struct GlobalKeyRegistry {
    /// The element that currently owns each global key.
    elements: FastHashMap<GlobalKey, ElementId>,
    /// Detached global-keyed subtrees waiting to be taken over.
    pub(super) parked: Vec<ElementId>,
    /// Keys an element was updated, moved or mounted for in the running
    /// reconciliation; a second claim is a duplicate.
    claimed: FastHashSet<GlobalKey>,
    /// Nesting of reconciliation entry points; claims reset at zero.
    depth: u32,
    trace: Option<Box<GlobalKeyLifecycleTrace>>,
}

fn global_key(widget: &Widget) -> Option<GlobalKey> {
    widget.key().and_then(Key::global_identity)
}

impl WidgetTree {
    /// Number of registered global keys in this tree. Local aliases on
    /// viewport wrappers do not add a second registration.
    #[must_use]
    pub fn global_key_count(&self) -> usize {
        self.global_keys.elements.len()
    }

    pub(crate) fn mounted_state_for_global_key<T: 'static>(
        &self,
        key: GlobalKey,
    ) -> Option<crate::MountedState<T>> {
        let id = *self.global_keys.elements.get(&key)?;
        self.elements.get(id.0)?.widget.mounted_state()
    }

    /// Enables or disables collection of global-key lifecycle transitions.
    /// Collection is off by default and holds at most 256 events per drain.
    pub fn set_global_key_lifecycle_tracing(&mut self, enabled: bool) -> bool {
        if self.global_key_lifecycle_tracing_enabled() == enabled {
            return false;
        }
        self.global_keys.trace = enabled.then(|| Box::new(GlobalKeyLifecycleTrace::default()));
        true
    }

    #[must_use]
    pub fn global_key_lifecycle_tracing_enabled(&self) -> bool {
        self.global_keys.trace.is_some()
    }

    /// Drains the current trace without disabling collection.
    #[must_use]
    pub fn take_global_key_lifecycle_trace(&mut self) -> GlobalKeyLifecycleTrace {
        self.global_keys
            .trace
            .as_deref_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    fn report_global_key_lifecycle(&mut self, element: ElementId, phase: GlobalKeyLifecyclePhase) {
        let Some(trace) = self.global_keys.trace.as_deref_mut() else {
            return;
        };
        let Some(key) = self
            .elements
            .get(element.0)
            .and_then(|element| global_key(&element.widget))
        else {
            return;
        };
        if trace.events.len() == 256 {
            trace.dropped = trace.dropped.saturating_add(1);
            return;
        }
        trace.events.push(GlobalKeyLifecycleEvent {
            phase,
            key,
            element,
        });
    }

    /// Runs one reconciliation entry point. Claims live until the outermost
    /// one returns.
    pub(super) fn with_global_key_transaction<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        self.global_keys.depth += 1;
        let result = run(self);
        self.global_keys.depth -= 1;
        if self.global_keys.depth == 0 {
            self.global_keys.claimed.clear();
        }
        result
    }

    /// A viewport rebuilds its old cache and then reconciles its new
    /// layout window. The same live element can be updated in both phases.
    /// Validate each phase's claims independently, keeping outer claims
    /// and the live registry intact.
    pub(super) fn with_pre_layout_key_claims<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        let outer_claims = self.global_keys.claimed.clone();
        let result = run(self);
        self.global_keys.claimed = outer_claims;
        result
    }

    /// Claims `widget`'s global key for the running reconciliation.
    pub(super) fn claim_global_key(&mut self, widget: &Widget) -> Result<(), TreeError> {
        let Some(key) = global_key(widget) else {
            return Ok(());
        };
        if self.global_keys.depth > 0 && !self.global_keys.claimed.insert(key) {
            return Err(TreeError::DuplicateGlobalKey {
                key: widget.key().expect("global widget key").clone(),
                parents: None,
            });
        }
        Ok(())
    }

    pub(super) fn register_global_key(&mut self, id: ElementId, widget: &Widget) {
        if let Some(key) = global_key(widget) {
            self.global_keys.elements.insert(key, id);
        }
    }

    pub(super) fn unregister_global_key(&mut self, id: ElementId, widget: &Widget) {
        if let Some(key) = global_key(widget)
            && self.global_keys.elements.get(&key) == Some(&id)
        {
            self.global_keys.elements.remove(&key);
        }
    }

    /// Whether `id` is the element registered under `widget`'s global key.
    fn owns_global_key(&self, id: ElementId, widget: &Widget) -> bool {
        global_key(widget).is_some_and(|key| self.global_keys.elements.get(&key) == Some(&id))
    }

    pub(super) fn previous_descendant_layout_size(
        &self,
        ancestor: ElementId,
        key: GlobalKey,
    ) -> Option<Size> {
        let id = *self.global_keys.elements.get(&key)?;
        if id == ancestor || !self.is_inclusive_ancestor(ancestor, id) {
            return None;
        }
        self.element_layout_size(id)
    }

    pub(super) fn is_inclusive_ancestor(&self, ancestor: ElementId, mut id: ElementId) -> bool {
        loop {
            if id == ancestor {
                return true;
            }
            match self.elements.get(id.0).and_then(|element| element.parent) {
                Some(parent) => id = parent,
                None => return false,
            }
        }
    }

    /// Removes the physical parent link without ending the mounted lifetime.
    pub(super) fn detach_element_parent_link(&mut self, id: ElementId) -> bool {
        let Some(parent) = self.elements.get(id.0).and_then(|element| element.parent) else {
            return false;
        };
        let parent_render = {
            let element = self.element_live_mut(parent, "global key parent must remain live");
            if let Some(position) = element.children.iter().position(|child| *child == id) {
                let count = element.children.len();
                element.children.remove(position);
                // Dynamic parents keep per-child records parallel to
                // `children`.
                if let Some(scrolling) = element.scrolling_state.as_mut() {
                    if scrolling.sliver_child_ids.len() == count {
                        scrolling.remove_sliver_child_id(position);
                    }
                    if scrolling.sliver_child_semantic_indices.len() == count {
                        scrolling.sliver_child_semantic_indices.remove(position);
                    }
                    if scrolling.advanced_child_keys.len() == count {
                        scrolling.advanced_child_keys.remove(position);
                    }
                }
            }
            element.reset_layout_builder_state();
            element.render
        };
        self.sync_render_children(parent);
        self.mark_render_dirty(parent_render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        self.element_live_mut(id, "detached element must remain live")
            .parent = None;
        // Listeners reach the scroll views below them by ancestry. Mounting
        // or removing either one refreshes them; a move does neither.
        self.tracked.notification_subscriptions_dirty = true;
        #[cfg(debug_assertions)]
        self.build_invalidation.set_parent(id, None);
        true
    }

    fn detach_from_parent(&mut self, id: ElementId) {
        if !self.detach_element_parent_link(id) {
            self.global_keys.parked.retain(|parked| *parked != id);
            return;
        }
        self.report_global_key_lifecycle(id, GlobalKeyLifecyclePhase::Deactivated);
        // A moved global subtree detaches as a unit. A state that travels
        // inside the subtree observes the same temporary detachment.
        let mut work = vec![id];
        while let Some(next) = work.pop() {
            let Some(element) = self.elements.get(next.0) else {
                continue;
            };
            if let WidgetKind::LayoutBuilder {
                retained: Some(slot),
                ..
            } = element.widget.kind()
            {
                slot.change_attachment(false);
            }
            work.extend(element.children.iter().rev().copied());
        }
    }

    pub(super) fn clear_render_parent(&mut self, id: ElementId) {
        let render = self
            .element_live(id, "global key element must remain live")
            .render;
        let node = self.render_live_mut(render, "global key render must remain live");
        let left_hidden_scope = node.sliver_scope_hides_paint();
        node.parent = None;
        node.parked = false;
        node.sliver_cache_only = false;
        node.parent_sliver_layers = None;
        self.end_marked_path(render);
        // Placement is parent data, not part of the retained widget. Clear
        // it in both coordinate readers and the compositor before adoption;
        // otherwise a measurement or hit before the next layout sees the
        // previous parent's inset in the new branch.
        let (layer, moved) =
            self.place_render(render, Offset::ZERO, "global key render must remain live");
        if moved {
            self.compositor
                .update_transform(layer, CoreTransform::IDENTITY);
        }
        if left_hidden_scope {
            // The new parent must inherit this child's deferred paint.
            self.resume_parked_paint(render);
        }
    }

    /// A builder cannot take a key from a clean, attached branch.
    /// An enclosing static replacement checks its declarations separately.
    /// For independent builders in the same layout, an old branch with
    /// pending work can still relinquish the key.
    pub(super) fn check_generated_global_key_claim(
        &self,
        scope: ElementId,
        identity: GlobalKey,
        incoming_parent: Option<&Widget>,
    ) -> Result<(), TreeError> {
        let Some(&existing) = self.global_keys.elements.get(&identity) else {
            return Ok(());
        };
        if scope != existing && self.is_inclusive_ancestor(scope, existing) {
            return Ok(());
        }
        if self.awaiting_global_reattachment(existing) {
            return Ok(());
        }
        let Some(element) = self.elements.get(existing.0) else {
            return Ok(());
        };
        // An ancestor's own key can never move underneath itself.
        let mut source = if self.is_inclusive_ancestor(existing, scope) {
            None
        } else {
            element.parent
        };
        while let Some(owner) = source {
            let Some(owner) = self.elements.get(owner.0) else {
                break;
            };
            if let WidgetKind::LayoutBuilder { revision, .. } = owner.widget.kind()
                && (!owner.layout_builder_current()
                    || revision
                        .as_ref()
                        .is_some_and(|revision| revision.get() != owner.layout_builder_revision()))
            {
                return Ok(());
            }
            source = owner.parent;
        }
        let source_parent = element
            .parent
            .and_then(|owner| self.elements.get(owner.0))
            .map(|owner| &owner.widget);
        let key = element
            .widget
            .key()
            .expect("registered key must have a declaration");
        Err(static_duplicate_global_key(
            key,
            source_parent,
            incoming_parent,
        ))
    }

    /// Takes over the element that owns `widget`'s global key for a mount
    /// under `parent`, wherever it is: parked, or still attached elsewhere
    /// (its old parent then reconciles without it). Returns `None` when the
    /// key is new or names an element of another type.
    pub(super) fn retake_global_element(
        &mut self,
        parent: ElementId,
        widget: &Widget,
    ) -> Result<Option<ElementId>, TreeError> {
        let Some(key) = global_key(widget) else {
            return Ok(None);
        };
        let Some(&id) = self.global_keys.elements.get(&key) else {
            return Ok(None);
        };
        if self.global_keys.claimed.contains(&key) {
            return Err(TreeError::DuplicateGlobalKey {
                key: widget.key().expect("global widget key").clone(),
                parents: None,
            });
        }
        let compatible = self
            .elements
            .get(id.0)
            .is_some_and(|element| element.widget.can_update(widget));
        // A widget cannot move below itself.
        if !compatible || self.is_inclusive_ancestor(id, parent) {
            return Ok(None);
        }
        self.detach_from_parent(id);
        self.clear_render_parent(id);
        self.adopt_detached_element(id, parent, widget, true)?;
        self.report_global_key_lifecycle(id, GlobalKeyLifecyclePhase::Adopted);
        Ok(Some(id))
    }

    pub(super) fn adopt_detached_element(
        &mut self,
        id: ElementId,
        parent: ElementId,
        widget: &Widget,
        reactivated: bool,
    ) -> Result<(), TreeError> {
        self.link_detached_element(id, parent, widget, reactivated, true)
    }

    pub(super) fn adopt_grid_cell_in_same_environment(
        &mut self,
        id: ElementId,
        parent: ElementId,
        widget: &Widget,
    ) -> Result<(), TreeError> {
        self.link_detached_element(id, parent, widget, false, false)
    }

    fn link_detached_element(
        &mut self,
        id: ElementId,
        parent: ElementId,
        widget: &Widget,
        reactivated: bool,
        rebind_grid_scope: bool,
    ) -> Result<(), TreeError> {
        self.element_live_mut(id, "retaken element must remain live")
            .parent = Some(parent);
        if self
            .element_live(id, "moved element must remain live")
            .flags
            .contains(ElementFlags::DESCRIBED_APART)
        {
            self.describe_apart(id);
        }
        self.tracked.notification_subscriptions_dirty = true;
        #[cfg(debug_assertions)]
        self.build_invalidation.set_parent(id, Some(parent));
        self.reparent_autofill_subtree(id);
        // Inherited values resolve from the new position. Internal grid
        // parent changes are the only moves that are not reactivations.
        if reactivated {
            self.rebind_inherited_subtree(id, true);
        } else if rebind_grid_scope {
            self.rebind_inherited_grid_tile(id);
        }
        let render = self
            .element_live(id, "retaken element must remain live")
            .render;
        self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        self.update_existing(id, widget)?;
        self.diagnostics.elements_reused += 1;
        Ok(())
    }

    /// Removes `id`, a child `owner` no longer wants. An element another
    /// parent took over is left alone, and global-keyed elements inside the
    /// removed subtree are parked until the layout pass ends.
    pub(super) fn retire_element(&mut self, id: ElementId, owner: ElementId) {
        if self.elements.get(id.0).and_then(|element| element.parent) != Some(owner) {
            return;
        }
        if !self.global_keys.elements.is_empty() {
            // Look for keys inside the subtree rather than for the subtree
            // above every key: it is about to be visited anyway, while the
            // keys are those of the whole window. Only outermost keyed
            // elements park; nested ones travel inside.
            let mut outermost = Vec::new();
            let mut work = vec![id];
            while let Some(next) = work.pop() {
                let Some(element) = self.elements.get(next.0) else {
                    continue;
                };
                if self.owns_global_key(next, &element.widget) {
                    outermost.push(next);
                } else {
                    work.extend(element.children.iter().rev().copied());
                }
            }
            for parked in outermost {
                self.note_parked_autofill_ancestor(parked);
                self.detach_from_parent(parked);
                self.clear_render_parent(parked);
                self.global_keys.parked.push(parked);
                if parked == id {
                    return;
                }
            }
        }
        self.unmount_element(id);
    }

    /// Whether reconciliation temporarily detached this subtree, but a
    /// builder in the upcoming layout pass can still take its key over.
    #[doc(hidden)]
    #[must_use]
    pub fn awaiting_global_reattachment(&self, element: ElementId) -> bool {
        self.global_keys
            .parked
            .iter()
            .any(|&root| self.is_inclusive_ancestor(root, element))
    }

    /// Unmounts every parked element nobody took over.
    pub(super) fn finalize_parked_global_elements(&mut self) {
        for id in std::mem::take(&mut self.global_keys.parked) {
            if self
                .elements
                .get(id.0)
                .is_some_and(|element| element.parent.is_none())
                && self.root != Some(id)
            {
                self.report_global_key_lifecycle(id, GlobalKeyLifecyclePhase::Discarded);
                self.unmount_element(id);
            }
        }
    }
}

fn key_description(key: &Key) -> String {
    match key {
        Key::Global(key) => {
            let short = key.id() & 0xfffff;
            match key.debug_label() {
                Some(label) => format!("[GlobalKey#{short:05x} {label}]"),
                None => format!("[GlobalKey#{short:05x}]"),
            }
        }
        Key::GlobalObject(key) => key.to_string(),
        Key::Value(value) => format!("[<{value}>]"),
        Key::String(value) => format!("[<'{value}'>]"),
        _ => format!("{key:?}"),
    }
}

pub(super) fn parent_description(parent: &Widget) -> String {
    let name = parent.ancestry_diagnostic_name();
    match parent.key() {
        Some(key) => format!("{name}-{}", key_description(key)),
        None => name.to_owned(),
    }
}

pub(super) fn static_duplicate_global_key(
    key: &Key,
    first: Option<&Widget>,
    second: Option<&Widget>,
) -> TreeError {
    TreeError::DuplicateGlobalKey {
        key: key.clone(),
        parents: first.zip(second).map(|(first, second)| {
            Box::new([parent_description(first), parent_description(second)])
        }),
    }
}

pub(super) fn format_duplicate_global_key(key: &Key, parents: Option<&[String; 2]>) -> String {
    let key = key_description(key);
    match parents {
        Some([first, second]) if first == second => format!(
            "Multiple widgets used the same GlobalKey.\nThe key {key} was used by multiple widgets. The parents of those widgets were different widgets that both had the following description:\n  {first}\nA GlobalKey can only be specified on one widget at a time in the widget tree."
        ),
        Some([first, second]) => format!(
            "Multiple widgets used the same GlobalKey.\nThe key {key} was used by multiple widgets. The parents of those widgets were:\n- {first}\n- {second}\nA GlobalKey can only be specified on one widget at a time in the widget tree."
        ),
        None => format!("duplicate global key {key} in one build"),
    }
}

pub(super) fn sibling_parent_description(parent: &Widget) -> Box<str> {
    let mut description = parent_description(parent);
    if let WidgetKind::Stack {
        alignment,
        text_direction,
        fit,
        clip_behavior,
        ..
    } = parent.kind()
    {
        use std::fmt::Write as _;
        let alignment = alignment.unwrap_or(crate::AlignmentGeometry::TOP_START);
        let _ = write!(description, "(alignment: {alignment}");
        if let Some(direction) = text_direction {
            description.push_str(match direction {
                TextDirection::Ltr => ", textDirection: ltr",
                TextDirection::Rtl => ", textDirection: rtl",
            });
        }
        description.push_str(match fit {
            StackFit::Loose => ", fit: loose",
            StackFit::Expand => ", fit: expand",
            StackFit::Passthrough => ", fit: passthrough",
        });
        description.push_str(match clip_behavior {
            Clip::None => ", clipBehavior: none",
            Clip::HardEdge => "",
            Clip::AntiAlias => ", clipBehavior: antiAlias",
            Clip::AntiAliasWithSaveLayer => ", clipBehavior: antiAliasWithSaveLayer",
        });
        description.push(')');
    }
    if let WidgetKind::Flex {
        axis,
        main_axis_alignment,
        main_axis_size,
        cross_axis_alignment,
        text_direction,
        vertical_direction,
        text_baseline,
        clip_behavior,
        spacing,
        ..
    } = parent.kind()
    {
        use std::fmt::Write as _;
        fn enum_name(value: impl std::fmt::Debug) -> String {
            let mut name = format!("{value:?}");
            name[..1].make_ascii_lowercase();
            name
        }
        let _ = write!(
            description,
            "(direction: {}, mainAxisAlignment: {}",
            enum_name(axis),
            enum_name(main_axis_alignment)
        );
        if *main_axis_size != incular_config::MainAxisSize::Max {
            let _ = write!(description, ", mainAxisSize: {}", enum_name(main_axis_size));
        }
        let _ = write!(
            description,
            ", crossAxisAlignment: {}",
            enum_name(cross_axis_alignment)
        );
        if let Some(direction) = text_direction {
            let _ = write!(description, ", textDirection: {}", enum_name(direction));
        }
        if *vertical_direction != incular_config::VerticalDirection::Down {
            let _ = write!(
                description,
                ", verticalDirection: {}",
                enum_name(vertical_direction)
            );
        }
        if let Some(baseline) = text_baseline {
            let _ = write!(description, ", textBaseline: {}", enum_name(baseline));
        }
        if *clip_behavior != Clip::None {
            let _ = write!(description, ", clipBehavior: {}", enum_name(clip_behavior));
        }
        if *spacing != 0. {
            let _ = write!(description, ", spacing: {spacing:?}");
        }
        description.push(')');
    }
    description.into_boxed_str()
}

/// Whether the siblings that have keys number them in rising order, as a list
/// keyed by index or by database id does. No key can repeat then.
fn keys_rise<'a>(widgets: impl Iterator<Item = &'a Widget>) -> bool {
    let mut last = None;
    widgets.filter_map(Widget::key).all(|key| {
        let Key::Value(value) = key else {
            return false;
        };
        last.replace(*value).is_none_or(|last| last < *value)
    })
}

/// Finds the first duplicate non-null key in one sibling list.
pub(super) fn first_duplicate_widget_key<'a>(
    widgets: impl IntoIterator<Item = &'a Widget, IntoIter: Clone>,
) -> Option<&'a Key> {
    // Small child lists compare keys from an inline buffer; only larger
    // lists pay for a hash set. Every rebuild of a keyed list runs this, so
    // the set is sized for the whole list up front (no rehash as it grows)
    // and uses the fast hasher: keys come from the application, like the
    // other element-keyed maps.
    const INLINE: usize = 8;
    let widgets = widgets.into_iter();
    let (siblings, most) = widgets.size_hint();
    if most.is_some_and(|most| most < 2) || keys_rise(widgets.clone()) {
        return None;
    }
    let mut inline: [Option<&Key>; INLINE] = [None; INLINE];
    let mut count = 0;
    let mut spilled: Option<FastHashSet<&Key>> = None;
    for key in widgets.filter_map(Widget::key) {
        if let Some(set) = spilled.as_mut() {
            if !set.insert(key) {
                return Some(key);
            }
        } else if count < INLINE {
            if inline[..count].iter().flatten().any(|seen| *seen == key) {
                return Some(key);
            }
            inline[count] = Some(key);
            count += 1;
        } else {
            let mut set = FastHashSet::with_capacity_and_hasher(
                siblings.max(INLINE + 1),
                FastBuildHasher::default(),
            );
            set.extend(inline.iter().flatten().copied());
            if !set.insert(key) {
                return Some(key);
            }
            spilled = Some(set);
        }
    }
    None
}

/// Checks a parent's child list and describes the first duplicate key.
/// Returns false if no key is duplicated or debug assertions are disabled.
///
/// # Errors
/// Reports the duplicate, the originating parent, and the optional caller message.
pub fn debug_children_have_duplicate_keys<'a>(
    parent: &Widget,
    children: impl IntoIterator<Item = &'a Widget>,
    message: Option<&str>,
) -> Result<bool, incular_core::FlutterError> {
    if !cfg!(debug_assertions) {
        return Ok(false);
    }
    let children: Vec<&Widget> = children.into_iter().collect();
    if let Some(key) = first_duplicate_widget_key(children.iter().copied()) {
        let parent = sibling_parent_description(parent);
        let message = match message {
            Some(message) => format!(
                "{message}\n{parent} has multiple children with key {}.",
                key_description(key)
            ),
            None => format_duplicate_sibling_key(key, None, Some(&parent)),
        };
        return Err(incular_core::FlutterError::new(message));
    }
    Ok(false)
}

/// Checks a loose list of widgets without a parent. Returns false if
/// there are no duplicates or debug assertions are disabled.
///
/// # Errors
/// Reports the first duplicate non-null key.
pub fn debug_items_have_duplicate_keys<'a>(
    items: impl IntoIterator<Item = &'a Widget>,
) -> Result<bool, incular_core::FlutterError> {
    if !cfg!(debug_assertions) {
        return Ok(false);
    }
    let items: Vec<&Widget> = items.into_iter().collect();
    if let Some(key) = first_duplicate_widget_key(items.iter().copied()) {
        return Err(incular_core::FlutterError::new(format!(
            "Duplicate key found: {}.",
            key_description(key)
        )));
    }
    Ok(false)
}

pub(super) fn format_duplicate_sibling_key(
    key: &Key,
    parent: Option<ElementId>,
    parent_description: Option<&str>,
) -> String {
    match parent_description {
        Some(owner) => {
            let key = key_description(key);
            format!(
                "Duplicate keys found.\nIf multiple keyed widgets exist as children of another widget, they must have unique keys.\n{owner} has multiple children with key {key}."
            )
        }
        None => format!(
            "duplicate sibling key {key:?}{}",
            parent.map_or_else(String::new, |parent| format!(" under parent {parent:?}"))
        ),
    }
}

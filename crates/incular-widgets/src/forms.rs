//! Form validation and autocomplete primitives.
//!
//! These types are deliberately controller-oriented.  A [`FormField`] owns
//! registration while it is mounted by application state, and can be paired
//! with any editor that uses a [`TextEditingController`].  This keeps form
//! state independent of a particular retained render node.

use incular_core::compact_sort::CompactSort as _;
use std::{
    any::Any,
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::{Rc, Weak},
};

use incular_core::{RestorationKey, RestorationScope};
use incular_semantics::{SemanticRole, SemanticValidationResult};

use crate::{
    Widget,
    navigation::{FormPopConfiguration, MountedFormPop},
};
use incular_text::{TextEditingController, TextEditingValue};

/// Stable identity for a field registered with a [`Form`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FormFieldId(u64);

/// When a field validates itself in response to user-originated editing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutovalidateMode {
    /// Validation only happens when [`Form::validate`] or
    /// [`FormField::validate`] is called.
    #[default]
    Disabled,
    /// Validate after [`FormField::set_text`] or
    /// [`FormField::notify_user_interaction`] is called.
    OnUserInteraction,
    /// Validate immediately when configured and after each user interaction.
    Always,
    /// Validate a mounted field when keyboard focus leaves its subtree.
    OnUnfocus,
    /// Revalidate after an edit only while an error is already displayed.
    OnUserInteractionIfError,
}

impl AutovalidateMode {
    const fn validates_on_edit(self, has_error: bool) -> bool {
        match self {
            Self::Always | Self::OnUserInteraction => true,
            Self::OnUserInteractionIfError => has_error,
            Self::Disabled | Self::OnUnfocus => false,
        }
    }
}

#[derive(Clone)]
struct FormValidationScope(Form);

type Validator = Rc<dyn Fn(&str) -> Option<String>>;
type SubmitCallback = Rc<dyn Fn(String)>;

/// Type-erased view of a registered field, so text-backed fields and typed
/// [`FormFieldState`] values share one registry.
trait FormEntry {
    /// Runs the field's validator and records the resulting error.
    fn validate_entry(&self) -> bool;
    fn is_valid_entry(&self) -> bool;
    fn value_entry(&self) -> Option<Box<dyn Any>>;
    fn key_entry(&self) -> Option<crate::tree::Key> {
        None
    }
    fn change_entry(&self, value: Box<dyn Any>, form: Rc<RefCell<FormRegistry>>) -> bool;
    /// Invokes the field's save callback with its current value. Never
    /// validates and never checks the recorded error.
    fn save_entry(&self);
    /// Restores the field to its declared initial value and clears its error.
    fn reset_entry(&self);
    /// Clears error presentation and interaction without changing the value.
    fn clear_error_entry(&self);
    fn error_entry(&self) -> Option<String>;
    fn has_error_entry(&self) -> bool;
}

struct FieldState {
    controller: RefCell<TextEditingController>,
    controller_generation: Cell<u64>,
    initial_text: String,
    validator: RefCell<Option<Validator>>,
    on_submit: RefCell<Option<SubmitCallback>>,
    autovalidate: Cell<AutovalidateMode>,
    interacted: Cell<bool>,
    error: RefCell<Option<String>>,
    controller_listener: RefCell<Option<incular_text::TextEditingSubscription>>,
    validating: Cell<bool>,
}

impl FormEntry for FieldState {
    fn validate_entry(&self) -> bool {
        validate_field(self)
    }

    fn is_valid_entry(&self) -> bool {
        query_field(self, false)
    }

    fn value_entry(&self) -> Option<Box<dyn Any>> {
        Some(Box::new(self.controller().text()))
    }

    fn change_entry(&self, value: Box<dyn Any>, form: Rc<RefCell<FormRegistry>>) -> bool {
        let Ok(value) = value.downcast::<String>() else {
            return false;
        };
        self.controller().set_text(*value);
        self.record_user_interaction(Some(form));
        true
    }

    fn save_entry(&self) {
        let callback = self.on_submit.borrow().clone();
        if let Some(callback) = callback {
            callback(self.controller().text());
        }
    }

    fn reset_entry(&self) {
        self.controller().set_text(self.initial_text.clone());
        self.clear_error_entry();
    }

    fn clear_error_entry(&self) {
        self.interacted.set(false);
        self.error.replace(None);
    }

    fn error_entry(&self) -> Option<String> {
        self.error.borrow().clone()
    }

    fn has_error_entry(&self) -> bool {
        self.error.borrow().is_some()
    }
}

impl FieldState {
    fn controller(&self) -> TextEditingController {
        self.controller.borrow().clone()
    }

    fn observe_controller(self: &Rc<Self>, form: Weak<RefCell<FormRegistry>>) {
        let controller = self.controller();
        let generation = self
            .controller_generation
            .get()
            .checked_add(1)
            .expect("form controller generation exhausted");
        self.controller_generation.set(generation);
        let field = Rc::downgrade(self);
        let listener = controller.observe(move |_| {
            let Some(field) = field.upgrade() else {
                return;
            };
            if field.controller_generation.get() != generation {
                return;
            }
            if field.autovalidate.get().validates_on_edit(false) {
                let _ = validate_field(&field);
            }
            if let Some(form) = form.upgrade() {
                notify_form_listeners(&form);
            }
        });
        self.controller_listener.replace(Some(listener));
    }

    fn record_user_interaction(&self, form: Option<Rc<RefCell<FormRegistry>>>) {
        let first = !self.interacted.replace(true);
        let form_validated = form
            .as_ref()
            .is_some_and(|form| auto_validate_form_after_edit(form));
        let local_validation = !form_validated
            && self
                .autovalidate
                .get()
                .validates_on_edit(self.has_error_entry());
        if local_validation {
            let _ = validate_field(self);
        }
        if let Some(form) = form
            && (local_validation || first || form_validated)
        {
            notify_form_listeners(&form);
        }
    }
}

type LiveFormEntry = (Rc<RefCell<FormRegistry>>, Rc<dyn FormEntry>);

/// A live, type-erased view of a field in a form's registry. It does not hold
/// the field mounted. Read or update its value using the field's Rust type.
#[derive(Clone)]
pub struct RegisteredFormField {
    id: FormFieldId,
    form: Weak<RefCell<FormRegistry>>,
}

impl RegisteredFormField {
    #[must_use]
    pub const fn id(&self) -> FormFieldId {
        self.id
    }

    fn live_entry(&self) -> Option<LiveFormEntry> {
        let form = self.form.upgrade()?;
        let field = {
            let registry = form.borrow();
            registry.changes.track();
            registry.fields.get(&self.id)?.upgrade()?
        };
        Some((form, field))
    }

    /// The mounted field widget's key, if it was given one.
    #[must_use]
    pub fn key(&self) -> Option<crate::tree::Key> {
        self.live_entry()?.1.key_entry()
    }

    /// Returns the current value when it is present and of type `T`.
    #[must_use]
    pub fn value<T: 'static>(&self) -> Option<T> {
        let (_, field) = self.live_entry()?;
        field
            .value_entry()?
            .downcast::<T>()
            .ok()
            .map(|value| *value)
    }

    /// Updates a matching field as an edit, applying its validation policy.
    /// Returns false if its value has a different type or it is detached.
    pub fn did_change<T: 'static>(&self, value: T) -> bool {
        let Some((form, field)) = self.live_entry() else {
            return false;
        };
        field.change_entry(Box::new(value), form)
    }

    /// Runs the validator without updating error presentation, or returns
    /// `None` when the field is no longer registered.
    #[must_use]
    pub fn is_valid(&self) -> Option<bool> {
        self.live_entry().map(|(_, field)| field.is_valid_entry())
    }

    #[must_use]
    pub fn error_text(&self) -> Option<String> {
        self.live_entry()?.1.error_entry()
    }
}

type FormAnnouncementTarget = (
    crate::semantics_announcement_host::SemanticsAnnouncer,
    incular_config::TextDirection,
);

#[derive(Default)]
struct MountedForm {
    announcement: Rc<RefCell<Option<FormAnnouncementTarget>>>,
    pop: MountedFormPop,
}

impl crate::tree::RetainedState for MountedForm {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.announcement.replace(None);
        self.pop.clear();
    }

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

#[derive(Default)]
struct FormRegistry {
    changes: incular_core::reactivity::DependencySource,
    next_id: u64,
    fields: HashMap<FormFieldId, Weak<dyn FormEntry>>,
    autovalidate_mode: AutovalidateMode,
    auto_validating: bool,
    announcement: Weak<RefCell<Option<FormAnnouncementTarget>>>,
    /// Ordered by token, so listeners run in registration order.
    listeners: BTreeMap<usize, Rc<dyn Fn()>>,
    /// Rebuilt when listeners change, so notifications do not copy the set.
    listener_snapshot: Rc<[Rc<dyn Fn()>]>,
    next_listener: usize,
    revision: u64,
}

impl FormRegistry {
    fn rebuild_listener_snapshot(&mut self) {
        self.listener_snapshot = self.listeners.values().cloned().collect::<Vec<_>>().into();
    }
}

type LiveField = (FormFieldId, Rc<dyn FormEntry>);

fn next_field_id(state: &RefCell<FormRegistry>) -> FormFieldId {
    let mut state = state.borrow_mut();
    state.next_id = state
        .next_id
        .checked_add(1)
        .expect("form field identity space exhausted");
    FormFieldId(state.next_id)
}

/// Form-level validation and submit coordination.
#[derive(Clone, Default)]
pub struct Form {
    state: Rc<RefCell<FormRegistry>>,
    child: Option<Widget>,
    autovalidate_mode: AutovalidateMode,
    pop: FormPopConfiguration,
}

/// Rust-native replacement for Flutter's mutable `FormState` lookup handle.
///
/// A clone is the stable controller identity, so it survives declarative
/// rebuilds without requiring a `GlobalKey<FormState>` or a retained widget
/// object. [`FormController`] is an equivalent descriptive alias.
pub type FormState = Form;
pub type FormController = Form;

impl Form {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a declarative Form wrapping a child widget.
    #[must_use]
    pub fn of_child(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            autovalidate_mode: AutovalidateMode::Disabled,
            ..Self::default()
        }
    }

    /// Replaces only the declarative child while retaining this form's
    /// registry/controller identity.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Sets the autovalidate mode for mounted descendant fields.
    #[must_use]
    pub fn autovalidate_mode(mut self, mode: AutovalidateMode) -> Self {
        self.autovalidate_mode = mode;
        self
    }

    /// Controls whether the enclosing route can pop. Unspecified forms allow
    /// the route to pop. Cannot be combined with [Self::on_will_pop].
    #[must_use]
    pub fn can_pop(mut self, can_pop: bool) -> Self {
        self.pop.set_can_pop(can_pop);
        self
    }

    /// Observes attempted route pops and their portable (JSON) results.
    #[must_use]
    pub fn on_pop_invoked_with_result(
        mut self,
        callback: impl Fn(bool, Option<serde_json::Value>) + 'static,
    ) -> Self {
        self.pop.set_callback(
            false,
            Rc::new(move |did_pop, result| {
                callback(
                    did_pop,
                    result.and_then(|value| value.downcast_ref()).cloned(),
                );
            }),
        );
        self
    }

    /// Observes the original route result, including opaque typed results.
    #[must_use]
    pub fn on_pop_invoked_with_any_result(
        mut self,
        callback: impl Fn(bool, Option<&dyn std::any::Any>) + 'static,
    ) -> Self {
        self.pop.set_callback(false, Rc::new(callback));
        self
    }

    /// Legacy result observer. Prefer [Self::on_pop_invoked_with_result].
    #[must_use]
    pub fn on_pop_invoked(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.pop
            .set_callback(true, Rc::new(move |did_pop, _| callback(did_pop)));
        self
    }

    /// Legacy asynchronous confirmation. Prefer [Self::can_pop] for
    /// predictive Back, which requires a synchronous answer.
    #[must_use]
    pub fn on_will_pop<F>(mut self, callback: impl Fn() -> F + 'static) -> Self
    where
        F: std::future::Future<Output = bool> + 'static,
    {
        self.pop.set_legacy(callback);
        self
    }

    /// Registers an editor with this form.  Keep the returned handle alive for
    /// as long as the corresponding UI field is mounted; dropping it removes
    /// the registration automatically.
    #[must_use]
    pub fn register(&self, controller: TextEditingController) -> FormField {
        let id = next_field_id(&self.state);
        let field = Rc::new(FieldState {
            initial_text: controller.text(),
            controller: RefCell::new(controller),
            controller_generation: Cell::new(0),
            validator: RefCell::new(None),
            on_submit: RefCell::new(None),
            autovalidate: Cell::new(AutovalidateMode::Disabled),
            interacted: Cell::new(false),
            error: RefCell::new(None),
            controller_listener: RefCell::new(None),
            validating: Cell::new(false),
        });
        field.observe_controller(Rc::downgrade(&self.state));
        let entry: Rc<dyn FormEntry> = field.clone();
        self.state
            .borrow_mut()
            .fields
            .insert(id, Rc::downgrade(&entry));
        notify_form_listeners(&self.state);
        FormField {
            id,
            field,
            form: Rc::downgrade(&self.state),
        }
    }

    /// Registers a text field with an internally owned editor initialized to
    /// the supplied text. Access the editor through FormField::controller.
    #[must_use]
    pub fn register_text(&self, initial_text: impl Into<String>) -> FormField {
        self.register(TextEditingController::with_text(initial_text))
    }

    /// Creates a typed field state registered with this form. The form
    /// validates, saves and resets the field alongside text-backed fields.
    ///
    /// The returned [`FormFieldState`] owns the registration: once every clone
    /// is dropped the form prunes the field on its next pass.
    #[must_use]
    pub fn register_value<T: Clone + 'static>(&self, initial: Option<T>) -> FormFieldState<T> {
        let state = FormFieldState::new(initial);
        state.attach(Some(self));
        state
    }

    /// Registers an editor and binds its committed value to a stable
    /// restoration key.
    ///
    /// Registration happens before binding so [`Self::reset`] still returns
    /// the caller's original default rather than the restored text.
    #[must_use]
    pub fn register_with_restoration(
        &self,
        controller: TextEditingController,
        scope: RestorationScope,
        key: RestorationKey,
    ) -> FormField {
        let field = self.register(controller);
        field.bind_restoration(scope, key);
        field
    }

    /// Registers an initially empty editor and restores it when a snapshot is
    /// available.
    #[must_use]
    pub fn register_restored(&self, scope: RestorationScope, key: RestorationKey) -> FormField {
        self.register_with_restoration(TextEditingController::new(), scope, key)
    }

    /// Validates every live field.  Fields that were unmounted are pruned as
    /// part of the operation, so forms cannot retain stale registrations.
    /// Every field in the initial live snapshot is visited even after a failure.
    /// The form notifies observers after the pass. User callbacks may cause
    /// additional notifications through their own mutations.
    #[must_use]
    pub fn validate(&self) -> bool {
        self.validate_registered_fields(|_| {})
    }

    /// Validates the whole form and returns the stable IDs of exactly the
    /// invalid fields. All attached fields have their error state updated.
    #[must_use]
    pub fn validate_granularly(&self) -> BTreeSet<FormFieldId> {
        let mut invalid = BTreeSet::new();
        self.validate_registered_fields(|id| {
            invalid.insert(id);
        });
        invalid
    }

    fn validate_registered_fields(&self, mut invalid: impl FnMut(FormFieldId)) -> bool {
        let target = self.state.borrow().announcement.upgrade();
        let mut valid = true;
        let mut message = None;
        for (id, field) in self.live_fields() {
            if !field.validate_entry() {
                valid = false;
                invalid(id);
            }
            if target.is_some() && message.is_none() {
                message = field.error_entry().filter(|error| !error.is_empty());
            }
        }
        if let (Some(target), Some(message)) = (target, message) {
            let pair = target.borrow().clone();
            if let Some((target, direction)) = pair {
                target.announce(
                    message,
                    direction,
                    incular_platform::Assertiveness::Assertive,
                );
            }
        }
        notify_form_listeners(&self.state);
        valid
    }

    /// Restores every live field to the value it had when registered.
    pub fn reset(&self) {
        for (_, field) in self.live_fields() {
            field.reset_entry();
        }
        notify_form_listeners(&self.state);
    }

    /// Clears errors and interaction flags without changing the values.
    pub fn clear_error(&self) {
        for (_, field) in self.live_fields() {
            field.clear_error_entry();
        }
        notify_form_listeners(&self.state);
    }

    /// Invokes every live field's save callback with its current value, in
    /// registration order, whether or not the field is valid (Flutter
    /// `FormState.save`). Validators do not run here; use [`Self::submit`] for
    /// validate-then-save.
    ///
    /// Returns `true` when no field had a recorded error as of its last
    /// validation. The return value never gates the callbacks.
    #[must_use]
    pub fn save(&self) -> bool {
        let fields = self.live_fields();
        let all_error_free = fields.iter().all(|(_, field)| !field.has_error_entry());
        for (_, field) in &fields {
            field.save_entry();
        }
        notify_form_listeners(&self.state);
        all_error_free
    }

    /// Validates every live field, then invokes the save callbacks only when
    /// the whole form is valid. Returns whether the form was valid.
    #[must_use]
    pub fn submit(&self) -> bool {
        let fields = self.live_fields();
        if !validate_fields(&fields) {
            notify_form_listeners(&self.state);
            return false;
        }
        for (_, field) in &fields {
            field.save_entry();
        }
        notify_form_listeners(&self.state);
        true
    }

    /// Returns the current errors keyed by stable field identity.
    #[must_use]
    pub fn errors(&self) -> Vec<(FormFieldId, String)> {
        self.state.borrow().changes.track();
        self.live_fields()
            .into_iter()
            .filter_map(|(id, field)| field.error_entry().map(|error| (id, error)))
            .collect()
    }

    /// Returns handles to the currently registered fields in registration
    /// order. A handle stops resolving as soon as its field detaches.
    #[must_use]
    pub fn fields(&self) -> Vec<RegisteredFormField> {
        self.state.borrow().changes.track();
        self.live_fields()
            .into_iter()
            .map(|(id, _)| RegisteredFormField {
                id,
                form: Rc::downgrade(&self.state),
            })
            .collect()
    }

    #[must_use]
    pub fn field_count(&self) -> usize {
        self.state.borrow().changes.track();
        self.live_fields().len()
    }

    /// Observes changes until the returned token is dropped.
    pub fn observe(&self, listener: impl Fn() + 'static) -> incular_core::reactivity::Subscription {
        self.state.borrow().changes.subscribe((), listener)
    }

    /// Adds a lightweight UI invalidation listener. The callback runs after a
    /// field edit, validation, save, or reset.
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> usize {
        let mut state = self.state.borrow_mut();
        state.next_listener = state
            .next_listener
            .checked_add(1)
            .expect("form listener identity space exhausted");
        let token = state.next_listener;
        state.listeners.insert(token, Rc::new(listener));
        state.rebuild_listener_snapshot();
        token
    }

    /// Removes a listener previously returned by [`Self::add_listener`].
    pub fn remove_listener(&self, token: usize) -> bool {
        let mut state = self.state.borrow_mut();
        let removed = state.listeners.remove(&token).is_some();
        state.rebuild_listener_snapshot();
        removed
    }

    /// Reads the tracked revision of the form.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().changes.track();
        self.state.borrow().revision
    }

    /// Live fields in registration order, matching Flutter's save order.
    fn live_fields(&self) -> Vec<LiveField> {
        live_form_fields(&self.state)
    }
}

fn live_form_fields(registry: &RefCell<FormRegistry>) -> Vec<LiveField> {
    let mut registry = registry.borrow_mut();
    registry.fields.retain(|_, field| field.strong_count() > 0);
    let mut fields: Vec<LiveField> = registry
        .fields
        .iter()
        .filter_map(|(id, field)| field.upgrade().map(|field| (*id, field)))
        .collect();
    fields.compact_sort_by_key(|(id, _)| *id);
    fields
}

/// Form-wide automatic validation is derived from an actual user edit.
/// Invoke validators outside the registry borrow; its guard prevents a
/// validator that edits another field from recursively validating the form.
fn auto_validate_form_after_edit(registry: &RefCell<FormRegistry>) -> bool {
    let mode = {
        let state = registry.borrow();
        if state.auto_validating {
            return false;
        }
        state.autovalidate_mode
    };
    if matches!(
        mode,
        AutovalidateMode::Disabled | AutovalidateMode::OnUnfocus
    ) {
        return false;
    }
    let fields = live_form_fields(registry);
    if !mode.validates_on_edit(fields.iter().any(|(_, field)| field.has_error_entry())) {
        return false;
    }

    struct AutoValidationGuard<'a>(&'a RefCell<FormRegistry>);
    impl Drop for AutoValidationGuard<'_> {
        fn drop(&mut self) {
            self.0.borrow_mut().auto_validating = false;
        }
    }

    registry.borrow_mut().auto_validating = true;
    let _guard = AutoValidationGuard(registry);
    let _ = validate_fields(&fields);
    true
}

/// Registration and configuration handle for one text-backed form field.
pub struct FormField {
    id: FormFieldId,
    field: Rc<FieldState>,
    form: Weak<RefCell<FormRegistry>>,
}

impl FormField {
    #[must_use]
    pub const fn id(&self) -> FormFieldId {
        self.id
    }

    /// Installs the field's validation function.  `Some(message)` represents
    /// a validation failure. The callback runs without a configuration borrow;
    /// replacing it during invocation takes effect on its next invocation.
    #[must_use]
    pub fn validator(self, validator: impl Fn(&str) -> Option<String> + 'static) -> Self {
        self.field.validator.replace(Some(Rc::new(validator)));
        if self.field.autovalidate.get() == AutovalidateMode::Always {
            let _ = self.validate();
        }
        self.notify_form();
        self
    }

    #[must_use]
    pub fn autovalidate(self, mode: AutovalidateMode) -> Self {
        self.field.autovalidate.set(mode);
        if mode == AutovalidateMode::Always {
            let _ = self.validate();
        }
        self.notify_form();
        self
    }

    #[must_use]
    pub fn on_submit(self, callback: impl Fn(String) + 'static) -> Self {
        self.field.on_submit.replace(Some(Rc::new(callback)));
        self.notify_form();
        self
    }

    /// Installs the callback invoked by [`Form::save`]. This is the
    /// Flutter-shaped spelling; `on_submit` remains an interaction alias for
    /// existing callers.
    #[must_use]
    pub fn on_saved(self, callback: impl Fn(String) + 'static) -> Self {
        self.on_submit(callback)
    }

    /// The editor currently supplying this field's value.
    #[must_use]
    pub fn controller(&self) -> TextEditingController {
        self.field.controller()
    }

    /// Rebinds this registered field without changing its identity. An
    /// explicit controller supplies the new value. Passing `None` takes
    /// an independent snapshot of the current editing value, including
    /// selection and composing range, and stops observing the old editor.
    /// The supplied editor should use the returned controller on its next
    /// build. The field's registered reset default is unchanged.
    pub fn replace_controller(
        &self,
        controller: Option<TextEditingController>,
    ) -> TextEditingController {
        let previous = self.controller();
        let next =
            controller.unwrap_or_else(|| TextEditingController::from_value(previous.value()));
        if previous != next {
            self.field.controller.replace(next.clone());
            self.field.observe_controller(self.form.clone());
            self.notify_form();
        }
        next
    }

    /// Updates the backing editor and records user interaction for
    /// autovalidation.  Direct controller mutation remains supported for
    /// programmatic changes and does not imply user interaction.
    pub fn set_text(&self, text: impl Into<String>) {
        self.field.controller().set_text(text);
        self.notify_user_interaction();
    }

    /// Records an edit made through an externally-owned editor.
    pub fn notify_user_interaction(&self) {
        self.field.record_user_interaction(self.form.upgrade());
    }

    #[must_use]
    pub fn has_interacted_by_user(&self) -> bool {
        if let Some(form) = self.form.upgrade() {
            form.borrow().changes.track();
        }
        self.field.interacted.get()
    }

    /// Evaluates the validator without changing the displayed error.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        query_field(&self.field, false)
    }

    #[must_use]
    pub fn validate(&self) -> bool {
        let valid = validate_field(&self.field);
        self.notify_form();
        valid
    }

    #[must_use]
    pub fn error(&self) -> Option<String> {
        if let Some(form) = self.form.upgrade() {
            form.borrow().changes.track();
        }
        self.field.error.borrow().clone()
    }

    /// Persists this field's committed editor value and selection under a
    /// stable key. Validation errors are derived from the current validator
    /// and are intentionally not persisted.
    pub fn bind_restoration(&self, scope: RestorationScope, key: RestorationKey) {
        self.field.controller().bind_restoration(scope, key);
    }

    /// Stops persisting subsequent editor changes without removing the saved
    /// value from the restoration manager.
    pub fn unbind_restoration(&self) {
        self.field.controller().unbind_restoration();
    }

    pub fn reset(&self) {
        self.field.reset_entry();
        self.notify_form();
    }

    /// Clears the displayed error without resetting the text or selection.
    pub fn clear_error(&self) {
        self.field.clear_error_entry();
        self.notify_form();
    }

    fn notify_form(&self) {
        if let Some(form) = self.form.upgrade() {
            notify_form_listeners(&form);
        }
    }
}

impl Drop for FormField {
    fn drop(&mut self) {
        self.field.controller_listener.borrow_mut().take();
        if let Some(form) = self.form.upgrade() {
            form.borrow_mut().fields.remove(&self.id);
            notify_form_listeners(&form);
        }
    }
}

fn validate_fields(fields: &[LiveField]) -> bool {
    let mut valid = true;
    for (_, field) in fields {
        // Evaluate every field so one failure cannot leave other errors stale.
        valid &= field.validate_entry();
    }
    valid
}

/// Records the result of `validate` in `error`. Reentrant validators (a
/// validator calling validate/save/set_text) return the last settled validity
/// instead of recursing unboundedly.
fn run_validation(
    validating: &Cell<bool>,
    error: &RefCell<Option<String>>,
    commit_error: bool,
    validate: impl FnOnce() -> Option<String>,
) -> bool {
    if validating.replace(true) {
        return error.borrow().is_none();
    }
    struct Reset<'a>(&'a Cell<bool>);
    impl Drop for Reset<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }
    let _guard = Reset(validating);
    let next_error = validate();
    let valid = next_error.is_none();
    if commit_error {
        error.replace(next_error);
    }
    valid
}

fn validate_field(field: &FieldState) -> bool {
    query_field(field, true)
}

fn query_field(field: &FieldState, commit_error: bool) -> bool {
    run_validation(&field.validating, &field.error, commit_error, || {
        let validator = field.validator.borrow().clone();
        validator.and_then(|validator| validator(&field.controller().text()))
    })
}

fn notify_registry(form: &Weak<RefCell<FormRegistry>>) {
    if let Some(form) = form.upgrade() {
        notify_form_listeners(&form);
    }
}

fn notify_form_listeners(form: &Rc<RefCell<FormRegistry>>) {
    let listeners = {
        let mut state = form.borrow_mut();
        state.revision = state.revision.checked_add(1).expect("revision exhausted");
        Rc::clone(&state.listener_snapshot)
    };
    for listener in listeners.iter() {
        listener();
    }
    let changes = form.borrow().changes.clone();
    changes.notify();
}

impl From<Form> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(mut value: Form) -> Self {
        value.state.borrow_mut().autovalidate_mode = value.autovalidate_mode;
        let child = value
            .child
            .take()
            .unwrap_or_else(|| crate::SizedBox::shrink().into());
        // The mounted widget owns the registry even when the application
        // has discarded its last controller handle. Only that mount can
        // route validation feedback to the owning view's accessibility host.
        let registry = Rc::downgrade(&value.state);
        let pop = value.pop.clone();
        let child = Widget::mount_scoped_builder(
            |_| MountedForm::default(),
            move |mounted, context| {
                let target =
                    crate::semantics_announcement_host::SemanticsAnnouncer::if_supported(context);
                let can_announce = target.is_some();
                mounted.pop.update(context, &pop);
                mounted.announcement.replace(target.map(|target| {
                    (
                        target,
                        context
                            .text_direction()
                            .unwrap_or(incular_config::TextDirection::Ltr),
                    )
                }));
                if let Some(registry) = registry.upgrade() {
                    registry.borrow_mut().announcement = if can_announce {
                        Rc::downgrade(&mounted.announcement)
                    } else {
                        Weak::new()
                    };
                }
                child.clone()
            },
        );
        crate::Semantics::new(Widget::environment_scope(FormValidationScope(value), child))
            .role(SemanticRole::Form)
            .container(true)
            .explicit_child_nodes(true)
            .into()
    }
}

/// Validator for a typed field. The value is `None` when the field has no
/// value, matching Flutter's nullable `T?` validator.
type GenericValidator<T> = Rc<dyn Fn(Option<&T>) -> Option<String>>;

/// Save callback for a typed field; it runs only while a value is present.
type GenericSaveCallback<T> = Rc<dyn Fn(T)>;

type FormFieldSemanticsWrapper = Rc<dyn Fn(Widget, SemanticValidationResult) -> Widget>;
type FormFieldFocusWrapper = Rc<dyn Fn(crate::Focus) -> Widget>;

fn wrap_form_field_semantics(
    wrapper: Option<&FormFieldSemanticsWrapper>,
    child: Widget,
    has_error: bool,
) -> Widget {
    let result = if has_error {
        SemanticValidationResult::Invalid
    } else {
        SemanticValidationResult::Valid
    };
    if let Some(wrapper) = wrapper {
        wrapper(child, result)
    } else {
        crate::Semantics::new(child)
            .validation_result(result)
            .into()
    }
}

/// Generic FormField widget managing arbitrary typed form state and validation.
///
/// The builder receives the field's current value. Validation, saving and
/// autovalidation need retained state: attach a [`FormFieldState`] created with
/// [`Form::register_value`] through [`Self::state`]. When a state is attached,
/// `initial_value` is ignored (the state owns its initial value) and the
/// configured validator, save callback and autovalidate mode are installed on
/// it. Without an explicit state, each mounted field retains its own
/// state and registers with its nearest form.
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct GenericFormField<T: Clone + 'static> {
    initial_value: Option<T>,
    validator: Option<GenericValidator<T>>,
    force_error_text: Option<String>,
    on_saved: Option<Rc<dyn Fn(T)>>,
    on_reset: Option<Rc<dyn Fn()>>,
    autovalidate_mode: Option<AutovalidateMode>,
    enabled: bool,
    focus_includes_semantics: bool,
    semantics_wrapper: Option<FormFieldSemanticsWrapper>,
    focus_wrapper: Option<FormFieldFocusWrapper>,
    restoration_id: Option<String>,
    state: Option<FormFieldState<T>>,
    builder: Rc<dyn Fn(Option<&T>) -> Widget>,
}

impl<T: Clone + 'static> GenericFormField<T> {
    #[must_use]
    pub fn new<W>(builder: impl Fn(Option<&T>) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            initial_value: None,
            validator: None,
            force_error_text: None,
            on_saved: None,
            on_reset: None,
            autovalidate_mode: None,
            enabled: true,
            focus_includes_semantics: true,
            semantics_wrapper: None,
            focus_wrapper: None,
            restoration_id: None,
            state: None,
            builder: Rc::new(move |val| builder(val).into()),
        }
    }

    #[must_use]
    pub fn initial_value(mut self, value: T) -> Self {
        self.initial_value = Some(value);
        self
    }

    /// Connects the field to a retained [`FormFieldState`], typically one
    /// returned by [`Form::register_value`].
    #[must_use]
    pub fn state(mut self, state: FormFieldState<T>) -> Self {
        self.state = Some(state);
        self
    }

    /// Sets the validator. `Some(message)` is a failure; `None` is the value
    /// passed to the validator when the field has no value.
    #[must_use]
    pub fn validator(mut self, validator: impl Fn(Option<&T>) -> Option<String> + 'static) -> Self {
        self.validator = Some(Rc::new(validator));
        self
    }

    /// Displays this error and skips the validator until the option is
    /// removed. Reset can clear the display until the next validation.
    #[must_use]
    pub fn force_error_text(mut self, error: impl Into<String>) -> Self {
        self.force_error_text = Some(error.into());
        self
    }

    #[must_use]
    pub fn on_saved(mut self, on_saved: impl Fn(T) + 'static) -> Self {
        self.on_saved = Some(Rc::new(on_saved));
        self
    }

    /// Runs after the retained field restores its initial value.
    #[must_use]
    pub fn on_reset(mut self, on_reset: impl Fn() + 'static) -> Self {
        self.on_reset = Some(Rc::new(on_reset));
        self
    }

    #[must_use]
    pub fn autovalidate_mode(mut self, mode: AutovalidateMode) -> Self {
        self.autovalidate_mode = Some(mode);
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Configures the equivalent of Flutter's `focusIncludesSemantics`.
    /// A field wrapping a sliver can disable the box focus annotation.
    #[must_use]
    pub fn focus_includes_semantics(mut self, include: bool) -> Self {
        self.focus_includes_semantics = include;
        self
    }

    /// Replaces the default semantics wrapper around the field's child.
    #[must_use]
    pub fn wrap_with_semantics<W: Into<Widget>>(
        mut self,
        wrapper: impl Fn(Widget, SemanticValidationResult) -> W + 'static,
    ) -> Self {
        self.semantics_wrapper = Some(Rc::new(move |child, result| wrapper(child, result).into()));
        self
    }

    /// Customizes the focus wrapper installed for loss-of-focus validation.
    /// The supplied focus boundary already observes and validates its child.
    #[must_use]
    pub fn wrap_with_focus<W: Into<Widget>>(
        mut self,
        wrapper: impl Fn(crate::Focus) -> W + 'static,
    ) -> Self {
        self.focus_wrapper = Some(Rc::new(move |focus| wrapper(focus).into()));
        self
    }

    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = Some(id.into());
        self
    }
}

struct MountedFormField<T: Clone + 'static>(FormFieldState<T>);

impl<T: Clone + 'static> crate::tree::RetainedState for MountedFormField<T> {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.0.attach(None);
    }

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl<T: Clone + 'static> From<GenericFormField<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: GenericFormField<T>) -> Self {
        if let Some(state) = value.state.clone() {
            return value.widget_with_state(state, true);
        }
        let initial = value.initial_value.clone();
        Widget::mount_scoped_builder(
            move |_| MountedFormField(FormFieldState::new(initial.clone())),
            move |mounted, context| {
                let scope = context.depend_on::<FormValidationScope>();
                mounted.0.read_mounted_key(context);
                mounted.0.attach(scope.as_ref().map(|scope| &scope.0));
                value.clone().widget_with_state(mounted.0.clone(), false)
            },
        )
    }
}

impl<T: Clone + 'static> GenericFormField<T> {
    fn widget_with_state(self, state: FormFieldState<T>, externally_owned: bool) -> Widget {
        let value = self;
        // Mounted fields accept the full new configuration, including the
        // removal of a validator. An explicitly shared state preserves its
        // caller-owned callbacks unless the widget replaces them.
        if value.validator.is_some() || !externally_owned {
            state.inner.validator.replace(value.validator);
        }
        state.inner.update_forced_error(value.force_error_text);
        if value.on_saved.is_some() || !externally_owned {
            state.inner.on_saved.replace(value.on_saved);
        }
        state.inner.on_reset.replace(value.on_reset);
        state.inner.widget_autovalidate.set(value.autovalidate_mode);
        if value.enabled && value.autovalidate_mode == Some(AutovalidateMode::Always) {
            // Install the validator before the first validation pass.
            let _ = state.validate();
        }
        let mounted = Rc::new(());
        let last_inherited_mode = Cell::new(None);
        Widget::stateful_builder(state.inner.view_revision.clone(), move |context| {
            if externally_owned {
                state.read_mounted_key(context);
            }
            let current = state.value();
            let child = wrap_form_field_semantics(
                value.semantics_wrapper.as_ref(),
                (value.builder)(current.as_ref()),
                state.has_error(),
            );
            let mode = state.inner.autovalidate_mode();
            let inherited_mode = context
                .depend_on::<FormValidationScope>()
                .map(|scope| scope.0.autovalidate_mode);
            if last_inherited_mode.replace(inherited_mode) != inherited_mode
                && inherited_mode == Some(AutovalidateMode::Always)
                && value.enabled
            {
                // Newly registered fields are not in the Form's initial
                // validation pass, so check them after their first paint.
                let mounted = Rc::downgrade(&mounted);
                let inner = Rc::downgrade(&state.inner);
                incular_animation::scheduler::add_post_frame_callback(move |_| {
                    if mounted.upgrade().is_some()
                        && let Some(inner) = inner.upgrade()
                        && !inner.has_error_entry()
                        && !inner.query_validity(false)
                    {
                        let _ = inner.validate_value();
                        inner.notify_form();
                        incular_animation::scheduler::schedule_frame();
                    }
                });
            }
            let inherited_blur = inherited_mode == Some(AutovalidateMode::OnUnfocus);
            if mode == AutovalidateMode::OnUnfocus
                || (inherited_blur && mode != AutovalidateMode::Always)
            {
                let node = state.inner.blur_focus.get_or_init(crate::FocusNode::new);
                let focus = crate::Focus::new(child)
                    .node(node.clone())
                    .can_request_focus(false)
                    .skip_traversal(true)
                    .include_semantics(value.focus_includes_semantics)
                    .on_focus_change({
                        let state = state.clone();
                        move |focused| {
                            if !focused {
                                let _ = state.validate();
                            }
                        }
                    });
                if let Some(wrapper) = &value.focus_wrapper {
                    wrapper(focus)
                } else {
                    focus.into()
                }
            } else {
                child
            }
        })
    }
}

/// Flutter `AutocompleteOptionsBuilder`: the options for the field's value.
pub type AutocompleteOptionsBuilder<T> = Rc<dyn Fn(&TextEditingValue) -> Vec<T>>;
/// An options lookup completed on the UI thread. Errors may be handled by
/// the caller before completing the source with choices or an empty list.
pub type AutocompleteAsyncOptionsBuilder<T> =
    Rc<dyn Fn(&TextEditingValue) -> crate::UiFuture<Vec<T>, std::convert::Infallible>>;
/// Flutter `AutocompleteOnSelected`: selects an option from the options view.
pub type AutocompleteOnSelected<T> = Rc<dyn Fn(T)>;
/// Flutter `AutocompleteOptionsViewBuilder`: builds the options view from the
/// select callback and the current options. The highlighted option index is
/// [`AutocompleteHighlightedOption::of`].
pub type AutocompleteOptionsViewBuilder<T> =
    Rc<dyn for<'a> Fn(&crate::BuildContext<'a>, AutocompleteOnSelected<T>, &[T]) -> Widget>;
/// Flutter `AutocompleteFieldViewBuilder`: builds the input field bound to
/// the controller and focus node; calling the callback submits the field
/// (Flutter `onFieldSubmitted`), which selects the highlighted option.
pub type AutocompleteFieldViewBuilder = Rc<
    dyn for<'a> Fn(
        &crate::BuildContext<'a>,
        &TextEditingController,
        &crate::FocusNode,
        Rc<dyn Fn()>,
    ) -> Widget,
>;

type SelectedCallback<T> = Rc<dyn Fn(&T)>;
type AutocompleteSubmitCallback = Rc<dyn Fn()>;
type WeakSubmitCallback = std::rc::Weak<dyn Fn()>;

/// A submission bridge from an external editor to a mounted autocomplete.
/// Unlike a global-key lookup, it addresses one explicit widget lifetime.
/// Use one controller per mounted autocomplete.
#[derive(Clone, Default)]
pub struct AutocompleteSubmitController(Rc<RefCell<Option<WeakSubmitCallback>>>);

impl AutocompleteSubmitController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Forwards submission to the current field callback, if mounted.
    /// As for a normal field, nothing is selected if the options are closed.
    /// Returns false when no autocomplete is bound.
    pub fn submit(&self) -> bool {
        let callback = self.0.borrow().as_ref().and_then(std::rc::Weak::upgrade);
        if let Some(callback) = callback {
            callback();
            true
        } else {
            false
        }
    }

    fn bind(&self, submit: &AutocompleteSubmitCallback) {
        self.0.replace(Some(Rc::downgrade(submit)));
    }
}

/// Flutter `RawAutocomplete._pageSize`: options a page key moves.
const AUTOCOMPLETE_PAGE_SIZE: usize = 4;

/// Where a RawAutocomplete places its options relative to the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OptionsViewOpenDirection {
    Up,
    #[default]
    Down,
    /// Uses the side with more available height; ties open downward.
    MostSpace,
}

/// Flutter's `RawAutocomplete` (`widgets/autocomplete.dart`): a text field
/// whose options, built from the field's value, show in an overlay under the
/// field while it has focus. Arrow keys move the highlighted option (page
/// keys by four, Ctrl or Cmd with an arrow to the first or last), submitting
/// the field selects the highlighted option, Escape hides the options, and
/// selecting sets the field text to the option's display string, calls
/// `on_selected` and closes the options.
#[derive(Clone)]
pub struct RawAutocomplete<T: Clone + 'static> {
    options: Rc<[T]>,
    display_string_for_option: Rc<dyn Fn(&T) -> String>,
    child: Option<Widget>,
    options_builder: Option<AutocompleteOptionsBuilder<T>>,
    async_options_builder: Option<AutocompleteAsyncOptionsBuilder<T>>,
    options_view_builder: Option<AutocompleteOptionsViewBuilder<T>>,
    options_view_open_direction: OptionsViewOpenDirection,
    field_view_builder: Option<AutocompleteFieldViewBuilder>,
    controller: Option<TextEditingController>,
    initial_value: Option<TextEditingValue>,
    focus_node: Option<crate::FocusNode>,
    on_selected: Option<SelectedCallback<T>>,
    split_submit: Option<AutocompleteSubmitController>,
}

impl<T: Clone + 'static> RawAutocomplete<T> {
    /// An autocomplete over fixed `options`, offered whole until
    /// [`Self::options_builder`] filters them.
    #[must_use]
    pub fn new(
        options: impl IntoIterator<Item = T>,
        display_string_for_option: impl Fn(&T) -> String + 'static,
    ) -> Self {
        Self {
            options: options.into_iter().collect(),
            display_string_for_option: Rc::new(display_string_for_option),
            child: None,
            options_builder: None,
            async_options_builder: None,
            options_view_builder: None,
            options_view_open_direction: OptionsViewOpenDirection::default(),
            field_view_builder: None,
            controller: None,
            initial_value: None,
            focus_node: None,
            on_selected: None,
            split_submit: None,
        }
    }

    /// A static field view, shown instead of the default editor. Prefer
    /// [`Self::field_view_builder`], which receives the controller and focus
    /// node the autocomplete listens to.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Shares the supplied editor controller and focus node with a field
    /// mounted elsewhere. The external field's submit handler can call
    /// `submit.submit()`. Without an explicit child or field builder, this
    /// widget renders only a full-width, zero-height popup anchor.
    #[must_use]
    pub fn split_field(
        mut self,
        controller: TextEditingController,
        focus_node: crate::FocusNode,
        submit: AutocompleteSubmitController,
    ) -> Self {
        assert!(
            self.initial_value.is_none(),
            "RawAutocomplete.initialValue and textEditingController cannot both be set"
        );
        self.controller = Some(controller);
        self.focus_node = Some(focus_node);
        self.split_submit = Some(submit);
        self
    }

    /// Flutter `optionsBuilder`, run whenever the field text changes.
    #[must_use]
    pub fn options_builder(
        mut self,
        builder: impl Fn(&TextEditingValue) -> Vec<T> + 'static,
    ) -> Self {
        self.options_builder = Some(Rc::new(builder));
        self.async_options_builder = None;
        self
    }

    /// Supplies a UI future for each text query. An older result cannot
    /// replace the current query's options, even if it finishes later.
    #[must_use]
    pub fn async_options_builder(
        mut self,
        builder: impl Fn(&TextEditingValue) -> crate::UiFuture<Vec<T>, std::convert::Infallible>
        + 'static,
    ) -> Self {
        self.options_builder = None;
        self.async_options_builder = Some(Rc::new(builder));
        self
    }

    /// Flutter `optionsViewBuilder`.
    #[must_use]
    pub fn options_view_builder(
        mut self,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, AutocompleteOnSelected<T>, &[T]) -> Widget
        + 'static,
    ) -> Self {
        self.options_view_builder = Some(Rc::new(builder));
        self
    }

    /// Flutter `optionsViewOpenDirection`; defaults to downward.
    #[must_use]
    pub fn options_view_open_direction(mut self, direction: OptionsViewOpenDirection) -> Self {
        self.options_view_open_direction = direction;
        self
    }

    /// Flutter `fieldViewBuilder`.
    #[must_use]
    pub fn field_view_builder(
        mut self,
        builder: impl for<'a> Fn(
            &crate::BuildContext<'a>,
            &TextEditingController,
            &crate::FocusNode,
            Rc<dyn Fn()>,
        ) -> Widget
        + 'static,
    ) -> Self {
        self.field_view_builder = Some(Rc::new(builder));
        self
    }

    /// Flutter `textEditingController`; an internal one is used otherwise.
    ///
    /// Panics if an initial value was also supplied.
    #[must_use]
    pub fn text_editing_controller(mut self, controller: TextEditingController) -> Self {
        assert!(
            self.initial_value.is_none(),
            "RawAutocomplete.initialValue and textEditingController cannot both be set"
        );
        self.controller = Some(controller);
        self
    }

    /// Seeds the internally owned editor once when it mounts.
    ///
    /// Panics if an external editing controller was also supplied.
    #[must_use]
    pub fn initial_value(mut self, value: TextEditingValue) -> Self {
        assert!(
            self.controller.is_none(),
            "RawAutocomplete.initialValue and textEditingController cannot both be set"
        );
        self.initial_value = Some(value);
        self
    }

    /// Flutter `focusNode`; an internal one is used otherwise.
    #[must_use]
    pub fn focus_node(mut self, node: crate::FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Flutter `onSelected`.
    #[must_use]
    pub fn on_selected(mut self, callback: impl Fn(&T) + 'static) -> Self {
        self.on_selected = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn options(&self) -> &[T] {
        &self.options
    }

    #[must_use]
    pub fn display_string(&self, option: &T) -> String {
        (self.display_string_for_option)(option)
    }

    fn build_options(&self, value: &TextEditingValue) -> Rc<[T]> {
        match &self.options_builder {
            Some(builder) => builder(value).into(),
            None => Rc::clone(&self.options),
        }
    }
}

/// `_RawAutocompleteState`: the options, the highlighted index and whether
/// the options view shows.
struct RawAutocompleteState<T> {
    revision: RefCell<Rc<Cell<u64>>>,
    controller: TextEditingController,
    focus_node: crate::FocusNode,
    options: RefCell<Rc<[T]>>,
    pending_options: RefCell<Option<crate::UiFuture<Vec<T>, std::convert::Infallible>>>,
    async_initial_revision: Cell<Option<u64>>,
    /// `_lastFieldText`: options are rebuilt only when the text changes.
    last_text: RefCell<Option<String>>,
    had_focus: Cell<bool>,
    highlighted: Cell<usize>,
    /// `_optionsViewController.isShowing`.
    showing: Cell<bool>,
    /// `_selecting`: the field change a selection makes builds no options.
    selecting: Cell<bool>,
    semantics_results_available: Cell<bool>,
    /// The external handle is weak; this mounted state owns the callback.
    split_callback: RefCell<Option<AutocompleteSubmitCallback>>,
}

impl<T: 'static> crate::tree::RetainedState for RawAutocompleteState<T> {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.revision.borrow_mut() = revision;
    }
}

impl<T: Clone + 'static> RawAutocompleteState<T> {
    fn bump(&self) {
        let revision = self.revision.borrow().clone();
        revision.set(revision.get().wrapping_add(1));
    }

    /// `_canShowOptionsView`.
    fn can_show(&self, focus: &crate::FocusNode) -> bool {
        focus.has_focus() && !self.options.borrow().is_empty()
    }

    /// `_updateOptionsViewVisibility`.
    fn update_visibility(&self, focus: &crate::FocusNode) {
        let show = self.can_show(focus);
        if self.showing.replace(show) != show {
            self.bump();
        }
    }

    /// `_updateHighlight`: clamps into the options.
    fn set_highlight(&self, index: isize) {
        let count = self.options.borrow().len();
        let next = if count == 0 {
            0
        } else {
            index.clamp(0, count as isize - 1) as usize
        };
        if self.highlighted.replace(next) != next {
            self.bump();
        }
    }

    /// `_highlightOption`: re-shows a hidden options view, then moves.
    fn highlight(&self, focus: &crate::FocusNode, index: isize) {
        self.update_visibility(focus);
        self.set_highlight(index);
    }

    /// `_onChangedField` and `_onFocusChange`, run while building.
    fn sync(
        &self,
        config: &RawAutocomplete<T>,
        controller: &TextEditingController,
        focus: &crate::FocusNode,
    ) -> Option<bool> {
        let focused = focus.has_focus();
        // The initial native build may precalculate synchronous choices
        // before user interaction. Announce availability on first focus
        // or a real query change, not during that initial layout.
        let received_text_before = self.last_text.borrow().is_some();
        let mut accepted_autocomplete_result = false;
        let text_changed = controller
            .with_value(|value| self.last_text.borrow().as_deref() != Some(value.text.as_str()));
        let initial_async_unchanged = if config.async_options_builder.is_some()
            && !focused
            && self.last_text.borrow().is_none()
        {
            // An untouched, unfocused editor hasn't issued its first
            // asynchronous lookup. Actual edits or focus can start one.
            let current = controller.editing_revision();
            let initial = self.async_initial_revision.get().unwrap_or_else(|| {
                self.async_initial_revision.set(Some(current));
                current
            });
            current == initial
        } else {
            false
        };
        if text_changed && !self.selecting.get() && !initial_async_unchanged {
            let value = controller.value();
            *self.last_text.borrow_mut() = Some(value.text.clone());
            if let Some(builder) = &config.async_options_builder {
                // A retained builder observes exactly one future. Old
                // completions cannot mutate the state or replace its query.
                self.pending_options.replace(Some(builder(&value)));
            } else {
                self.pending_options.take();
                self.install_options(config.build_options(&value), focus);
                accepted_autocomplete_result = received_text_before || focused;
            }
        } else if text_changed && self.selecting.get() {
            let value = controller.value();
            *self.last_text.borrow_mut() = Some(value.text);
        }
        if config.async_options_builder.is_some() {
            let outcome = self
                .pending_options
                .borrow()
                .as_ref()
                .and_then(crate::UiFuture::outcome);
            if let Some(Ok(options)) = outcome {
                self.pending_options.take();
                self.install_options(options.into(), focus);
                accepted_autocomplete_result = true;
            }
        }
        let focus_changed = self.had_focus.replace(focused) != focused;
        if focus_changed {
            // Gaining focus can open the options view; losing it closes it.
            self.showing.set(self.can_show(focus));
        }
        if accepted_autocomplete_result || (focus_changed && focused) {
            let available = !self.options.borrow().is_empty();
            if self.semantics_results_available.replace(available) != available {
                return Some(available);
            }
        }
        None
    }

    fn install_options(&self, options: Rc<[T]>, focus: &crate::FocusNode) {
        let count = options.len();
        self.options.replace(options);
        self.highlighted
            .set(self.highlighted.get().min(count.saturating_sub(1)));
        // Called while building; no separate revision bump is needed.
        self.showing.set(self.can_show(focus));
    }

    /// `_select`.
    fn select(&self, config: &RawAutocomplete<T>, controller: &TextEditingController, option: T) {
        self.selecting.set(true);
        self.pending_options.take();
        let text = config.display_string(&option);
        // The listener skips this change while `_selecting`: the options
        // stay and the view does not reopen.
        *self.last_text.borrow_mut() = Some(text.clone());
        let end = text.len();
        controller.set_value(
            TextEditingValue::new(text).with_selection(incular_text::TextSelection::collapsed(end)),
        );
        if let Some(on_selected) = &config.on_selected {
            on_selected(&option);
        }
        if self.showing.replace(false) {
            self.bump();
        }
        self.selecting.set(false);
    }

    /// Flutter's autocomplete shortcuts and `DismissIntent`; a key is
    /// consumed only while the options can show.
    fn handle_key(&self, focus: &crate::FocusNode, event: &incular_core::KeyboardEvent) -> bool {
        use incular_core::Code;
        if !event.state.is_down() {
            return false;
        }
        if event.code == Code::Escape {
            // `_hideOptions`: an open view closes; otherwise the key
            // continues to the enclosing handlers.
            if self.showing.replace(false) {
                self.bump();
                return true;
            }
            return false;
        }
        if !self.can_show(focus) {
            return false;
        }
        let current = self.highlighted.get() as isize;
        let last = self.options.borrow().len() as isize - 1;
        let page = AUTOCOMPLETE_PAGE_SIZE as isize;
        let jump = event.modifiers.ctrl() || event.modifiers.meta();
        let target = match event.code {
            Code::ArrowUp if jump => 0,
            Code::ArrowDown if jump => last,
            Code::ArrowUp => current - 1,
            Code::ArrowDown => current + 1,
            Code::PageUp => current - page,
            Code::PageDown => current + page,
            _ => return false,
        };
        self.highlight(focus, target);
        true
    }
}

impl<T: Clone + 'static> From<RawAutocomplete<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: RawAutocomplete<T>) -> Self {
        let config = Rc::new(value);
        Widget::retained_builder(
            {
                let config = config.clone();
                move |revision| RawAutocompleteState::<T> {
                    revision: RefCell::new(revision),
                    controller: config.controller.clone().unwrap_or_else(|| {
                        config.initial_value.clone().map_or_else(
                            TextEditingController::new,
                            TextEditingController::from_value,
                        )
                    }),
                    focus_node: config.focus_node.clone().unwrap_or_default(),
                    options: RefCell::new(Rc::from([])),
                    pending_options: RefCell::new(None),
                    async_initial_revision: Cell::new(None),
                    last_text: RefCell::new(None),
                    had_focus: Cell::new(false),
                    highlighted: Cell::new(0),
                    showing: Cell::new(false),
                    selecting: Cell::new(false),
                    semantics_results_available: Cell::new(false),
                    split_callback: RefCell::new(None),
                }
            },
            move |state, context, _| {
                let controller = config
                    .controller
                    .clone()
                    .unwrap_or_else(|| state.controller.clone());
                let focus = config
                    .focus_node
                    .clone()
                    .unwrap_or_else(|| state.focus_node.clone());
                if let Some(results_available) = state.sync(&config, &controller, &focus) {
                    crate::semantics_announcement_host::announce_autocomplete_results(
                        context,
                        results_available,
                    );
                }

                let weak = Rc::downgrade(state);
                let select: AutocompleteOnSelected<T> = Rc::new({
                    let config = config.clone();
                    let controller = controller.clone();
                    let weak = weak.clone();
                    move |option| {
                        if let Some(state) = weak.upgrade() {
                            state.select(&config, &controller, option);
                        }
                    }
                });
                // `_onFieldSubmitted`: selects the highlighted option while
                // the options view shows.
                let submitted: AutocompleteSubmitCallback = Rc::new({
                    let select = select.clone();
                    let weak = weak.clone();
                    move || {
                        let Some(state) = weak.upgrade() else {
                            return;
                        };
                        if !state.showing.get() {
                            return;
                        }
                        let option = state.options.borrow().get(state.highlighted.get()).cloned();
                        if let Some(option) = option {
                            select(option);
                        }
                    }
                });
                if let Some(handle) = &config.split_submit {
                    handle.bind(&submitted);
                    state.split_callback.replace(Some(submitted.clone()));
                } else {
                    state.split_callback.take();
                }
                let field = match (&config.field_view_builder, &config.child) {
                    (Some(builder), _) => builder(context, &controller, &focus, submitted),
                    (None, Some(child)) => child.clone(),
                    (None, None) if config.split_submit.is_some() => crate::SizedBox::new()
                        .width(f32::INFINITY)
                        .height(0.)
                        .into(),
                    (None, None) => {
                        let submitted = submitted.clone();
                        crate::Focus::new(
                            crate::EditableText::new(controller.clone())
                                .on_submit(move |_| submitted()),
                        )
                        .node(focus.clone())
                        .into()
                    }
                };
                let field: Widget = crate::KeyboardListener::new(field)
                    .on_key({
                        let weak = weak.clone();
                        let focus = focus.clone();
                        move |event| {
                            weak.upgrade()
                                .is_some_and(|state| state.handle_key(&focus, &event))
                        }
                    })
                    .into();

                let showing = state.showing.get() && config.options_view_builder.is_some();
                // RawAutocomplete follows the editor's focus. In particular,
                // a mobile touch outside keeps that focus while scrolling
                // the field back into view; a generic popup dismissal must
                // not erase the options before the field returns.
                let mut portal = crate::OverlayPortal::new(field)
                    .show(showing)
                    .dismiss_policy(crate::TransientDismissPolicy {
                        outside_pointer: false,
                        ..crate::TransientDismissPolicy::interactive()
                    });
                if showing && let Some(view) = config.options_view_builder.clone() {
                    let options = Rc::clone(&state.options.borrow());
                    let highlighted = state.highlighted.get();
                    let direction = config.options_view_open_direction;
                    let dismiss = weak.clone();
                    portal = portal
                        .on_dismiss(move |_| {
                            if let Some(state) = dismiss.upgrade()
                                && state.showing.replace(false)
                            {
                                state.bump();
                            }
                        })
                        .overlay_child_geometry_builder(move |context, geometry| {
                            const MIN_OPTIONS_HEIGHT: f32 = 48.;
                            // A regenerated portal may not have received
                            // its next layout yet. Retain the options subtree
                            // with zero bounds rather than remounting it.
                            let waiting_for_layout = geometry.is_none();
                            let geometry = geometry.unwrap_or_else(|| {
                                crate::transient::OverlayLayoutGeometry {
                                    anchor_transform: incular_core::Transform::IDENTITY,
                                    anchor_projectable: true,
                                    anchor_in_paint_viewport: true,
                                    ..Default::default()
                                }
                            });
                            if !geometry.anchor_projectable || !geometry.anchor_in_paint_viewport {
                                return crate::SizedBox::shrink().into();
                            }
                            let transform = geometry.anchor_transform;
                            let Some(to_field) = transform.inverse() else {
                                return crate::SizedBox::shrink().into();
                            };
                            let size = geometry.info.overlay_size;
                            let padding = context.media_query_padding().unwrap_or_default();
                            let insets = context.media_query_view_insets().unwrap_or_default();
                            let start = incular_core::Offset::new(
                                padding.left + insets.left,
                                padding.top + insets.top,
                            );
                            let usable = incular_core::Size::new(
                                (size.width - start.x - padding.right - insets.right).max(0.),
                                (size.height - start.y - padding.bottom - insets.bottom).max(0.),
                            );
                            let viewport = incular_core::Rect::from_origin_size(start, usable);
                            let Some(local) = to_field.try_transform_rect_bbox(viewport) else {
                                return crate::SizedBox::shrink().into();
                            };
                            let top = local.origin.y;
                            let bottom = top + local.size.height;
                            let above = -top;
                            let below = bottom - geometry.info.child_size.height;
                            let opens_up = match direction {
                                OptionsViewOpenDirection::Up => true,
                                OptionsViewOpenDirection::Down => false,
                                OptionsViewOpenDirection::MostSpace => above > below,
                            };
                            let available = if opens_up { above } else { below };
                            let height = if waiting_for_layout {
                                0.
                            } else {
                                available.max(MIN_OPTIONS_HEIGHT)
                            };
                            // Keep the minimum usable height on the screen,
                            // even if the menu must overlap the field.
                            let y = if opens_up { top } else { bottom - height };
                            let alignment = if opens_up {
                                incular_config::AlignmentDirectional::BOTTOM_START
                            } else {
                                incular_config::AlignmentDirectional::TOP_START
                            };
                            // The view builds below the highlight scope, so
                            // `AutocompleteHighlightedOption::of` reads it.
                            let (view, select, options) =
                                (view.clone(), select.clone(), options.clone());
                            let content = Widget::environment_scope(
                                AutocompleteHighlight(highlighted),
                                Widget::stateful_builder(Rc::default(), move |context| {
                                    view(context, select.clone(), &options)
                                }),
                            );
                            // The popup root already lives in view space.
                            // Compose the local placement with the same field
                            // transform for both painting and pointer hits.
                            let placement = transform.then(incular_core::Transform::translation(
                                incular_core::Offset::new(0., y),
                            ));
                            crate::Transform::new(
                                placement,
                                crate::Align::new(
                                    incular_config::Alignment::TOP_LEFT,
                                    crate::SizedBox::new()
                                        .width(geometry.info.child_size.width)
                                        .height(height)
                                        .child(crate::Align::new(
                                            alignment,
                                            crate::TextFieldTapRegion::new(
                                                crate::ExcludeFocus::new(content),
                                            ),
                                        )),
                                ),
                            )
                            .into()
                        })
                        .suspend_layout_overlay_outside_viewport();
                }
                portal.into()
            },
            false,
        )
    }
}

/// The highlighted option index an autocomplete gives its options view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AutocompleteHighlight(usize);

/// Highlights the currently focused option in an autocomplete view.
#[derive(Clone, Debug, PartialEq)]
pub struct AutocompleteHighlightedOption {
    highlighted: bool,
    child: Widget,
}

impl AutocompleteHighlightedOption {
    #[must_use]
    pub fn new(highlighted: bool, child: impl Into<Widget>) -> Self {
        Self {
            highlighted,
            child: child.into(),
        }
    }

    /// Flutter `AutocompleteHighlightedOption.of`: the index of the option
    /// the arrow keys highlighted, for an options view built by a
    /// [`RawAutocomplete`]; 0 elsewhere.
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> usize {
        context
            .depend_on::<AutocompleteHighlight>()
            .map_or(0, |highlight| highlight.0)
    }
}

impl From<AutocompleteHighlightedOption> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: AutocompleteHighlightedOption) -> Self {
        value.child
    }
}

/// Flutter's autofill context for its mounted text input descendants. A
/// nested group starts its own scope rather than joining the outer group.
#[derive(Clone, Debug, PartialEq)]
pub struct AutofillGroup {
    child: Widget,
    action: incular_platform::autofill::AutofillContextAction,
}

impl AutofillGroup {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            action: incular_platform::autofill::AutofillContextAction::Commit,
        }
    }

    /// Controls whether the outermost context is saved or cancelled when
    /// the group is removed. Defaults to commit.
    #[must_use]
    pub fn on_dispose_action(
        mut self,
        action: incular_platform::autofill::AutofillContextAction,
    ) -> Self {
        self.action = action;
        self
    }
}

impl From<AutofillGroup> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: AutofillGroup) -> Self {
        struct GroupScope;
        Widget::environment_scope(GroupScope, value.child).with_autofill_group(value.action)
    }
}

/// Retained value, error and callbacks of a typed form field.
///
/// Create one with [`Form::register_value`] so the form validates, saves and
/// resets it, or with [`Self::new`] for a state no form drives. Clones share
/// the same state. Attach it to a [`GenericFormField`] with
/// [`GenericFormField::state`] to render it.
#[derive(Clone)]
pub struct FormFieldState<T> {
    inner: Rc<GenericFieldState<T>>,
}

struct GenericFieldState<T> {
    widget_key: RefCell<Option<crate::tree::Key>>,
    initial: Option<T>,
    value: RefCell<Option<T>>,
    error: RefCell<Option<String>>,
    forced_error: RefCell<Option<String>>,
    validator: RefCell<Option<GenericValidator<T>>>,
    on_saved: RefCell<Option<GenericSaveCallback<T>>>,
    on_reset: RefCell<Option<Rc<dyn Fn()>>>,
    autovalidate: Cell<AutovalidateMode>,
    widget_autovalidate: Cell<Option<AutovalidateMode>>,
    interacted: Cell<bool>,
    registration: Cell<Option<FormFieldId>>,
    validating: Cell<bool>,
    blur_focus: OnceCell<crate::FocusNode>,
    view_revision: Rc<Cell<u64>>,
    form: RefCell<Option<Weak<RefCell<FormRegistry>>>>,
}

impl<T: Clone + 'static> GenericFieldState<T> {
    fn autovalidate_mode(&self) -> AutovalidateMode {
        self.widget_autovalidate
            .get()
            .unwrap_or_else(|| self.autovalidate.get())
    }

    fn invalidate_view(&self) {
        self.view_revision.set(
            self.view_revision
                .get()
                .checked_add(1)
                .expect("form field revision exhausted"),
        );
    }

    fn validate_value(&self) -> bool {
        let valid = self.query_validity(true);
        self.invalidate_view();
        valid
    }

    fn query_validity(&self, commit_error: bool) -> bool {
        run_validation(&self.validating, &self.error, commit_error, || {
            if let Some(forced) = self.forced_error.borrow().clone() {
                return Some(forced);
            }
            let value = self.value.borrow().clone();
            let validator = self.validator.borrow().clone();
            validator.and_then(|validator| validator(value.as_ref()))
        })
    }

    fn update_forced_error(&self, error: Option<String>) {
        if *self.forced_error.borrow() != error {
            self.forced_error.replace(error.clone());
            self.error.replace(error);
            self.invalidate_view();
        }
    }

    fn reset_value(&self, value: Option<T>) {
        self.value.replace(value);
        self.clear_error_entry();
        let callback = self.on_reset.borrow().clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    fn save_value(&self) {
        let callback = self.on_saved.borrow().clone();
        let value = self.value.borrow().clone();
        if let (Some(callback), Some(value)) = (callback, value) {
            callback(value);
        }
    }

    fn change_value(&self, value: T) {
        self.value.replace(Some(value));
        self.interacted.set(true);
        let form = self.form.borrow().as_ref().and_then(Weak::upgrade);
        let form_validated = form
            .as_ref()
            .is_some_and(|form| auto_validate_form_after_edit(form));
        if !form_validated {
            if self
                .autovalidate_mode()
                .validates_on_edit(self.has_error_entry())
            {
                let _ = self.validate_value();
            } else {
                self.invalidate_view();
            }
        }
        if let Some(form) = form {
            notify_form_listeners(&form);
        }
    }

    fn notify_form(&self) {
        let form = self.form.borrow().clone();
        if let Some(form) = form {
            notify_registry(&form);
        }
    }
}

impl<T: Clone + 'static> FormEntry for GenericFieldState<T> {
    fn validate_entry(&self) -> bool {
        self.validate_value()
    }

    fn is_valid_entry(&self) -> bool {
        self.query_validity(false)
    }

    fn value_entry(&self) -> Option<Box<dyn Any>> {
        self.value
            .borrow()
            .clone()
            .map(|value| Box::new(value) as Box<dyn Any>)
    }

    fn key_entry(&self) -> Option<crate::tree::Key> {
        self.widget_key.borrow().clone()
    }

    fn change_entry(&self, value: Box<dyn Any>, _form: Rc<RefCell<FormRegistry>>) -> bool {
        let Ok(value) = value.downcast::<T>() else {
            return false;
        };
        self.change_value(*value);
        true
    }

    fn save_entry(&self) {
        self.save_value();
    }

    fn reset_entry(&self) {
        self.reset_value(self.initial.clone());
    }

    fn clear_error_entry(&self) {
        self.error.replace(None);
        self.interacted.set(false);
        self.invalidate_view();
    }

    fn error_entry(&self) -> Option<String> {
        self.error.borrow().clone()
    }

    fn has_error_entry(&self) -> bool {
        self.error.borrow().is_some()
    }
}

impl<T: Clone + 'static> FormFieldState<T> {
    /// Creates a standalone state that no form validates or saves. Use
    /// [`Form::register_value`] to join a form.
    #[must_use]
    pub fn new(initial: Option<T>) -> Self {
        Self {
            inner: Rc::new(GenericFieldState {
                widget_key: RefCell::new(None),
                value: RefCell::new(initial.clone()),
                initial,
                error: RefCell::new(None),
                forced_error: RefCell::new(None),
                validator: RefCell::new(None),
                on_saved: RefCell::new(None),
                on_reset: RefCell::new(None),
                autovalidate: Cell::new(AutovalidateMode::Disabled),
                widget_autovalidate: Cell::new(None),
                interacted: Cell::new(false),
                registration: Cell::new(None),
                validating: Cell::new(false),
                blur_focus: OnceCell::new(),
                view_revision: Rc::new(Cell::new(0)),
                form: RefCell::new(None),
            }),
        }
    }

    fn read_mounted_key(&self, context: &crate::BuildContext<'_>) {
        let key = context.current_widget().and_then(Widget::key).cloned();
        if *self.inner.widget_key.borrow() != key {
            self.inner.widget_key.replace(key);
            self.inner.notify_form();
        }
    }

    fn attach(&self, form: Option<&Form>) {
        let prior = self.inner.form.borrow().as_ref().and_then(Weak::upgrade);
        if prior
            .as_ref()
            .zip(form)
            .is_some_and(|(prior, form)| Rc::ptr_eq(prior, &form.state))
        {
            return;
        }
        let prior_id = self.inner.registration.take();
        self.inner.form.replace(None);
        if let Some(prior) = prior
            && let Some(id) = prior_id
        {
            prior.borrow_mut().fields.remove(&id);
            notify_form_listeners(&prior);
        }
        if let Some(form) = form {
            let id = next_field_id(&form.state);
            self.inner.registration.set(Some(id));
            self.inner.form.replace(Some(Rc::downgrade(&form.state)));
            let entry: Rc<dyn FormEntry> = self.inner.clone();
            form.state
                .borrow_mut()
                .fields
                .insert(id, Rc::downgrade(&entry));
            notify_form_listeners(&form.state);
        }
    }

    #[must_use]
    pub fn value(&self) -> Option<T> {
        self.inner.value.borrow().clone()
    }

    #[must_use]
    pub fn error_text(&self) -> Option<String> {
        self.inner.error.borrow().clone()
    }

    #[must_use]
    pub fn has_error(&self) -> bool {
        self.inner.error.borrow().is_some()
    }

    /// The field's identity in its form, or none for standalone state.
    #[must_use]
    pub fn id(&self) -> Option<FormFieldId> {
        self.inner.registration.get()
    }

    #[must_use]
    pub fn has_interacted_by_user(&self) -> bool {
        self.inner.interacted.get()
    }

    /// Evaluates the validator without updating the displayed error.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.inner.query_validity(false)
    }

    /// Installs the validator. `Some(message)` is a failure.
    pub fn set_validator(&self, validator: impl Fn(Option<&T>) -> Option<String> + 'static) {
        self.inner.validator.replace(Some(Rc::new(validator)));
        self.inner.notify_form();
    }

    /// Installs the callback invoked by [`Self::save`] and [`Form::save`]. It
    /// runs only while a value is present.
    pub fn set_on_saved(&self, on_saved: impl Fn(T) + 'static) {
        self.inner.on_saved.replace(Some(Rc::new(on_saved)));
    }

    pub fn set_on_reset(&self, on_reset: impl Fn() + 'static) {
        self.inner.on_reset.replace(Some(Rc::new(on_reset)));
    }

    /// Sets when the field revalidates. [`AutovalidateMode::Always`]
    /// validates immediately, as Flutter does during build.
    pub fn set_autovalidate_mode(&self, mode: AutovalidateMode) {
        self.inner.autovalidate.set(mode);
        if mode == AutovalidateMode::Always {
            let _ = self.validate();
        } else {
            self.inner.invalidate_view();
            self.inner.notify_form();
        }
    }

    /// Records a new value (Flutter `FormFieldState.didChange`) and revalidates
    /// when autovalidation is enabled.
    pub fn did_change(&self, value: T) {
        self.inner.change_value(value);
    }

    /// Validates the current value, records any error and returns validity.
    #[must_use]
    pub fn validate(&self) -> bool {
        let valid = self.inner.validate_value();
        self.inner.notify_form();
        valid
    }

    /// Invokes the save callback with the current value when one is present.
    pub fn save(&self) {
        self.inner.save_value();
    }

    /// Replaces the value with `initial` and clears the recorded error.
    pub fn reset(&self, initial: Option<T>) {
        self.inner.reset_value(initial);
        self.inner.notify_form();
    }

    /// Clears the displayed error while preserving the value.
    pub fn clear_error(&self) {
        self.inner.clear_error_entry();
        self.inner.notify_form();
    }
}

pub use crate::text_formatters::{
    CallbackTextInputFormatter, FilteringTextInputFormatter, LengthLimitingTextInputFormatter,
    MaxLengthEnforcement, TextInputFormatter,
};

//! Element-retained state for stateful builders: Flutter's `State`, which
//! survives a parent rebuilding its widget.
//!
//! A builder descriptor carries a [`RetainedSlot`]. When the retained tree
//! updates an element with a new descriptor whose slot holds the same state
//! type, the new slot adopts the old state and rebinds it to the new
//! descriptor's revision, so the state's animations keep rebuilding it.

use std::{
    any::{Any, TypeId},
    cell::{Cell, OnceCell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails, Size};

/// State kept by a retained builder across descriptor updates.
pub(crate) trait RetainedState: Any {
    /// Use only for state owning external registrations that must be
    /// revoked when the element unmounts, not when cached widgets drop.
    const DISPOSE_ON_UNMOUNT: bool = false;

    /// Constraint-independent state that can reconcile from its last layout.
    /// Changing its revision does not itself imply changed child geometry.
    const REBUILD_BEFORE_LAYOUT: bool = false;

    /// The state represents an application builder that is rebuilt when
    /// its retained global-key subtree activates under a new parent.
    const REBUILD_ON_REACTIVATION: bool = false;

    /// State with a hook for reversible detachment from its parent.
    const HAS_ATTACHMENT_HOOK: bool = false;

    /// The builder can publish dependency changes in place. Process its
    /// descendant invalidations after reconciliation, before layout uses caches.
    const FLUSH_DEPENDENCIES_AFTER_BUILD: bool = false;

    /// The builder is a widget type of its own, told apart from every other
    /// builder in its place by this state type. Framework widgets that switch
    /// their inner builder with their settings must leave it off.
    const OWN_WIDGET_TYPE: bool = false;

    fn dispose(&self) {}

    fn attachment_changed(&self, _attached: bool) {}

    /// The builder now runs under `revision`: bump it to rebuild.
    fn rebind_revision(&self, revision: Rc<Cell<u64>>);
}

type BuilderFactory = dyn Fn(Rc<RetainedSlot>) -> Rc<super::context::LayoutBuilderCallback>;
type RetainedDrySize = dyn Fn(Constraints) -> Option<Size>;

/// What a slot does with its state, the same for every slot of one state
/// type.
struct SlotBehavior {
    type_id: TypeId,
    rebind: fn(&Rc<dyn Any>, Rc<Cell<u64>>),
    dispose: Option<fn(&dyn Any)>,
    attachment_changed: Option<fn(&dyn Any, bool)>,
    rebuild_before_layout: bool,
    rebuild_on_reactivation: bool,
    flush_dependencies_after_build: bool,
    own_widget_type: bool,
}

impl SlotBehavior {
    const fn of<S: RetainedState>() -> &'static Self {
        const {
            &Self {
                type_id: TypeId::of::<S>(),
                rebind: |value, revision| {
                    if let Some(state) = value.downcast_ref::<S>() {
                        state.rebind_revision(revision);
                    }
                },
                dispose: if S::DISPOSE_ON_UNMOUNT {
                    Some(|value| {
                        if let Some(state) = value.downcast_ref::<S>() {
                            state.dispose();
                        }
                    })
                } else {
                    None
                },
                attachment_changed: if S::HAS_ATTACHMENT_HOOK {
                    Some(|value, attached| {
                        if let Some(state) = value.downcast_ref::<S>() {
                            state.attachment_changed(attached);
                        }
                    })
                } else {
                    None
                },
                rebuild_before_layout: S::REBUILD_BEFORE_LAYOUT,
                rebuild_on_reactivation: S::REBUILD_ON_REACTIVATION,
                flush_dependencies_after_build: S::FLUSH_DEPENDENCIES_AFTER_BUILD,
                own_widget_type: S::OWN_WIDGET_TYPE,
            }
        }
    }
}

pub(crate) struct RetainedSlot {
    behavior: &'static SlotBehavior,
    value: RefCell<Option<Rc<dyn Any>>>,
    #[cfg(debug_assertions)]
    allocation: RefCell<Option<Rc<incular_core::memory::allocations::ObjectLifetime>>>,
    revision: Rc<Cell<u64>>,
    factory: Option<Rc<BuilderFactory>>,
    dry_size: OnceCell<Rc<RetainedDrySize>>,
}

impl Drop for RetainedSlot {
    fn drop(&mut self) {
        let Some(value) = self.value.get_mut().take() else {
            return;
        };
        // Reconciliation owns this reference. A panic in the last state
        // destructor must not strand descendants or abort the frame.
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("mounted widget state cleanup panicked");
            FlutterError::report_error(
                &FlutterErrorDetails::new(message)
                    .library("widgets library")
                    .context(ErrorDescription::new(
                        "while disposing mounted widget state",
                    )),
            );
        }
    }
}

impl RetainedSlot {
    pub(crate) fn new<S: RetainedState>(revision: Rc<Cell<u64>>) -> Self {
        Self {
            behavior: SlotBehavior::of::<S>(),
            value: RefCell::new(None),
            #[cfg(debug_assertions)]
            allocation: RefCell::new(None),
            revision,
            factory: None,
            dry_size: OnceCell::new(),
        }
    }

    pub(crate) fn with_mount_factory(mut self, factory: Rc<BuilderFactory>) -> Self {
        self.factory = Some(factory);
        self
    }

    /// Concrete builder state is allocated per mounted element, even when
    /// multiple elements use clones of the same immutable descriptor.
    pub(crate) fn mount_instance(
        &self,
    ) -> Option<(Rc<Self>, Rc<super::context::LayoutBuilderCallback>)> {
        let factory = self.factory.as_ref()?;
        let slot = Rc::new(Self {
            behavior: self.behavior,
            value: RefCell::new(None),
            #[cfg(debug_assertions)]
            allocation: RefCell::new(None),
            revision: Rc::new(Cell::new(0)),
            factory: Some(factory.clone()),
            dry_size: self.dry_size.clone(),
        });
        let builder = factory(slot.clone());
        Some((slot, builder))
    }

    pub(crate) fn rebuild_before_layout(&self) -> bool {
        self.behavior.rebuild_before_layout
    }

    pub(crate) fn set_dry_size(&self, measure: impl Fn(Constraints) -> Option<Size> + 'static) {
        assert!(self.dry_size.set(Rc::new(measure)).is_ok());
    }

    pub(crate) fn dry_size(&self, constraints: Constraints) -> Option<Size> {
        let measure = self.dry_size.get()?;
        measure(constraints).map(|size| constraints.constrain(size))
    }

    pub(crate) fn rebuild_on_reactivation(&self) -> bool {
        self.behavior.rebuild_on_reactivation
    }

    pub(crate) fn flush_dependencies_after_build(&self) -> bool {
        self.behavior.flush_dependencies_after_build
    }

    pub(crate) fn is_state<S: RetainedState>(&self) -> bool {
        self.behavior.type_id == TypeId::of::<S>()
    }

    /// The state type of a builder that is a widget type of its own.
    pub(crate) fn own_widget_type(&self) -> Option<TypeId> {
        self.behavior
            .own_widget_type
            .then_some(self.behavior.type_id)
    }

    pub(crate) fn revision(&self) -> Rc<Cell<u64>> {
        self.revision.clone()
    }

    pub(crate) fn same_mount_template(&self, other: &Self) -> bool {
        matches!((&self.factory, &other.factory), (Some(a), Some(b)) if Rc::ptr_eq(a, b))
    }

    pub(crate) fn mounted<T: Any>(&self) -> Option<Rc<T>> {
        if self.behavior.type_id != TypeId::of::<T>() {
            return None;
        }
        self.value.borrow().as_ref()?.clone().downcast().ok()
    }

    /// The slot's state, created by `init` on first use.
    pub(crate) fn get_or_init<S: RetainedState>(
        &self,
        init: impl FnOnce(Rc<Cell<u64>>) -> S,
    ) -> Rc<S> {
        if let Some(state) = self
            .value
            .borrow()
            .clone()
            .and_then(|value| value.downcast::<S>().ok())
        {
            return state;
        }
        let state = Rc::new(init(self.revision.clone()));
        *self.value.borrow_mut() = Some(state.clone());
        #[cfg(debug_assertions)]
        {
            let allocation =
                incular_core::memory::allocations::ObjectLifetime::new("widgets", "State");
            *self.allocation.borrow_mut() = Some(Rc::new(allocation));
        }
        state
    }

    pub(crate) fn dispose(&self) {
        if let Some(dispose) = self.behavior.dispose {
            let value = self.value.borrow_mut().take();
            if let Some(value) = value {
                dispose(&*value);
            }
        }
    }

    pub(crate) fn change_attachment(&self, attached: bool) {
        let Some(hook) = self.behavior.attachment_changed else {
            return;
        };
        let value = self.value.borrow().clone();
        if let Some(value) = value
            && let Err(payload) = catch_unwind(AssertUnwindSafe(|| hook(&*value, attached)))
        {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("mounted widget state attachment callback panicked");
            FlutterError::report_error(
                &FlutterErrorDetails::new(message)
                    .library("widgets library")
                    .context(ErrorDescription::new(if attached {
                        "while activating mounted widget state"
                    } else {
                        "while deactivating mounted widget state"
                    })),
            );
        }
    }

    /// Takes over `previous`'s state when it is of the same type and this
    /// slot has none yet.
    pub(crate) fn adopt(&self, previous: &Self) {
        if self.behavior.type_id != previous.behavior.type_id || self.value.borrow().is_some() {
            return;
        }
        let Some(state) = previous.value.borrow().clone() else {
            return;
        };
        (self.behavior.rebind)(&state, self.revision.clone());
        *self.value.borrow_mut() = Some(state);
        #[cfg(debug_assertions)]
        self.allocation
            .borrow_mut()
            .clone_from(&previous.allocation.borrow());
    }
}

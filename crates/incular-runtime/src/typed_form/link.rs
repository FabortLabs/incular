//! What the fields of a form share with it.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

use crate::{Signal, TaskScope, tasks::RuntimeSpawner};

/// When a field starts to show its error. Once it does, the error follows
/// every edit. Submitting shows them all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowErrors {
    /// When the field loses focus after an edit, so that nobody is told off
    /// halfway through a word.
    #[default]
    AfterEditing,
    /// With the first edit.
    WhileEditing,
    /// Only when the form is submitted or validated.
    OnSubmit,
}

/// Where an error came from, which decides how long it stays.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorSource {
    /// The form's check of several fields. It runs again after every edit.
    Check,
    /// An asynchronous check or a server. It holds for one value.
    Outside,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Idle,
    Checking,
    Sending,
}

#[derive(Clone, PartialEq)]
struct FormStatus<E> {
    check: Option<E>,
    outside: Option<E>,
    shown: bool,
}

type Job = Box<dyn FnOnce(&RuntimeSpawner, &TaskScope)>;

struct LinkInner<E> {
    status: Signal<FormStatus<E>>,
    phase: Signal<Phase>,
    show_errors: Cell<ShowErrors>,
    /// Tells the form that a field was edited, or that a check ended.
    changed: OnceCell<Box<dyn Fn(bool)>>,
    executor: RefCell<Option<(RuntimeSpawner, TaskScope)>>,
    /// Work from before a builder showed the form.
    waiting: RefCell<Vec<Job>>,
}

/// Connects a [`Field`](super::Field) to its form.
#[doc(hidden)]
pub struct FormLink<E>(Rc<LinkInner<E>>);

impl<E> Clone for FormLink<E> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<E: Clone + PartialEq + Send + 'static> FormLink<E> {
    pub(super) fn new() -> Self {
        Self(Rc::new(LinkInner {
            status: Signal::new_framework(FormStatus {
                check: None,
                outside: None,
                shown: false,
            }),
            phase: Signal::new_framework(Phase::Idle),
            show_errors: Cell::default(),
            changed: OnceCell::new(),
            executor: RefCell::new(None),
            waiting: RefCell::default(),
        }))
    }

    pub(super) fn connect(&self, changed: impl Fn(bool) + 'static) {
        let connected = self.0.changed.set(Box::new(changed));
        debug_assert!(connected.is_ok(), "a link serves one form");
    }

    pub(super) fn changed(&self, edited: bool) {
        // Fields do not report while the form is being made.
        if let Some(changed) = self.0.changed.get() {
            changed(edited);
        }
    }

    pub(super) fn show_errors(&self) -> ShowErrors {
        self.0.show_errors.get()
    }

    pub(super) fn set_show_errors(&self, when: ShowErrors) {
        self.0.show_errors.set(when);
    }

    /// Remembers the application whose builder runs, to start work in it.
    pub(super) fn bind(&self) {
        if self.is_bound() {
            return;
        }
        let Some(spawner) = crate::reactive::current_spawner() else {
            return;
        };
        let scope = spawner.scope();
        self.0
            .executor
            .replace(Some((spawner.clone(), scope.clone())));
        for job in self.0.waiting.take() {
            job(&spawner, &scope);
        }
    }

    fn is_bound(&self) -> bool {
        let executor = self.0.executor.borrow();
        executor
            .as_ref()
            .is_some_and(|(_, scope)| !scope.is_cancelled())
    }

    /// Starts work now, or once a builder shows the form. The scope ends with
    /// the form.
    pub(super) fn run(&self, job: impl FnOnce(&RuntimeSpawner, &TaskScope) + 'static) {
        self.bind();
        if self.is_bound() {
            let executor = self.0.executor.borrow().clone();
            let (spawner, scope) = executor.expect("a bound form has an executor");
            job(&spawner, &scope);
        } else {
            self.0.waiting.borrow_mut().push(Box::new(job));
        }
    }

    pub(super) fn phase(&self) -> Phase {
        self.0.phase.get()
    }

    pub(super) fn set_phase(&self, phase: Phase) {
        self.0.phase.set(phase);
    }

    pub(super) fn set_error(&self, source: ErrorSource, error: Option<E>) {
        self.0.status.update_if_changed(|status| match source {
            ErrorSource::Check => status.check = error,
            ErrorSource::Outside => status.outside = error,
        });
    }

    pub(super) fn show_error(&self) {
        self.0
            .status
            .update_if_changed(|status| status.shown = true);
    }

    pub(super) fn clear_errors(&self) {
        self.0.status.set(FormStatus {
            check: None,
            outside: None,
            shown: false,
        });
    }

    pub(super) fn has_error_from(&self, source: ErrorSource) -> bool {
        self.0.status.with(|status| match source {
            ErrorSource::Check => status.check.is_some(),
            ErrorSource::Outside => status.outside.is_some(),
        })
    }

    pub(super) fn has_error(&self) -> bool {
        self.has_error_from(ErrorSource::Check) || self.has_error_from(ErrorSource::Outside)
    }

    pub(super) fn any_error(&self) -> Option<E> {
        self.0
            .status
            .with(|status| status.check.as_ref().or(status.outside.as_ref()).cloned())
    }

    pub(super) fn shown_error(&self) -> Option<E> {
        self.any_error()
            .filter(|_| self.0.status.with(|status| status.shown))
    }
}

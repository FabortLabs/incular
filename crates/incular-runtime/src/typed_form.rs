//! Forms derived from a struct: typed values and errors, checks that can wait
//! on a server, unsaved changes and focus on the first error.

mod field;
mod link;
mod text;

use std::{
    any::type_name,
    cell::{Cell, RefCell},
    fmt,
    future::Future,
    ops::Deref,
    rc::Rc,
};

use incular_widgets::{BuildContext, FocusNode, Widget};

pub use field::{Field, FormControl};
pub use link::{ErrorSource, FormLink, ShowErrors};
pub use text::TextValue;

use crate::{reactive::untracked, tasks::MaybeSend};
use link::Phase;

/// A struct that a [`TypedForm`] edits. Implement it with
/// `#[derive(TypedForm)]` from the `incular` facade.
pub trait TypedFormState: Sized + 'static {
    /// What a check reports: an enum of the form's problems, or a `String`.
    type Error: Clone + PartialEq + Send + 'static;
    /// The same fields, each a [`Field`].
    type Fields: 'static;
    /// The same fields, each an `Option<Self::Error>`, and one named `form`
    /// for a problem of no single field.
    type Errors: Default + 'static;

    /// Whether [`Self::check`] does anything. Without it, an edit does not
    /// copy the other fields.
    #[doc(hidden)]
    const CHECKS_WHOLE: bool;
    /// The names of the fields, in the order of [`Self::visit`].
    #[doc(hidden)]
    const NAMES: &'static [&'static str];

    #[doc(hidden)]
    fn into_fields(self, form: &FormLink<Self::Error>) -> Self::Fields;
    /// Copies every value, and subscribes the running build if `track`.
    #[doc(hidden)]
    fn read(fields: &Self::Fields, track: bool) -> Self;
    /// Makes these values the unchanged ones. `replace` also shows them.
    #[doc(hidden)]
    fn write_initial(self, fields: &Self::Fields, replace: bool);
    /// Visits every field in the order of the struct.
    #[doc(hidden)]
    fn visit(fields: &Self::Fields, visit: &mut dyn FnMut(&dyn FormControl));
    #[doc(hidden)]
    fn read_errors(fields: &Self::Fields, form: Option<Self::Error>) -> Self::Errors;
    /// Puts each error on its field, and returns the one about the form.
    #[doc(hidden)]
    fn write_errors(
        fields: &Self::Fields,
        errors: Self::Errors,
        source: ErrorSource,
    ) -> Option<Self::Error>;
    /// The check that looks at several fields.
    #[doc(hidden)]
    fn check(&self, errors: &mut Self::Errors);
}

type Submission<T> = Box<dyn FnOnce(&TypedForm<T>)>;

struct FormInner<T: TypedFormState> {
    fields: T::Fields,
    link: FormLink<T::Error>,
    /// Runs once every asynchronous check has passed.
    submission: RefCell<Option<Submission<T>>>,
    /// Counts [`TypedForm::reset_to`]: a request that started before belongs
    /// to other data.
    data: Cell<u64>,
    /// Whether a field changed since the last request started.
    edited: Cell<bool>,
}

/// A form over the fields of `T`, with a [`Field`] for each.
///
/// A form dereferences to its fields, so `form.email.get()` is a typed value
/// and `form.email.error()` a typed error. A build that reads one field
/// rebuilds for that field alone.
///
/// Clones are cheap and share the form. Capture one in a callback, or put it
/// above a subtree with [`TypedForm::provide`] and read it back with
/// [`TypedForm::of`].
pub struct TypedForm<T: TypedFormState>(Rc<FormInner<T>>);

impl<T: TypedFormState> TypedForm<T> {
    /// Creates the form. Do this once, outside the builders that read it.
    /// `state` is what counts as unchanged: see [`TypedForm::is_dirty`].
    #[must_use]
    pub fn new(state: T) -> Self {
        let link = FormLink::new();
        let inner = Rc::new(FormInner {
            fields: state.into_fields(&link),
            link,
            submission: RefCell::new(None),
            data: Cell::default(),
            edited: Cell::default(),
        });
        let weak = Rc::downgrade(&inner);
        inner.link.connect(move |edited| {
            if let Some(inner) = weak.upgrade() {
                Self(inner).settle(edited);
            }
        });
        let form = Self(inner);
        form.check_whole();
        form
    }

    /// Chooses when fields start to show their errors.
    #[must_use]
    pub fn show_errors(self, when: ShowErrors) -> Self {
        self.0.link.set_show_errors(when);
        self
    }

    /// Makes the form available to every builder in `child`, through
    /// [`TypedForm::of`]. The nearest form of a type wins.
    #[must_use]
    pub fn provide(&self, child: impl Into<Widget>) -> Widget {
        self.0.link.bind();
        incular_widgets::internal::shared_environment_scope(self.0.clone(), child.into())
    }

    /// The nearest form of `T` above this builder. This subscribes to none of
    /// the fields.
    ///
    /// # Panics
    ///
    /// Panics if no ancestor provides one. Use [`TypedForm::maybe_of`] where
    /// the form is optional.
    #[must_use]
    #[track_caller]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).unwrap_or_else(|| {
            let state = type_name::<T>();
            panic!(
                "no TypedForm<{state}> above this builder: wrap an ancestor in \
                 `form.provide(child)`, outside the navigator if several routes use it"
            )
        })
    }

    /// [`TypedForm::of`], or `None` if no ancestor provides a form of `T`.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.depend_on_shared::<FormInner<T>>().map(Self)
    }

    /// Copies every value. A field whose text does not parse gives the last
    /// value that did.
    #[must_use]
    pub fn get(&self) -> T {
        T::read(&self.0.fields, true)
    }

    /// [`TypedForm::reset`] to other values, for example data that has just
    /// loaded. They become the unchanged ones.
    ///
    /// The answer to a request that [`TypedForm::send`] started before no
    /// longer changes the form, and only a successful one runs its `done`.
    pub fn reset_to(&self, state: T) {
        untracked(|| {
            self.cancel_submission();
            self.0.data.set(self.0.data.get().wrapping_add(1));
            self.0.link.set_phase(Phase::Idle);
            self.0.link.clear_errors();
            state.write_initial(&self.0.fields, true);
            self.check_whole();
        })
    }

    /// Goes back to the unchanged values, and hides the errors.
    pub fn reset(&self) {
        untracked(|| {
            self.cancel_submission();
            self.0.link.clear_errors();
            self.each(|field| field.reset());
            self.check_whole();
        })
    }

    /// Makes the present values the unchanged ones, after they were saved
    /// some other way than with [`TypedForm::send`].
    pub fn mark_saved(&self) {
        untracked(|| {
            T::read(&self.0.fields, false).write_initial(&self.0.fields, false);
        })
    }

    /// Whether a value differs from the one the form started with, last loaded
    /// or last saved.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.any(|field| field.is_dirty())
    }

    /// Whether no error is known, shown or not. An asynchronous check that has
    /// not ended counts as passed.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.0.link.has_error() && !self.any(|field| field.has_error())
    }

    /// Whether an asynchronous check waits or runs.
    #[must_use]
    pub fn is_checking(&self) -> bool {
        self.any(|field| field.is_checking())
    }

    /// Whether a submission waits for checks, or for the answer to a request
    /// of [`TypedForm::send`]. Submitting again does nothing until it ends.
    #[must_use]
    pub fn is_submitting(&self) -> bool {
        self.0.link.bind();
        self.0.link.phase() != Phase::Idle
    }

    /// The error about the form as a whole, once it should show.
    #[must_use]
    pub fn error(&self) -> Option<T::Error> {
        self.0.link.shown_error()
    }

    /// Every known error, shown or not.
    #[must_use]
    pub fn errors(&self) -> T::Errors {
        T::read_errors(&self.0.fields, self.0.link.any_error())
    }

    /// Shows errors that came from elsewhere, such as a server's answer. Each
    /// stays until its field changes or the form is submitted again; the one
    /// about the form, until any field changes.
    pub fn set_errors(&self, errors: T::Errors) {
        untracked(|| {
            let form = T::write_errors(&self.0.fields, errors, ErrorSource::Outside);
            self.0.link.set_error(ErrorSource::Outside, form);
            self.0.link.show_error();
        })
    }

    /// Shows every error and moves focus to the first. Returns whether there
    /// was none. This does not start asynchronous checks.
    pub fn validate(&self) -> bool {
        untracked(|| {
            self.show_all();
            self.focus_first_error()
        })
    }

    /// Checks everything and calls `done` with the values if all is well.
    /// Otherwise shows every error and moves focus to the first.
    ///
    /// Asynchronous checks run first where they have not passed yet, so `done`
    /// may run later. An edit meanwhile takes the submission back.
    ///
    /// Checks also run for fields that are not on the page. Where a rule
    /// depends on another field, such as one that hides this field, put it in
    /// the check of the whole form.
    pub fn submit(&self, done: impl FnOnce(T) + 'static) {
        self.begin(Box::new(move |form| {
            form.0.link.set_phase(Phase::Idle);
            done(T::read(&form.0.fields, false));
        }));
    }

    /// [`TypedForm::submit`] for a request to a server. `request` gets the
    /// values and returns the request. If that succeeds, the values it got
    /// become the unchanged ones and `done` gets the answer. If it fails, the
    /// errors show on their fields.
    ///
    /// The request goes on when the form is dropped, and `done` does not run
    /// then.
    pub fn send<Output, Request>(
        &self,
        request: impl FnOnce(T) -> Request + 'static,
        done: impl FnOnce(Output) + 'static,
    ) where
        T::Errors: Send,
        Output: Send + 'static,
        Request: Future<Output = Result<Output, T::Errors>> + MaybeSend + 'static,
    {
        self.begin(Box::new(move |form| {
            form.0.link.set_phase(Phase::Sending);
            form.0.edited.set(false);
            let data = form.0.data.get();
            let weak = Rc::downgrade(&form.0);
            let fields = &form.0.fields;
            let sent = T::read(fields, false);
            let request = request(T::read(fields, false));
            form.0.link.run(move |spawner, _| {
                spawner.spawn_into(request, move |answer, _| {
                    let Some(form) = weak.upgrade().map(Self) else {
                        return;
                    };
                    let is_current = form.0.data.get() == data;
                    if is_current {
                        form.0.link.set_phase(Phase::Idle);
                    }
                    match answer {
                        Ok(Ok(output)) => {
                            if is_current {
                                sent.write_initial(&form.0.fields, false);
                            }
                            done(output);
                        }
                        Ok(Err(errors)) if is_current => {
                            form.set_errors(errors);
                            // Whoever edits meanwhile keeps the focus.
                            if !form.0.edited.get() {
                                form.focus_first_error();
                            }
                        }
                        Ok(Err(_)) => {}
                        Err(failure) => {
                            tracing::error!(?failure, "a form's request did not finish");
                        }
                    }
                });
            });
        }));
    }

    /// Moves focus to the first field with an error that is on the screen or
    /// can scroll into it. Returns whether the form has no error.
    fn focus_first_error(&self) -> bool {
        let mut names = T::NAMES.iter();
        let (mut wrong, mut nodes) = (Vec::<&str>::new(), Vec::<FocusNode>::new());
        self.each(|field| {
            let name = names.next();
            if field.has_error() {
                wrong.extend(name);
                nodes.extend(field.attached_node());
            }
        });
        let form_error = self.0.link.has_error();
        if nodes.is_empty() && !wrong.is_empty() && !form_error {
            tracing::warn!(
                form = type_name::<T>(),
                fields = ?wrong,
                "a form is not valid, and no field with an error is on the page"
            );
        }
        // The latest request wins that a focusable control can take: a field
        // may be disabled or on a hidden page.
        for node in nodes.iter().rev() {
            // A node around a control passes focus on to it.
            if node.can_request_focus() {
                node.request_focus();
            } else {
                node.request_focus_inside();
            }
        }
        wrong.is_empty() && !form_error
    }

    fn begin(&self, submission: Submission<T>) {
        untracked(|| {
            if self.0.link.phase() != Phase::Idle {
                return;
            }
            self.show_all();
            let link = &self.0.link;
            // What a check says about the present values stands; what a server
            // said about earlier ones may have changed.
            let mut blocked = link.has_error_from(ErrorSource::Check);
            self.each(|field| blocked |= field.has_check_error());
            if blocked {
                self.focus_first_error();
                return;
            }
            link.set_error(ErrorSource::Outside, None);
            self.0.submission.replace(Some(submission));
            link.set_phase(Phase::Checking);
            self.each(|field| field.finish_check());
            self.settle(false);
        })
    }

    /// Runs after a field changed or an asynchronous check ended.
    fn settle(&self, edited: bool) {
        untracked(|| {
            let link = &self.0.link;
            if edited {
                self.0.edited.set(true);
                link.set_error(ErrorSource::Outside, None);
                self.check_whole();
                self.cancel_submission();
            }
            if link.phase() != Phase::Checking || self.is_checking() {
                return;
            }
            let mut passed = true;
            self.each(|field| passed &= field.has_passed());
            let submission = self.0.submission.take();
            if passed && let Some(submission) = submission {
                submission(self);
            } else {
                link.set_phase(Phase::Idle);
                self.focus_first_error();
            }
        })
    }

    /// Takes back a submission that has not reached the application.
    fn cancel_submission(&self) {
        let submission = self.0.submission.take();
        if submission.is_some() {
            self.0.link.set_phase(Phase::Idle);
        }
    }

    fn check_whole(&self) {
        if T::CHECKS_WHOLE {
            let fields = &self.0.fields;
            let mut errors = T::Errors::default();
            T::read(fields, false).check(&mut errors);
            let form = T::write_errors(fields, errors, ErrorSource::Check);
            self.0.link.set_error(ErrorSource::Check, form);
        }
    }

    fn show_all(&self) {
        self.0.link.show_error();
        self.each(|field| field.show_error());
    }

    fn each(&self, mut visit: impl FnMut(&dyn FormControl)) {
        T::visit(&self.0.fields, &mut visit);
    }

    /// Reads every field, so that a build follows all of them.
    fn any(&self, mut test: impl FnMut(&dyn FormControl) -> bool) -> bool {
        self.0.link.bind();
        let mut found = false;
        self.each(|field| found |= test(field));
        found
    }
}

impl<T: TypedFormState> Clone for TypedForm<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: TypedFormState> Deref for TypedForm<T> {
    type Target = T::Fields;

    fn deref(&self) -> &Self::Target {
        &self.0.fields
    }
}

impl<T: TypedFormState + Default> Default for TypedForm<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: TypedFormState> fmt::Debug for TypedForm<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Printing the fields would subscribe the running build to them.
        write!(formatter, "TypedForm<{}>", type_name::<T>())
    }
}

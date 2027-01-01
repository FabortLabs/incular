//! One field of a typed form.

use std::{
    cell::{Cell, OnceCell, RefCell},
    fmt::{self, Display},
    future::Future,
    rc::Rc,
    time::Duration,
};

use incular_gestures::FocusNodeSubscription;
use incular_text::{
    TextEditingController, TextEditingSubscription, TextEditingValue, TextSelection,
};
use incular_widgets::{FieldBinding, FocusNode, TextFieldBinding};

use super::{
    link::{ErrorSource, FormLink, ShowErrors},
    text::TextValue,
};
use crate::{
    Signal, TaskHandle,
    executor::sleep,
    reactive::untracked,
    tasks::{BoxFuture, MaybeSend},
};

/// How long typing must pause before an asynchronous check starts.
const CHECK_PAUSE: Duration = Duration::from_millis(300);

type Check<T, E> = Rc<dyn Fn(&T) -> Result<(), E>>;
type AsyncCheck<T, E> = Rc<dyn Fn(T) -> BoxFuture<Result<(), E>>>;

/// How far the asynchronous check of the present value is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Progress {
    /// Not started, or failed, or the field has no such check.
    #[default]
    Open,
    /// Waits for typing to pause.
    Pausing,
    Running,
    Passed,
}

impl Progress {
    const fn is_pending(self) -> bool {
        matches!(self, Self::Pausing | Self::Running)
    }
}

/// What a value that was not typed does to the text field.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Write {
    /// Replaces the text, as when other data is shown.
    Replace,
    /// Leaves the caret where it is, as someone may be typing.
    Edit,
}

#[derive(Clone, PartialEq)]
struct FieldStatus<E> {
    /// From the text or the field's own checks.
    own: Option<E>,
    /// From the form's check of several fields.
    form: Option<E>,
    /// From the asynchronous check or a server.
    outside: Option<E>,
    /// The text is not a value, so the value is an older one.
    unparsed: bool,
    edited: bool,
    shown: bool,
    progress: Progress,
}

impl<E> FieldStatus<E> {
    const fn new(own: Option<E>) -> Self {
        Self {
            own,
            form: None,
            outside: None,
            unparsed: false,
            edited: false,
            shown: false,
            progress: Progress::Open,
        }
    }

    fn check_error(&self) -> Option<&E> {
        self.own.as_ref().or(self.form.as_ref())
    }

    fn error(&self) -> Option<&E> {
        self.check_error().or(self.outside.as_ref())
    }
}

struct TextState {
    controller: TextEditingController,
    /// The text that the value belongs to. The controller also reports
    /// selection changes and what the field itself writes.
    seen: RefCell<String>,
    /// Shows a value that was not typed: see [`Write`].
    write: Box<dyn Fn(Write)>,
    /// Whether a value waits for the input method to finish a word.
    waits: Cell<bool>,
    _edits: TextEditingSubscription,
}

struct FieldInner<T, E> {
    form: FormLink<E>,
    value: Signal<T>,
    initial: Signal<T>,
    status: Signal<FieldStatus<E>>,
    checks: RefCell<Vec<Check<T, E>>>,
    async_check: RefCell<Option<AsyncCheck<T, E>>>,
    task: RefCell<Option<TaskHandle>>,
    /// Tells the result for the present value from late ones.
    check_id: Cell<u64>,
    text: OnceCell<TextState>,
    focus: OnceCell<(FocusNode, FocusNodeSubscription)>,
    had_focus: Cell<bool>,
}

/// One value of a [`TypedForm`](super::TypedForm), with its checks, its error
/// and the state that a control needs to edit it.
///
/// Clones share the field. Reads inside a build subscribe to this field alone.
pub struct Field<T, E>(Rc<FieldInner<T, E>>);

impl<T, E> Clone for Field<T, E> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Clone + PartialEq + 'static, E: Clone + PartialEq + Send + 'static> Field<T, E> {
    #[doc(hidden)]
    #[must_use]
    pub fn new(value: T, form: &FormLink<E>) -> Self {
        Self(Rc::new(FieldInner {
            form: form.clone(),
            initial: Signal::new_framework(value.clone()),
            value: Signal::new_framework(value),
            status: Signal::new_framework(FieldStatus::new(None)),
            checks: RefCell::default(),
            async_check: RefCell::default(),
            task: RefCell::default(),
            check_id: Cell::default(),
            text: OnceCell::new(),
            focus: OnceCell::new(),
            had_focus: Cell::default(),
        }))
    }

    /// The value. While the text does not parse, this is the last one that did.
    #[must_use]
    pub fn get(&self) -> T {
        self.0.value.get()
    }

    /// Reads the value without copying it. `read` must not write this field.
    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        self.0.value.with(read)
    }

    /// [`Field::get`] without subscribing the running build or effect.
    #[must_use]
    pub fn get_untracked(&self) -> T {
        self.0.value.get_untracked()
    }

    /// Changes the value as an edit: checks run, and the text of a text field
    /// follows. The caret stays where it is, so `on_changed` may tidy up what
    /// was typed.
    pub fn set(&self, value: T) {
        untracked(|| {
            let unparsed = self.0.status.with_untracked(|status| status.unparsed);
            if !unparsed && self.0.value.with_untracked(|current| *current == value) {
                return;
            }
            self.0.value.set(value);
            self.write_text(Write::Edit);
            self.edited(None);
        })
    }

    /// [`Field::set`] for a change of the present value:
    /// `form.tags.update(|tags| tags.push(tag))`.
    pub fn update(&self, change: impl FnOnce(&mut T)) {
        let mut value = self.get_untracked();
        change(&mut value);
        self.set(value);
    }

    /// [`Field::set`] as a callback, for a control's change handler:
    /// `Switch::new(form.news.get()).on_changed(form.news.setter())`.
    pub fn setter(&self) -> impl Fn(T) + 'static {
        let field = self.clone();
        move |value| field.set(value)
    }

    /// The error, once it should show: see [`ShowErrors`].
    #[must_use]
    pub fn error(&self) -> Option<E> {
        self.0.form.bind();
        self.0.status.with(|status| {
            let error = status.error().filter(|_| status.shown);
            error.cloned()
        })
    }

    /// Whether the value differs from the unchanged one of the form.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        let unparsed = self.0.status.with(|status| status.unparsed);
        let initial = &self.0.initial;
        let differs = self.with(|value| initial.with(|initial| value != initial));
        unparsed || differs
    }

    /// Whether the asynchronous check waits for typing to pause, or runs.
    #[must_use]
    pub fn is_checking(&self) -> bool {
        self.0.form.bind();
        self.0.status.with(|status| status.progress.is_pending())
    }

    /// Whether the asynchronous check passed for this value, to show a tick.
    #[must_use]
    pub fn is_checked(&self) -> bool {
        self.0
            .status
            .with(|status| status.progress == Progress::Passed)
    }

    /// Adds a check that runs after every edit. The first check that fails
    /// gives the error. Call this where the form is created, not in a builder.
    ///
    /// `#[form(check = …)]` on the field does the same.
    pub fn check(&self, check: impl Fn(&T) -> Result<(), E> + 'static) -> &Self {
        untracked(|| {
            self.0.checks.borrow_mut().push(Rc::new(check));
            let unparsed = self.0.status.with_untracked(|status| status.unparsed);
            if !unparsed {
                let own = self.run_checks();
                self.0.status.update_if_changed(|status| status.own = own);
            }
            self
        })
    }

    /// Sets the check that has to wait, such as one that asks a server. Call
    /// this where the form is created, not in a builder.
    ///
    /// It runs once the other checks pass and typing pauses, and before a
    /// submission if it has not passed by then. An edit cancels it. The
    /// unchanged value is not checked: on a page that edits a profile, its own
    /// name is not taken.
    ///
    /// `#[form(check_async = …)]` on the field does the same. Use this where
    /// the check captures something, such as a client.
    pub fn check_async<Pending>(&self, check: impl Fn(T) -> Pending + 'static) -> &Self
    where
        Pending: Future<Output = Result<(), E>> + MaybeSend + 'static,
    {
        let check: AsyncCheck<T, E> = Rc::new(move |value| Box::pin(check(value)));
        self.0.async_check.replace(Some(check));
        self
    }

    /// The node that holds this field's focus. Give it to the control, or to
    /// a [`Focus`](incular_widgets::Focus) around it, so that the form can
    /// focus the field and see when editing ends.
    #[must_use]
    pub fn focus_node(&self) -> FocusNode {
        self.0.form.bind();
        let (node, _) = self.0.focus.get_or_init(|| {
            let node = FocusNode::new();
            let field = Rc::downgrade(&self.0);
            let changes = node.observe(move || {
                if let Some(field) = field.upgrade() {
                    Self(field).focus_changed();
                }
            });
            (node, changes)
        });
        node.clone()
    }

    /// Connects a control that does not edit text, such as
    /// `field::Root::new().bind(form.terms.binding())`.
    #[must_use]
    pub fn binding(&self) -> FieldBinding
    where
        E: Display,
    {
        let field = self.clone();
        FieldBinding::new(self.focus_node(), move || {
            field.error().map(|error| error.to_string())
        })
    }

    /// The text being edited, for a text field.
    #[must_use]
    pub fn text(&self) -> TextEditingController
    where
        T: TextValue<E>,
    {
        self.0.form.bind();
        let text = self.0.text.get_or_init(|| {
            let shown = self.0.value.with_untracked(T::to_text);
            let controller = TextEditingController::with_text(shown.clone());
            let (field, writer) = (Rc::downgrade(&self.0), Rc::downgrade(&self.0));
            TextState {
                seen: RefCell::new(shown),
                write: Box::new(move |write| {
                    if let Some(field) = writer.upgrade() {
                        Self(field).show_value(write);
                    }
                }),
                waits: Cell::default(),
                _edits: controller.observe(move |value| {
                    if let Some(field) = field.upgrade() {
                        Self(field).text_changed(&value.text);
                    }
                }),
                controller,
            }
        });
        text.controller.clone()
    }

    fn text_changed(&self, text: &str)
    where
        T: TextValue<E>,
    {
        untracked(|| {
            let Some(state) = self.0.text.get() else {
                return;
            };
            if *state.seen.borrow() == text {
                if state.waits.get() {
                    self.show_value(Write::Edit);
                }
                return;
            }
            state.waits.set(false);
            text.clone_into(&mut state.seen.borrow_mut());
            match T::from_text(text) {
                Ok(value) => {
                    self.0.value.set(value);
                    self.edited(None);
                }
                Err(error) => self.edited(Some(error)),
            }
        })
    }

    fn show_value(&self, write: Write)
    where
        T: TextValue<E>,
    {
        let Some(state) = self.0.text.get() else {
            return;
        };
        let controller = &state.controller;
        let text = self.0.value.with_untracked(T::to_text);
        // Without a selection nobody edits here yet.
        let selection = controller
            .selection_if_set()
            .filter(|_| write == Write::Edit);
        let differs = *state.seen.borrow() != text;
        let composes = controller.composing().is_some() || controller.preedit().is_some();
        state.waits.set(differs && composes && selection.is_some());
        if !differs || state.waits.get() {
            return;
        }
        let old = state.seen.replace(text.clone());
        let Some(selection) = selection else {
            controller.set_text(text);
            return;
        };
        let moved = |at| caret_after(&old, &text, at);
        let selection = TextSelection::new(moved(selection.base), moved(selection.extent));
        controller.set_value(TextEditingValue::new(text).with_selection(selection));
    }

    fn write_text(&self, write: Write) {
        if let Some(text) = self.0.text.get() {
            (text.write)(write);
        }
    }

    fn run_checks(&self) -> Option<E> {
        let checks = self.0.checks.borrow().clone();
        let value = self.0.value.get_untracked();
        checks.iter().find_map(|check| check(&value).err())
    }

    fn edited(&self, unparsed: Option<E>) {
        self.cancel_check();
        let is_unparsed = unparsed.is_some();
        let own = unparsed.or_else(|| self.run_checks());
        let show = self.0.form.show_errors() == ShowErrors::WhileEditing;
        self.0.status.update_if_changed(|status| {
            status.own = own;
            status.outside = None;
            status.unparsed = is_unparsed;
            status.edited = true;
            status.shown |= show;
            status.progress = Progress::Open;
        });
        // The form's own check may find an error in this field.
        self.0.form.changed(true);
        self.start_check(CHECK_PAUSE);
    }

    fn focus_changed(&self) {
        let Some((node, _)) = self.0.focus.get() else {
            return;
        };
        let has_focus = untracked(|| node.has_focus());
        let left = self.0.had_focus.replace(has_focus) && !has_focus;
        if left && self.0.form.show_errors() == ShowErrors::AfterEditing {
            self.0
                .status
                .update_if_changed(|status| status.shown |= status.edited);
        }
    }

    fn set_progress(&self, progress: Progress) {
        self.0
            .status
            .update_if_changed(|status| status.progress = progress);
    }

    fn cancel_check(&self) -> u64 {
        if let Some(task) = self.0.task.take() {
            task.cancel();
        }
        let id = self.0.check_id.get().wrapping_add(1);
        self.0.check_id.set(id);
        id
    }

    /// Whether the present value still needs its asynchronous check.
    fn needs_check(&self) -> bool {
        let (value, initial) = (&self.0.value, &self.0.initial);
        self.0.async_check.borrow().is_some()
            && value.with_untracked(|value| initial.with_untracked(|initial| value != initial))
            && self.0.status.with_untracked(|status| {
                status.check_error().is_none() && status.progress != Progress::Passed
            })
    }

    fn start_check(&self, pause: Duration) {
        if !self.needs_check() {
            return;
        }
        let id = self.cancel_check();
        self.set_progress(Progress::Pausing);
        let weak = Rc::downgrade(&self.0);
        let current = move || weak.upgrade().filter(|field| field.check_id.get() == id);
        if pause.is_zero() {
            self.run_async_check(current);
            return;
        }
        self.0.form.run(move |spawner, scope| {
            let Some(field) = current() else {
                return;
            };
            let task = spawner.spawn_into_in(scope, sleep(pause), move |_, _| {
                if let Some(field) = current() {
                    Self(field).run_async_check(current);
                }
            });
            field.task.replace(Some(task));
        });
    }

    fn run_async_check(&self, current: impl Fn() -> Option<Rc<FieldInner<T, E>>> + 'static) {
        self.set_progress(Progress::Running);
        self.0.form.run(move |spawner, scope| {
            let Some(field) = current() else {
                return;
            };
            let check = field.async_check.borrow().clone();
            let check = check.expect("a started check exists");
            let result = check(field.value.get_untracked());
            let task = spawner.spawn_into_in(scope, result, move |result, _| {
                let Some(field) = current() else {
                    return;
                };
                field.task.take();
                // Whoever waited for the answer wants to see it.
                let shows = field.form.show_errors() != ShowErrors::OnSubmit;
                let (progress, error) = match result {
                    Ok(Ok(())) => (Progress::Passed, None),
                    Ok(Err(error)) => (Progress::Open, Some(error)),
                    Err(failure) => {
                        tracing::error!(?failure, "a form field's check did not finish");
                        (Progress::Open, None)
                    }
                };
                field.status.update_if_changed(|status| {
                    status.progress = progress;
                    status.shown |= shows && error.is_some();
                    status.outside = error;
                });
                field.form.changed(false);
            });
            field.task.replace(Some(task));
        });
    }

    /// Back to the first look of the field, with the value it has now.
    fn renew(&self) {
        self.cancel_check();
        self.write_text(Write::Replace);
        let own = self.run_checks();
        self.0.status.set(FieldStatus::new(own));
    }

    #[doc(hidden)]
    #[must_use]
    pub fn copy(&self, track: bool) -> T {
        if track {
            self.0.value.get()
        } else {
            self.0.value.get_untracked()
        }
    }

    #[doc(hidden)]
    pub fn write_initial(&self, value: T, replace: bool) {
        self.0.initial.set(value.clone());
        if replace {
            self.0.value.set(value);
            self.renew();
        }
    }

    /// The error, whether it shows or not.
    #[doc(hidden)]
    #[must_use]
    pub fn known_error(&self) -> Option<E> {
        self.0.status.with(|status| status.error().cloned())
    }

    #[doc(hidden)]
    pub fn write_error(&self, error: Option<E>, source: ErrorSource) {
        self.0.status.update_if_changed(|status| match source {
            ErrorSource::Check => status.form = error,
            ErrorSource::Outside => {
                status.shown |= error.is_some();
                status.outside = error;
            }
        });
    }
}

/// What a form does with each field, whatever its type.
#[doc(hidden)]
pub trait FormControl {
    fn has_error(&self) -> bool;
    /// Whether a check of the present value failed, as opposed to a server.
    fn has_check_error(&self) -> bool;
    fn is_dirty(&self) -> bool;
    fn is_checking(&self) -> bool;
    /// Whether nothing speaks against submitting this value.
    fn has_passed(&self) -> bool;
    fn show_error(&self);
    /// Starts the asynchronous check now, unless it runs or has passed.
    fn finish_check(&self);
    fn reset(&self);
    /// The node to focus, if the field is on the page.
    fn attached_node(&self) -> Option<FocusNode>;
}

impl<T: Clone + PartialEq + 'static, E: Clone + PartialEq + Send + 'static> FormControl
    for Field<T, E>
{
    fn has_error(&self) -> bool {
        self.0.status.with(|status| status.error().is_some())
    }

    fn has_check_error(&self) -> bool {
        self.0
            .status
            .with_untracked(|status| status.check_error().is_some())
    }

    fn is_dirty(&self) -> bool {
        self.is_dirty()
    }

    fn is_checking(&self) -> bool {
        self.is_checking()
    }

    fn has_passed(&self) -> bool {
        !self.has_error() && !self.needs_check()
    }

    fn show_error(&self) {
        self.0
            .status
            .update_if_changed(|status| status.shown = true);
    }

    fn finish_check(&self) {
        self.write_error(None, ErrorSource::Outside);
        let progress = self.0.status.with_untracked(|status| status.progress);
        if progress != Progress::Running {
            self.start_check(Duration::ZERO);
        }
    }

    fn reset(&self) {
        self.0.value.set(self.0.initial.get_untracked());
        self.renew();
    }

    fn attached_node(&self) -> Option<FocusNode> {
        let (node, _) = self.0.focus.get()?;
        node.is_attached().then(|| node.clone())
    }
}

/// Where the caret goes when `new` replaces `old`: after the same text if that
/// is unchanged, and otherwise before the same number of bytes.
fn caret_after(old: &str, new: &str, caret: usize) -> usize {
    let same = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(old, new)| old == new);
    let same = same.count();
    if caret <= same {
        caret
    } else {
        let after = old.len().saturating_sub(caret);
        new.len().saturating_sub(after).max(same)
    }
}

impl<T, E> From<&Field<T, E>> for FieldBinding
where
    T: Clone + PartialEq + 'static,
    E: Clone + PartialEq + Send + Display + 'static,
{
    fn from(field: &Field<T, E>) -> Self {
        field.binding()
    }
}

impl<T, E> From<&Field<T, E>> for TextFieldBinding
where
    T: TextValue<E> + Clone + PartialEq + 'static,
    E: Clone + PartialEq + Send + Display + 'static,
{
    fn from(field: &Field<T, E>) -> Self {
        Self::new(field.text(), field.binding())
    }
}

impl<T, E> fmt::Debug for Field<T, E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Printing the value would subscribe the running build to it.
        formatter.debug_struct("Field").finish_non_exhaustive()
    }
}

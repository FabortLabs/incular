//! Text-only restoration for Flutter-style restorable editor properties.

use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};

use incular_core::{
    RestorationKey, RestorationScope,
    reactivity::{DependencySource, Subscription},
};
use incular_text::{TextEditingController, TextEditingSubscription, TextEditingValue};
use serde_json::Value;

use super::{
    RestorablePropertyDisposed, RestorableScopeChange, RestorableScopeUpdate, RestorableString,
    RestorableValueAccessError,
};

/// An editing controller whose checkpoint contains only committed text.
/// The live controller still owns the selection and input method ranges.
/// Restoring saved text installs a new controller with those ranges unset.
#[derive(Clone)]
pub struct RestorableTextEditingController(Rc<Property>);

struct Property {
    key: RestorationKey,
    initial: TextEditingValue,
    editor: RefCell<Editor>,
    changes: DependencySource,
    notifications: OnceCell<EditNotifications>,
}

#[derive(Default)]
struct EditNotifications {
    listeners: DependencySource,
    forwarder: RefCell<Option<TextEditingSubscription>>,
}

impl EditNotifications {
    fn bind(&self, editor: &Editor) {
        let next = editor.persistence.as_ref().map(|_| {
            let listeners = self.listeners.clone();
            editor.controller.observe(move |_| listeners.notify())
        });
        self.forwarder.replace(next);
    }
}

struct Editor {
    controller: TextEditingController,
    text: RestorableString,
    persistence: Option<TextEditingSubscription>,
}

impl Editor {
    fn new(controller: TextEditingController, text: RestorableString) -> Self {
        let stored = text.clone();
        let persistence = controller.observe(move |value| {
            // Selection and composing changes notify controller listeners
            // but don't change the serialized value or request a save.
            if stored
                .signal
                .with_untracked(|previous| *previous != value.text)
            {
                stored.set(value.text.clone());
            }
        });
        Self {
            controller,
            text,
            persistence: Some(persistence),
        }
    }

    fn in_scope(scope: RestorationScope, key: RestorationKey, initial: &TextEditingValue) -> Self {
        let (value, controller) = match RestorableString::read(&scope, &key) {
            Some(value) => {
                let controller = TextEditingController::with_text(value.clone());
                (value, controller)
            }
            None => {
                let text = initial.text.clone();
                scope.set_json(&key, Value::String(text.clone()));
                (text, TextEditingController::from_value(initial.clone()))
            }
        };
        Self::new(
            controller,
            RestorableString::from_scoped_value(scope, key, value),
        )
    }
}

impl RestorableTextEditingController {
    /// Creates a controller with local edits and no persistence target yet.
    #[must_use]
    pub fn detached(key: RestorationKey, initial: TextEditingValue) -> Self {
        let editor = Editor::new(
            TextEditingController::from_value(initial.clone()),
            RestorableString::detached(key.clone(), initial.text.clone()),
        );
        Self::new(key, initial, editor)
    }

    /// Loads saved text if present, otherwise preserving the complete initial
    /// editing value and seeding its text. Even saved text equal to the
    /// initial text clears the initial selection and composing range.
    /// Create this outside pure builds because it may write the default.
    #[must_use]
    pub fn from_scope(
        scope: RestorationScope,
        key: RestorationKey,
        initial: TextEditingValue,
    ) -> Self {
        let editor = Editor::in_scope(scope, key.clone(), &initial);
        Self::new(key, initial, editor)
    }

    fn new(key: RestorationKey, initial: TextEditingValue, editor: Editor) -> Self {
        Self(Rc::new(Property {
            key,
            initial,
            editor: RefCell::new(editor),
            changes: DependencySource::default(),
            notifications: OnceCell::new(),
        }))
    }

    /// Observes actual editing value changes, including selection and
    /// composition, without persisting those transient ranges.
    /// The returned token follows a replacement controller after rollback.
    /// The rollback itself does not emit an editing notification.
    pub fn observe(&self, listener: impl Fn() + 'static) -> Subscription {
        let notifications = self.0.notifications.get_or_init(|| {
            let notifications = EditNotifications::default();
            notifications.bind(&self.0.editor.borrow());
            notifications
        });
        let owner = Rc::downgrade(&self.0);
        notifications.listeners.subscribe((), move || {
            if owner
                .upgrade()
                .is_some_and(|owner| owner.editor.borrow().persistence.is_some())
            {
                listener();
            }
        })
    }

    /// Returns the current live controller. A mounted builder using this
    /// getter is notified if restoration replaces the controller.
    #[must_use]
    pub fn controller(&self) -> TextEditingController {
        self.0.changes.track();
        self.0.editor.borrow().controller.clone()
    }

    /// Returns the live controller only while it has a registration.
    /// Previously returned controllers are independent local editor handles.
    pub fn registered_controller(
        &self,
    ) -> Result<TextEditingController, RestorableValueAccessError> {
        let editor = self.0.editor.borrow();
        editor.text.require_registered_value()?;
        self.0.changes.track();
        Ok(editor.controller.clone())
    }

    /// Attaches to a scope or detaches from persistence. If a saved string
    /// exists, the live owner receives a new controller. Otherwise its
    /// existing controller and selection stay intact and the live text is saved.
    /// Call this from an event or dependency effect, not a pure widget build.
    pub fn rebind_scope(&self, next: Option<RestorationScope>) -> bool {
        let text = self.0.editor.borrow().text.clone();
        match text.change_scope(next, RestorableScopeChange::Restore) {
            RestorableScopeUpdate::Unchanged => false,
            RestorableScopeUpdate::Rebound => true,
            RestorableScopeUpdate::Restored => {
                let controller = TextEditingController::with_text(text.get());
                self.replace(Editor::new(controller, text));
                true
            }
        }
    }

    /// Explicitly restores a checkpoint, even at the same scope address.
    /// When absent, restores the original full editing value instead of
    /// moving the live text into the checkpoint. Call outside pure builds.
    pub fn restore_checkpoint(&self, scope: RestorationScope) -> bool {
        if self.0.editor.borrow().persistence.is_none() {
            return false;
        }
        self.replace(Editor::in_scope(scope, self.0.key.clone(), &self.0.initial));
        true
    }

    fn replace(&self, next: Editor) {
        if let Some(notifications) = self.0.notifications.get() {
            notifications.bind(&next);
        }
        let old = self.0.editor.replace(next);
        drop(old);
        self.0.changes.notify();
    }

    /// Stops persisting edits across every clone without deleting saved text.
    /// Previously returned controller handles remain usable as local editors.
    pub fn dispose(&self) -> Result<(), RestorablePropertyDisposed> {
        let persistence = {
            let mut editor = self.0.editor.borrow_mut();
            editor.text.dispose()?;
            editor.persistence.take()
        };
        drop(persistence);
        if let Some(notifications) = self.0.notifications.get() {
            notifications.forwarder.take();
        }
        Ok(())
    }
}

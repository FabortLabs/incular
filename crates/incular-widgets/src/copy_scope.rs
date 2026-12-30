//! Copy and Select All for focused widgets whose selection is not text.

use std::rc::Rc;

use crate::Widget;

/// Answers the platform's Copy and Select All shortcuts while focus is on
/// `child` or below it.
///
/// Text fields and selectable text inside keep their own shortcuts. Use this
/// for a selection the framework does not know about, such as the cells of a
/// table: the text that `copy` returns goes to the clipboard of the window.
///
/// ```
/// use incular_widgets::{CopyScope, Focus, Text};
///
/// let rows = CopyScope::new(
///     Focus::new(Text::new("Two rows selected")),
///     || Some("first\nsecond".to_owned()),
/// );
/// ```
#[derive(Clone)]
pub struct CopyScope {
    child: Widget,
    callbacks: CopyCallbacks,
}

#[derive(Clone)]
pub(crate) struct CopyCallbacks {
    pub(crate) copy: Rc<dyn Fn() -> Option<String>>,
    pub(crate) select_all: Option<Rc<dyn Fn()>>,
}

impl CopyScope {
    /// `copy` returns the selected content as text, or `None` to leave the
    /// clipboard as it is.
    #[must_use]
    pub fn new(child: impl Into<Widget>, copy: impl Fn() -> Option<String> + 'static) -> Self {
        Self {
            child: child.into(),
            callbacks: CopyCallbacks {
                copy: Rc::new(copy),
                select_all: None,
            },
        }
    }

    /// Runs on Select All. Without it the shortcut goes on to the scopes
    /// further out.
    #[must_use]
    pub fn on_select_all(mut self, callback: impl Fn() + 'static) -> Self {
        self.callbacks.select_all = Some(Rc::new(callback));
        self
    }
}

impl From<CopyScope> for Widget {
    fn from(scope: CopyScope) -> Self {
        Self::environment_scope_with_notification(scope.callbacks, scope.child, |_, _| false)
    }
}

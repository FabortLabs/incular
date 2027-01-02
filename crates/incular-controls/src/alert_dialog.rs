//! Alert-dialog compound surface.
//!
//! An open one lies over the whole window, wherever its [`Root`] is in the page:
//! the page below gets no clicks and no focus. A screen reader skips what comes
//! before the [`Root`], so put it after the page, in the same `Stack`. Escape and
//! the system's Back ask `on_open_change` to close it; a click outside does not.

use crate::modal::{close, dialog};
pub use crate::popup::{Arrow, Close, Description, Popup, Positioner, Title, Trigger};
use incular_core::Color;
use incular_semantics::Role;
use incular_widgets::{Center, SizedBox, Widget, internal::Modal};
use std::rc::Rc;
use typed_builder::TypedBuilder;

pub use crate::popup::Portal;

#[derive(Clone, TypedBuilder)]
pub struct Root {
    #[builder(default = false)]
    open: bool,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(default, setter(strip_option, into))]
    label: Option<String>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(bool) + 'static>>
            where
                F: Fn(bool) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_open_change: Option<Rc<dyn Fn(bool) + 'static>>,
}

impl Default for Root {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Root {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn open(mut self, value: bool) -> Self {
        self.open = value;
        self
    }

    #[must_use]
    pub fn default_open(self, value: bool) -> Self {
        self.open(value)
    }

    /// What it shows, in the middle of the window. To place it elsewhere, wrap
    /// it in an `Align` or a `Padding` that fills the window.
    #[must_use]
    pub fn child(mut self, value: impl Into<Widget>) -> Self {
        self.child = Some(value.into());
        self
    }

    /// What a screen reader calls it, such as its title.
    #[must_use]
    pub fn label(mut self, value: impl Into<String>) -> Self {
        self.label = Some(value.into());
        self
    }

    #[must_use]
    pub fn on_open_change(mut self, callback: impl Fn(bool) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
}

impl From<Root> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Root) -> Self {
        let nothing = || SizedBox::shrink().into();
        let modal = value.open.then(|| {
            let child = value.child.unwrap_or_else(nothing);
            let change = value.on_open_change;
            let dialog = dialog(child, Role::AlertDialog, value.label, change.clone());
            Modal {
                content: Center::new(dialog).into(),
                barrier_color: Color::TRANSPARENT,
                barrier_dismissible: false,
                escape_dismissible: true,
                close: Rc::new(close(change)),
            }
        });
        Modal::over(nothing(), modal)
    }
}

pub type Viewport = Popup;
pub type Backdrop = Portal;

//! Widgets and callbacks made straight from a [`Signal`].
//!
//! Each takes the signal by reference and keeps its own handle, so an
//! application does not clone the signal before every closure.

use incular_core::Color;
use incular_widgets::{
    Builder, Center, FocusScope, ModalBarrier, OverlayPortal, Positioned, Stack,
    TransientDismissPolicy, Widget, widgets,
};

use crate::Signal;

/// Flutter's `Colors.black54`, the barrier of a Material dialog.
const DIALOG_BARRIER: Color = Color::rgba(0, 0, 0, 138);

impl<T: 'static> Signal<T> {
    /// A widget built from the current value. A change rebuilds this widget
    /// and nothing around it.
    ///
    /// `build` borrows the value, so it must not write this signal. To build
    /// from several signals, read them in a [`Builder`].
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn watch<W: Into<Widget>>(&self, build: impl Fn(&T) -> W + 'static) -> Widget {
        let signal = self.clone();
        Builder::new(move |_| signal.with(|value| build(value).into())).into()
    }

    /// A callback that replaces the value with the one it is given:
    /// `Switch::new(on.get()).on_changed(on.setter())`.
    #[must_use]
    pub fn setter(&self) -> impl Fn(T) + Clone + use<T>
    where
        T: PartialEq,
    {
        let signal = self.clone();
        move |value| {
            signal.set(value);
        }
    }

    /// A callback that sets one fixed value:
    /// `TextButton::new("Home").on_pressed(tab.set_to(0))`.
    #[must_use]
    pub fn set_to(&self, value: T) -> impl Fn() + Clone + use<T>
    where
        T: Clone + PartialEq,
    {
        let signal = self.clone();
        move || {
            signal.set(value.clone());
        }
    }

    /// A callback that changes the value in place:
    /// `FilledButton::new("Add").on_pressed(count.update_with(|n| *n += 1))`.
    #[must_use]
    pub fn update_with<F: Fn(&mut T) + 'static>(&self, change: F) -> impl Fn() + use<T, F> {
        let signal = self.clone();
        move || signal.update(&change)
    }
}

impl Signal<bool> {
    /// `child` with a modal dialog over the window while this signal is true.
    ///
    /// `build` makes the dialog when it opens. A press outside it, Escape and
    /// Android's back button set the signal to false; a button inside does
    /// the same with [`Self::set_to`]. The tree needs an overlay, which
    /// `MaterialApp` and `WidgetsApp` provide.
    ///
    /// ```ignore
    /// asking.dialog(page, {
    ///     let close = asking.set_to(false);
    ///     move || {
    ///         AlertDialog::new()
    ///             .title("Sign out?")
    ///             .action(TextButton::new("Cancel").on_pressed(close.clone()))
    ///     }
    /// })
    /// ```
    #[must_use]
    pub fn dialog<W: Into<Widget>>(
        &self,
        child: impl Into<Widget>,
        build: impl Fn() -> W + 'static,
    ) -> Widget {
        let open = self.clone();
        let child = child.into();
        Builder::new(move |_| {
            let portal = OverlayPortal::new(child.clone());
            if !open.get() {
                return portal.show(false).into();
            }
            let barrier = ModalBarrier::new()
                .color(DIALOG_BARRIER)
                .on_dismiss(open.set_to(false));
            let close = open.set_to(false);
            let portal = portal
                .overlay_child(Stack::new(widgets![
                    Positioned::fill(barrier),
                    FocusScope::new(Center::new(build())),
                ]))
                .dismiss_policy(TransientDismissPolicy {
                    outside_pointer: false,
                    escape: true,
                    back: true,
                    focus_loss: false,
                    parent_deactivation: false,
                })
                .on_dismiss(move |_| close())
                .show(true);
            Widget::from(portal).block_semantics()
        })
        .into()
    }
}

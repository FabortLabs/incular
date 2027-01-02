//! Retained application title and window-switcher metadata.

use super::{Widget, WindowController};
use crate::tree::RetainedState;
use incular_core::{Color, reactivity::DependencySource};
use incular_platform::ApplicationSwitcherDescription;
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
};

/// Title metadata made available to descendants and platform bridges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleData {
    pub title: String,
    pub color: Color,
}

impl TitleData {
    /// The Flutter platform-channel representation never sends a null label.
    #[must_use]
    pub fn application_switcher_description(&self) -> ApplicationSwitcherDescription {
        ApplicationSwitcherDescription {
            label: Some(self.title.clone()),
            primary_color: Some(u32::from_be_bytes([
                self.color.alpha,
                self.color.red,
                self.color.green,
                self.color.blue,
            ])),
        }
    }
}

/// Error returned when Flutter-compatible opaque title color is violated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TitleError {
    #[error("application title color must be opaque")]
    TransparentColor,
}

/// Runtime/platform bridge for retained title metadata.
pub trait WindowChromeSink: 'static {
    /// Applies the native window title.  `false` means the backend has no
    /// title capability or rejected the update.
    fn set_title(&self, title: &str) -> bool;

    /// Applies the application-switcher color when supported.  The default is
    /// a deterministic no-op for platforms without this concept.
    fn set_application_color(&self, _color: Color) -> bool {
        false
    }

    /// Publishes one mounted title change. Hosts with a combined switcher
    /// operation can override this to transmit both fields in one message.
    /// The desktop fallback only changes the fields that differ.
    fn set_application_switcher_description(
        &self,
        current: &TitleData,
        previous: Option<&TitleData>,
    ) {
        if previous.is_none_or(|last| last.title != current.title) {
            self.set_title(&current.title);
        }
        if previous.is_none_or(|last| last.color != current.color) {
            self.set_application_color(current.color);
        }
    }
}

/// Explicit no-op chrome sink for headless or unsupported platforms.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWindowChromeSink;

impl WindowChromeSink for NoopWindowChromeSink {
    fn set_title(&self, _title: &str) -> bool {
        false
    }
}

struct TitleState {
    data: TitleData,
    sink: Option<Rc<dyn WindowChromeSink>>,
    last_sent_title: Option<String>,
    last_sent_color: Option<Color>,
    revision: u64,
    changes: DependencySource,
}

impl TitleState {
    fn revise(&mut self) -> DependencySource {
        self.revision = self.revision.checked_add(1).expect("revision exhausted");
        self.changes.clone()
    }
}

/// Retained title owner shared by `Title` rebuilds and a native window bridge.
#[derive(Clone)]
pub struct TitleController {
    state: Rc<RefCell<TitleState>>,
}

impl fmt::Debug for TitleController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TitleController")
            .field("data", &self.data())
            .field("revision", &self.revision())
            .finish()
    }
}

impl TitleController {
    /// Creates a title controller with an opaque color.
    pub fn try_new(title: impl Into<String>, color: Color) -> Result<Self, TitleError> {
        if color.alpha != u8::MAX {
            return Err(TitleError::TransparentColor);
        }
        Ok(Self {
            state: Rc::new(RefCell::new(TitleState {
                data: TitleData {
                    title: title.into(),
                    color,
                },
                sink: None,
                last_sent_title: None,
                last_sent_color: None,
                revision: 0,
                changes: DependencySource::default(),
            })),
        })
    }

    /// Creates a title controller and panics on an invalid transparent color,
    /// matching Flutter's debug assertion for `Title.color`.
    #[must_use]
    pub fn new(title: impl Into<String>, color: Color) -> Self {
        Self::try_new(title, color).expect("Title color must be opaque")
    }

    #[must_use]
    pub fn data(&self) -> TitleData {
        let state = self.state.borrow();
        state.changes.track();
        state.data.clone()
    }

    #[must_use]
    pub fn title(&self) -> String {
        self.state.borrow().data.title.clone()
    }

    #[must_use]
    pub fn color(&self) -> Color {
        self.state.borrow().data.color
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    /// Binds/rebinds a platform sink and immediately applies retained values.
    pub fn bind_sink(&self, sink: Rc<dyn WindowChromeSink>) {
        {
            let mut state = self.state.borrow_mut();
            if state
                .sink
                .as_ref()
                .is_none_or(|old| !Rc::ptr_eq(old, &sink))
            {
                state.sink = Some(sink);
                state.last_sent_title = None;
                state.last_sent_color = None;
            }
        }
        self.synchronize();
    }

    /// Removes the platform sink while retaining title state.
    pub fn unbind_sink(&self) {
        let mut state = self.state.borrow_mut();
        state.sink = None;
        state.last_sent_title = None;
        state.last_sent_color = None;
    }

    /// Retains a new title and applies it once to the bound sink.
    pub fn set_title(&self, title: impl Into<String>) -> bool {
        let title = title.into();
        let changes = {
            let mut state = self.state.borrow_mut();
            if state.data.title == title {
                return false;
            }
            state.data.title = title;
            state.last_sent_title = None;
            state.revise()
        };
        self.synchronize();
        changes.notify();
        true
    }

    /// Retains a new opaque switcher color and applies it when supported.
    pub fn set_color(&self, color: Color) -> Result<bool, TitleError> {
        if color.alpha != u8::MAX {
            return Err(TitleError::TransparentColor);
        }
        let changes = {
            let mut state = self.state.borrow_mut();
            if state.data.color == color {
                return Ok(false);
            }
            state.data.color = color;
            state.last_sent_color = None;
            state.revise()
        };
        self.synchronize();
        changes.notify();
        Ok(true)
    }

    /// Updates both retained fields atomically before synchronizing.
    pub fn set(&self, title: impl Into<String>, color: Color) -> Result<bool, TitleError> {
        if color.alpha != u8::MAX {
            return Err(TitleError::TransparentColor);
        }
        let title = title.into();
        let changes = {
            let mut state = self.state.borrow_mut();
            if state.data.title == title && state.data.color == color {
                return Ok(false);
            }
            if state.data.title != title {
                state.last_sent_title = None;
            }
            if state.data.color != color {
                state.last_sent_color = None;
            }
            state.data = TitleData { title, color };
            state.revise()
        };
        self.synchronize();
        changes.notify();
        Ok(true)
    }

    /// Applies only retained values not already accepted by the current sink.
    pub fn synchronize(&self) {
        let (sink, data, title_needed, color_needed) = {
            let state = self.state.borrow();
            let Some(sink) = state.sink.clone() else {
                return;
            };
            (
                sink,
                state.data.clone(),
                state.last_sent_title.as_deref() != Some(state.data.title.as_str()),
                state.last_sent_color != Some(state.data.color),
            )
        };
        let title_applied = !title_needed || sink.set_title(&data.title);
        let color_applied = !color_needed || sink.set_application_color(data.color);
        let mut state = self.state.borrow_mut();
        if state
            .sink
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, &sink))
        {
            if title_needed && title_applied && state.data.title == data.title {
                state.last_sent_title = Some(data.title);
            }
            if color_needed && color_applied && state.data.color == data.color {
                state.last_sent_color = Some(data.color);
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct MountedTitle {
    last: RefCell<Option<(Rc<dyn WindowChromeSink>, TitleData)>>,
    /// What the containing window was told, without a sink.
    described: RefCell<Option<(WindowController, TitleData)>>,
}

impl RetainedState for MountedTitle {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl MountedTitle {
    fn publish(&self, sink: &Rc<dyn WindowChromeSink>, data: &TitleData) {
        let previous = {
            let mut last = self.last.borrow_mut();
            let previous = last.as_ref().filter(|(bound, _)| Rc::ptr_eq(bound, sink));
            if previous.is_some_and(|(_, sent)| sent == data) {
                return;
            }
            let previous = previous.map(|(_, sent)| sent.clone());
            *last = Some((sink.clone(), data.clone()));
            previous
        };
        sink.set_application_switcher_description(data, previous.as_ref());
    }

    fn describe(&self, window: WindowController, data: &TitleData) {
        let current = Some((window, data.clone()));
        if *self.described.borrow() == current {
            return;
        }
        if let Some((window, data)) = &current {
            window.set_switcher_description(data.application_switcher_description());
        }
        self.described.replace(current);
    }
}

/// The mounted view has no Title widget. When semantics has published a
/// root, tooling can attach this finding to that node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Expected to find at least one Title widget, but none was found.")]
pub struct MissingApplicationTitle {
    pub semantic_root: Option<incular_semantics::SemanticNodeId>,
}

/// A retained title wrapper analogous to Flutter's `Title` widget.
#[derive(Clone)]
pub struct Title {
    controller: TitleController,
    child: Widget,
    sink: Option<Rc<dyn WindowChromeSink>>,
}

impl fmt::Debug for Title {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Title")
            .field("controller", &self.controller)
            .field("child", &self.child)
            .field("has_sink", &self.sink.is_some())
            .finish()
    }
}

impl Title {
    /// Creates a title wrapper with an opaque native switcher color.
    #[must_use]
    pub fn new(title: impl Into<String>, color: Color, child: impl Into<Widget>) -> Self {
        Self {
            controller: TitleController::new(title, color),
            child: child.into(),
            sink: None,
        }
    }

    /// Creates a title wrapper with Flutter's default empty label.
    #[must_use]
    pub fn untitled(color: Color, child: impl Into<Widget>) -> Self {
        Self::new("", color, child)
    }

    /// Creates a title wrapper using the conventional opaque black metadata.
    #[must_use]
    pub fn simple(title: impl Into<String>, child: impl Into<Widget>) -> Self {
        Self::new(title, Color::BLACK, child)
    }

    /// Fallible constructor for application configuration paths.
    pub fn try_new(
        title: impl Into<String>,
        color: Color,
        child: impl Into<Widget>,
    ) -> Result<Self, TitleError> {
        Ok(Self {
            controller: TitleController::try_new(title, color)?,
            child: child.into(),
            sink: None,
        })
    }

    /// Uses a controller whose values can be changed after widget creation.
    #[must_use]
    pub fn with_controller(mut self, controller: TitleController) -> Self {
        self.controller = controller;
        self
    }

    /// Selects a native chrome sink that is first updated when mounted.
    #[must_use]
    pub fn with_sink(mut self, sink: Rc<dyn WindowChromeSink>) -> Self {
        self.sink = Some(sink);
        self
    }

    #[must_use]
    pub fn controller(&self) -> TitleController {
        self.controller.clone()
    }

    #[must_use]
    pub fn data(&self) -> TitleData {
        self.controller.data()
    }

    /// Builds a transparent retained scope while keeping native updates live.
    #[must_use]
    pub fn into_widget(self) -> Widget {
        let Self {
            controller,
            child,
            sink,
        } = self;
        Widget::mount_scoped_builder(
            |_| MountedTitle::default(),
            move |state, context| {
                let data = controller.data();
                if let Some(sink) = &sink {
                    state.publish(sink, &data);
                } else {
                    state.last.take();
                    controller.synchronize();
                    if let Some(window) = WindowController::maybe_of(context) {
                        state.describe(window, &data);
                    }
                }
                Widget::environment_scope(data, child.clone())
            },
        )
    }

    /// Alias for [`Self::into_widget`].
    #[must_use]
    pub fn widget(self) -> Widget {
        self.into_widget()
    }
}

impl From<Title> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Title) -> Self {
        value.into_widget()
    }
}

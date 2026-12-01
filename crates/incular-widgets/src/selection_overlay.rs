//! A renderer-neutral selection overlay for custom selectable widgets.

#[cfg(debug_assertions)]
use std::cell::RefCell;
use std::{cell::Cell, rc::Rc};

use incular_config::Clip;
use incular_core::reactivity::DependencySource;

use crate::{
    BuildContext, Builder, OverlayPortal, Positioned, Stack, StackFit, TextSelectionHandle,
    TextSelectionHandleBuilder, TextSelectionHandleLayout, TextSelectionHandles,
    TransientDismissPolicy, TransientRole, Widget,
};

type ToolbarBuilder = Rc<dyn for<'a> Fn(&BuildContext<'a>) -> Widget>;
type HandleLayout = Rc<dyn Fn(&TextSelectionHandle) -> TextSelectionHandleLayout>;

/// App-supplied visuals for a standalone selection overlay. The handle
/// receives the selected endpoint's side, position and current line height.
#[derive(Clone)]
pub struct SelectionOverlayControls {
    handle: TextSelectionHandleBuilder,
    layout: Option<HandleLayout>,
    toolbar: Option<ToolbarBuilder>,
}

impl SelectionOverlayControls {
    #[must_use]
    pub fn new(
        handle: impl for<'a> Fn(&BuildContext<'a>, &TextSelectionHandle) -> Widget + 'static,
    ) -> Self {
        Self {
            handle: Rc::new(handle),
            layout: None,
            toolbar: None,
        }
    }

    /// Places the artwork relative to the endpoint. Without an override,
    /// the regular selection-handle geometry is used.
    #[must_use]
    pub fn handle_layout(
        mut self,
        layout: impl Fn(&TextSelectionHandle) -> TextSelectionHandleLayout + 'static,
    ) -> Self {
        self.layout = Some(Rc::new(layout));
        self
    }

    /// Builds the toolbar in overlay coordinates. Use a positioned widget
    /// to choose an anchor; the overlay itself does not pick an app layout.
    #[must_use]
    pub fn toolbar_builder(
        mut self,
        toolbar: impl for<'a> Fn(&BuildContext<'a>) -> Widget + 'static,
    ) -> Self {
        self.toolbar = Some(Rc::new(toolbar));
        self
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct SelectionOverlaySnapshot {
    handles: Option<TextSelectionHandles>,
    show_handles: bool,
    show_toolbar: bool,
    disposed: bool,
}

struct SelectionOverlayState {
    snapshot: Cell<SelectionOverlaySnapshot>,
    changes: DependencySource,
    #[cfg(debug_assertions)]
    lifetime: RefCell<Option<incular_core::memory::allocations::ObjectLifetime>>,
}

/// Presents selection endpoints and a toolbar above an arbitrary retained
/// child without requiring an editor or a design system. Mount one host
/// per overlay. The two visibility flags can be changed independently.
#[derive(Clone)]
pub struct SelectionOverlay(Rc<SelectionOverlayState>);

impl Default for SelectionOverlay {
    fn default() -> Self {
        Self(Rc::new(SelectionOverlayState {
            snapshot: Cell::default(),
            changes: DependencySource::default(),
            #[cfg(debug_assertions)]
            lifetime: RefCell::new(
                incular_core::memory::allocations::ObjectLifetime::new_if_observed(
                    "widgets",
                    "SelectionOverlay",
                ),
            ),
        }))
    }
}

impl SelectionOverlay {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn change(&self, apply: impl FnOnce(&mut SelectionOverlaySnapshot)) -> bool {
        let previous = self.0.snapshot.get();
        if previous.disposed {
            return false;
        }
        let mut next = previous;
        apply(&mut next);
        if next == previous {
            return false;
        }
        self.0.snapshot.set(next);
        self.0.changes.notify();
        true
    }

    /// Updates the geometry in the target overlay's coordinates. The
    /// toolbar and handle visibility are unaffected.
    pub fn set_handles(&self, handles: Option<TextSelectionHandles>) -> bool {
        self.change(|next| next.handles = handles)
    }

    pub fn show_handles(&self) -> bool {
        self.change(|next| next.show_handles = true)
    }

    pub fn hide_handles(&self) -> bool {
        self.change(|next| next.show_handles = false)
    }

    pub fn show_toolbar(&self) -> bool {
        self.change(|next| next.show_toolbar = true)
    }

    pub fn hide_toolbar(&self) -> bool {
        self.change(|next| next.show_toolbar = false)
    }

    /// Hides both overlay parts but retains their geometry and builders.
    pub fn hide(&self) -> bool {
        self.change(|next| {
            next.show_handles = false;
            next.show_toolbar = false;
        })
    }

    /// Dismisses the overlay permanently. Repeated calls do nothing.
    pub fn dispose(&self) -> bool {
        if !self.change(|next| {
            *next = SelectionOverlaySnapshot {
                disposed: true,
                ..Default::default()
            };
        }) {
            return false;
        }
        #[cfg(debug_assertions)]
        {
            let lifetime = self.0.lifetime.borrow_mut().take();
            drop(lifetime);
        }
        true
    }

    /// Attaches the overlay without changing the child's layout.
    #[must_use]
    pub fn host(&self, child: impl Into<Widget>, controls: SelectionOverlayControls) -> Widget {
        let child = child.into();
        let state = self.0.clone();
        Builder::new(move |_| {
            let _ = state.changes.track();
            let snapshot = state.snapshot.get();
            let handles = snapshot.handles.filter(|_| snapshot.show_handles);
            let toolbar = controls
                .toolbar
                .as_ref()
                .filter(|_| snapshot.show_toolbar)
                .cloned();
            let visible = handles.is_some() || toolbar.is_some();
            let portal = OverlayPortal::new(child.clone())
                .role(TransientRole::ContextMenu)
                .dismiss_policy(TransientDismissPolicy {
                    outside_pointer: false,
                    escape: false,
                    focus_loss: false,
                    parent_deactivation: true,
                })
                .show(visible);
            if !visible {
                return portal.into();
            }
            let handle = controls.handle.clone();
            let layout = controls.layout.clone();
            portal
                .overlay_child_layout_builder(move |context, _| {
                    let mut children = Vec::with_capacity(3);
                    if let Some(handles) = handles {
                        for endpoint in std::iter::once(handles.start).chain(handles.end) {
                            let rect = layout.as_ref().map_or_else(
                                || endpoint.rect(),
                                |layout| layout(&endpoint).rect(endpoint.anchor),
                            );
                            children.push(Widget::from(
                                Positioned::builder()
                                    .left(rect.origin.x)
                                    .top(rect.origin.y)
                                    .width(rect.size.width)
                                    .height(rect.size.height)
                                    .child(handle(context, &endpoint))
                                    .build(),
                            ));
                        }
                    }
                    if let Some(toolbar) = &toolbar {
                        children.push(toolbar(context));
                    }
                    Stack::new(children)
                        .fit(StackFit::Expand)
                        .clip_behavior(Clip::None)
                        .into()
                })
                .into()
        })
        .into()
    }
}

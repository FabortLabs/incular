//! A renderer-neutral selection overlay for custom selectable widgets.

#[cfg(debug_assertions)]
use std::cell::RefCell;
use std::{cell::Cell, rc::Rc};

use incular_config::Clip;
use incular_core::{PointerDeviceKind, reactivity::DependencySource};
use incular_gestures::{DragEndDetails, DragStartDetails, DragUpdateDetails};

use crate::{
    BuildContext, Builder, Center, GestureDetector, HitTestBehavior, OverlayPortal, Positioned,
    SizedBox, Stack, StackFit, TextSelectionHandle, TextSelectionHandleBuilder,
    TextSelectionHandleLayout, TextSelectionHandles, TransientDismissPolicy, TransientRole, Widget,
};

type ToolbarBuilder = Rc<dyn for<'a> Fn(&BuildContext<'a>) -> Widget>;
type HandleLayout = Rc<dyn Fn(&TextSelectionHandle) -> TextSelectionHandleLayout>;

/// The logical endpoint, independent of the artwork drawn for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionOverlayEndpoint {
    Start,
    End,
}

/// A pan routed to one standalone selection handle.
#[derive(Clone, Copy, PartialEq)]
pub enum SelectionOverlayDrag {
    Start(DragStartDetails),
    Update(DragUpdateDetails),
    End(DragEndDetails),
}

type HandleDrag = Rc<dyn Fn(SelectionOverlayEndpoint, SelectionOverlayDrag)>;

/// App-supplied visuals for a standalone selection overlay. The handle
/// receives the selected endpoint's side, position and current line height.
#[derive(Clone)]
pub struct SelectionOverlayControls {
    handle: TextSelectionHandleBuilder,
    layout: Option<HandleLayout>,
    toolbar: Option<ToolbarBuilder>,
    handle_drag: Option<HandleDrag>,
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
            handle_drag: None,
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
    /// Reports pan samples on either logical handle. Only touch, stylus,
    /// and unknown pointer devices can drag a selection handle.
    #[must_use]
    pub fn on_handle_drag(
        mut self,
        callback: impl Fn(SelectionOverlayEndpoint, SelectionOverlayDrag) + 'static,
    ) -> Self {
        self.handle_drag = Some(Rc::new(callback));
        self
    }

    fn positioned_handle(
        &self,
        context: &BuildContext<'_>,
        endpoint: SelectionOverlayEndpoint,
        handle: TextSelectionHandle,
    ) -> Widget {
        let layout = self.layout.as_ref().map_or_else(
            || TextSelectionHandleLayout::standard(handle.handle_type),
            |layout| layout(&handle),
        );
        let visual = layout.rect(handle.anchor);
        let child = (self.handle)(context, &handle);
        let (rect, child) = if let Some(drag) = &self.handle_drag
            && visual.size.width > 0.
            && visual.size.height > 0.
        {
            let start = drag.clone();
            let update = drag.clone();
            let end = drag.clone();
            let gesture = GestureDetector::new(Center::new(
                SizedBox::new()
                    .width(visual.size.width)
                    .height(visual.size.height)
                    .child(child),
            ))
            .supported_devices([
                PointerDeviceKind::Touch,
                PointerDeviceKind::Stylus,
                PointerDeviceKind::Unknown,
            ])
            .behavior(HitTestBehavior::Translucent)
            .on_pan_start(move |details| start(endpoint, SelectionOverlayDrag::Start(details)))
            .on_pan_update(move |details| update(endpoint, SelectionOverlayDrag::Update(details)))
            .on_pan_end(move |details| end(endpoint, SelectionOverlayDrag::End(details)));
            (layout.interactive_rect(handle.anchor), gesture.into())
        } else {
            (visual, child)
        };
        Positioned::builder()
            .left(rect.origin.x)
            .top(rect.origin.y)
            .width(rect.size.width)
            .height(rect.size.height)
            .child(child)
            .build()
            .into()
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
                    back: false,
                    focus_loss: false,
                    parent_deactivation: true,
                })
                .show(visible);
            if !visible {
                return portal.into();
            }
            let controls = controls.clone();
            portal
                .overlay_child_bounds_builder(move |context, _| {
                    let mut children = Vec::with_capacity(3);
                    if let Some(handles) = handles {
                        children.push(controls.positioned_handle(
                            context,
                            SelectionOverlayEndpoint::Start,
                            handles.start,
                        ));
                        if let Some(handle) = handles.end {
                            children.push(controls.positioned_handle(
                                context,
                                SelectionOverlayEndpoint::End,
                                handle,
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

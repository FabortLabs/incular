//! An auxiliary ViewAnchor backed by independently retained Application windows.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use incular_core::{IdGenerator, Rect, Size};
use incular_platform::{WindowId, WindowOptions};
use incular_widgets::{
    AuxiliaryViewError, AuxiliaryViewHandle, AuxiliaryViewHost, AuxiliaryViewRequest, View,
    ViewController, ViewEvent, ViewId, ViewSubscription, Widget, WindowPositioner,
};

use crate::{WindowHandle, window_state::WindowManager};

/// A retained placement request consumed at the native window boundary.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeAuxiliaryPlacement {
    pub owner: WindowId,
    pub anchor: Rect,
    pub positioner: WindowPositioner,
}

pub(crate) fn default_auxiliary_view_host(
    manager: Option<&WindowManager>,
    owner: Option<WindowId>,
) -> Option<Rc<ApplicationAuxiliaryViewHost>> {
    if !cfg!(all(
        not(target_arch = "wasm32"),
        any(
            target_os = "linux",
            target_os = "windows",
            target_os = "macos"
        ),
    )) {
        return None;
    }
    let (manager, owner) = manager.zip(owner)?;
    Some(Rc::new(ApplicationAuxiliaryViewHost::new(
        manager.clone(),
        owner,
        WindowOptions::default(),
    )))
}

pub(crate) struct ApplicationAuxiliaryViewHost {
    manager: WindowManager,
    parent: WindowId,
    options: WindowOptions,
    windows: RefCell<BTreeMap<ViewId, AuxiliaryWindow>>,
    frame_depth: Cell<usize>,
    parked: RefCell<Vec<AuxiliaryViewHandle>>,
}

static NEXT_VIEW_LEASE: IdGenerator = IdGenerator::new();

pub(crate) struct AuxiliaryViewFrame(Rc<ApplicationAuxiliaryViewHost>);

impl Drop for AuxiliaryViewFrame {
    fn drop(&mut self) {
        let host = &self.0;
        let depth = host.frame_depth.get() - 1;
        host.frame_depth.set(depth);
        if depth == 0 {
            let discarded = std::mem::take(&mut *host.parked.borrow_mut());
            for handle in discarded {
                host.retire(handle);
            }
        }
    }
}

struct AuxiliaryWindow {
    native: WindowHandle,
    lease: u64,
    parked: bool,
    view: ViewController,
    child: Rc<RefCell<Widget>>,
    revision: Rc<Cell<u64>>,
    metrics: incular_widgets::ViewMetrics,
    title: Option<String>,
    _focus: ViewSubscription,
}

fn rejected(error: impl std::fmt::Display) -> AuxiliaryViewError {
    AuxiliaryViewError::Rejected(error.to_string())
}

impl ApplicationAuxiliaryViewHost {
    pub(crate) fn new(manager: WindowManager, parent: WindowId, options: WindowOptions) -> Self {
        Self {
            manager,
            parent,
            options,
            windows: RefCell::new(BTreeMap::new()),
            frame_depth: Cell::new(0),
            parked: RefCell::new(Vec::new()),
        }
    }

    pub(crate) fn enter_frame(self: &Rc<Self>) -> AuxiliaryViewFrame {
        self.frame_depth.set(self.frame_depth.get() + 1);
        AuxiliaryViewFrame(self.clone())
    }

    fn retire(&self, handle: AuxiliaryViewHandle) {
        let removed = {
            let mut windows = self.windows.borrow_mut();
            if windows
                .get(&handle.view_id)
                .is_some_and(|entry| entry.lease == handle.token)
            {
                windows.remove(&handle.view_id)
            } else {
                None
            }
        };
        if let Some(window) = removed
            && self.is_live_window(window.native.id())
        {
            let _ = window.native.close();
        }
    }

    fn ensure_owner(&self) -> Result<(), AuxiliaryViewError> {
        let registry = self
            .manager
            .registry
            .upgrade()
            .ok_or_else(|| rejected("application stopped"))?;
        let registry = registry.borrow();
        // The parent may be temporarily removed from its slot while it
        // builds the anchor. Keep the generation check but permit that turn.
        if registry
            .slots
            .get(self.parent.index() as usize)
            .is_some_and(|slot| slot.reserved && slot.generation == self.parent.generation())
        {
            Ok(())
        } else {
            Err(rejected("the owner view has already been retired"))
        }
    }

    fn is_live_window(&self, id: WindowId) -> bool {
        self.manager.registry.upgrade().is_some_and(|registry| {
            registry.try_borrow().is_ok_and(|registry| {
                registry
                    .slots
                    .get(id.index() as usize)
                    .is_some_and(|slot| slot.reserved && slot.generation == id.generation())
            })
        })
    }

    fn native_logical_size(&self, id: WindowId) -> Option<Size> {
        let registry = self.manager.registry.upgrade()?;
        let registry = registry.borrow();
        registry
            .slots
            .get(id.index() as usize)
            .filter(|slot| slot.reserved && slot.generation == id.generation())?
            .record
            .as_ref()
            .map(|record| record.metrics.logical_size())
    }

    fn create_window(
        &self,
        request: AuxiliaryViewRequest,
        controller: Option<&ViewController>,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
        self.ensure_owner()?;
        if controller.is_some_and(|controller| controller.id() != request.view_id) {
            return Err(rejected(
                "the request and view controller have different identities",
            ));
        }
        let existing = self.windows.borrow().get(&request.view_id).map(|window| {
            (
                AuxiliaryViewHandle {
                    view_id: request.view_id,
                    token: window.lease,
                },
                window.parked,
                controller.is_some_and(|controller| window.view.same_view(controller)),
            )
        });
        if let Some((old, parked, same_controller)) = existing {
            if !parked {
                return Err(rejected("the same view is already attached"));
            }
            if same_controller {
                // A view that moves within this frame keeps its native root
                // and mounted child state, but acquires a new owner lease.
                self.update_window(old, request, controller, true)?;
                let lease = NEXT_VIEW_LEASE.next();
                let mut windows = self.windows.borrow_mut();
                let window = windows.get_mut(&old.view_id).expect("updated view is live");
                window.lease = lease;
                window.parked = false;
                return Ok(AuxiliaryViewHandle {
                    view_id: old.view_id,
                    token: lease,
                });
            }
            self.retire(old);
        }
        let mut options = self.options.clone();
        let logical = request.metrics.logical_size();
        if usable_size(logical) {
            options.initial_logical_size = logical;
        }
        if let Some(title) = request.title.as_ref() {
            options.title.clone_from(title);
        }

        let view = controller.cloned().unwrap_or_else(|| {
            ViewController::new(request.view_id, request.metrics, request.environment)
        });
        let child = Rc::new(RefCell::new(request.child));
        let revision = Rc::new(Cell::new(0u64));
        let root = View::with_controller(
            view.clone(),
            Widget::stateful_builder(revision.clone(), {
                let child = child.clone();
                move |_| child.borrow().clone()
            }),
        );
        let can_activate = options.kind.can_activate();
        let native = self
            .manager
            .open_window(options, root.into())
            .map_err(rejected)?;
        let focus = view.subscribe({
            let native = native.clone();
            move |event| {
                if can_activate && matches!(event, ViewEvent::FocusRequested { .. }) {
                    let _ = native.request_focus();
                }
            }
        });
        if let Some(registry) = self.manager.registry.upgrade() {
            let record = registry.borrow_mut().take(native.id());
            if let Some(mut record) = record {
                record.auxiliary_parent = Some(self.parent);
                record.auxiliary_placement =
                    request
                        .positioner
                        .map(|positioner| NativeAuxiliaryPlacement {
                            owner: self.parent,
                            anchor: request.anchor,
                            positioner,
                        });
                record.runtime.bind_auxiliary_view(view.clone());
                record.runtime.set_host_view_lifecycle(record.lifecycle);
                registry.borrow_mut().restore(native.id(), record);
            }
        }
        let result = AuxiliaryViewHandle {
            view_id: request.view_id,
            token: NEXT_VIEW_LEASE.next(),
        };
        self.windows.borrow_mut().insert(
            request.view_id,
            AuxiliaryWindow {
                native,
                lease: result.token,
                parked: false,
                view,
                child,
                revision,
                metrics: request.metrics,
                title: request.title,
                _focus: focus,
            },
        );
        Ok(result)
    }

    fn update_window(
        &self,
        handle: AuxiliaryViewHandle,
        request: AuxiliaryViewRequest,
        controller: Option<&ViewController>,
        reclaiming: bool,
    ) -> Result<(), AuxiliaryViewError> {
        self.ensure_owner()?;
        let mut windows = self.windows.borrow_mut();
        let window = windows
            .get_mut(&handle.view_id)
            .filter(|window| {
                window.lease == handle.token
                    && handle.view_id == request.view_id
                    && window.parked == reclaiming
            })
            .ok_or_else(|| rejected("the auxiliary window handle is stale"))?;
        if controller.is_some_and(|controller| !window.view.same_view(controller)) {
            return Err(rejected("an attached view cannot replace its controller"));
        }
        let current_size = self
            .native_logical_size(window.native.id())
            .ok_or_else(|| rejected("the auxiliary native window has closed"))?;
        if window.metrics != request.metrics {
            let logical = request.metrics.logical_size();
            if usable_size(logical) && logical != current_size {
                window
                    .native
                    .request_logical_size(logical)
                    .map_err(rejected)?;
            }
            window.metrics = request.metrics;
        }
        if window.title != request.title {
            window
                .native
                .set_title(
                    request
                        .title
                        .clone()
                        .unwrap_or_else(|| self.options.title.clone()),
                )
                .map_err(rejected)?;
            window.title = request.title;
        }
        let placement = request
            .positioner
            .map(|positioner| NativeAuxiliaryPlacement {
                owner: self.parent,
                anchor: request.anchor,
                positioner,
            });
        let placement_changed = self.manager.registry.upgrade().is_some_and(|registry| {
            let mut registry = registry.borrow_mut();
            let Some(slot) = registry.slots.get_mut(window.native.id().index() as usize) else {
                return false;
            };
            if slot.generation != window.native.id().generation() {
                return false;
            }
            let Some(record) = &mut slot.record else {
                return false;
            };
            if record.auxiliary_placement == placement {
                return false;
            }
            record.auxiliary_placement = placement;
            true
        });
        let mut child = window.child.borrow_mut();
        let content_changed = *child != request.child;
        if content_changed {
            *child = request.child;
            window.revision.set(
                window
                    .revision
                    .get()
                    .checked_add(1)
                    .expect("view revision exhausted"),
            );
        }
        if content_changed || placement_changed {
            window.native.request_redraw().map_err(rejected)?;
        }
        Ok(())
    }
}

impl AuxiliaryViewHost for ApplicationAuxiliaryViewHost {
    fn create(
        &self,
        request: AuxiliaryViewRequest,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
        self.create_window(request, None)
    }

    fn update(
        &self,
        handle: AuxiliaryViewHandle,
        request: AuxiliaryViewRequest,
    ) -> Result<(), AuxiliaryViewError> {
        self.update_window(handle, request, None, false)
    }

    fn create_attached(
        &self,
        request: AuxiliaryViewRequest,
        controller: &ViewController,
    ) -> Result<AuxiliaryViewHandle, AuxiliaryViewError> {
        self.create_window(request, Some(controller))
    }

    fn update_attached(
        &self,
        handle: AuxiliaryViewHandle,
        request: AuxiliaryViewRequest,
        controller: &ViewController,
    ) -> Result<(), AuxiliaryViewError> {
        self.update_window(handle, request, Some(controller), false)
    }

    fn dispose(&self, handle: AuxiliaryViewHandle) {
        if self.frame_depth.get() == 0 {
            self.retire(handle);
            return;
        }
        let mut windows = self.windows.borrow_mut();
        if let Some(window) = windows.get_mut(&handle.view_id)
            && window.lease == handle.token
            && !window.parked
        {
            // A later layout step can encounter this same ViewController
            // under a new anchor. Only unmatched releases retire at frame end.
            window.parked = true;
            self.parked.borrow_mut().push(handle);
        }
    }
}

impl Drop for ApplicationAuxiliaryViewHost {
    fn drop(&mut self) {
        let windows = std::mem::take(self.windows.get_mut());
        for window in windows.values() {
            if self.is_live_window(window.native.id()) {
                let _ = window.native.close();
            }
        }
    }
}

fn usable_size(size: Size) -> bool {
    size.width.is_finite() && size.height.is_finite() && size.width > 0. && size.height > 0.
}

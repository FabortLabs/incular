//! An auxiliary ViewAnchor backed by independently retained Application windows.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use incular_core::{Rect, Size};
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
) -> Option<Rc<dyn AuxiliaryViewHost>> {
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
}

struct AuxiliaryWindow {
    native: WindowHandle,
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
            .is_some_and(|slot| {
                slot.reserved && slot.generation == self.parent.generation()
            })
        {
            Ok(())
        } else {
            Err(rejected("the owner view has already been retired"))
        }
    }

    fn is_live_window(&self, id: WindowId) -> bool {
        self.manager.registry.upgrade().is_some_and(|registry| {
            registry.try_borrow().is_ok_and(|registry| {
                registry.slots.get(id.index() as usize).is_some_and(|slot| {
                    slot.reserved && slot.generation == id.generation()
                })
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
        if self.windows.borrow().contains_key(&request.view_id) {
            return Err(rejected("the same view is already attached"));
        }
        if controller.is_some_and(|controller| controller.id() != request.view_id) {
            return Err(rejected(
                "the request and view controller have different identities",
            ));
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
        let native = self
            .manager
            .open_window(options, root.into())
            .map_err(rejected)?;
        let focus = view.subscribe({
            let native = native.clone();
            move |event| {
                if matches!(event, ViewEvent::FocusRequested { .. }) {
                    let _ = native.request_focus();
                }
            }
        });
        if let Some(registry) = self.manager.registry.upgrade() {
            let record = registry.borrow_mut().take(native.id());
            if let Some(mut record) = record {
                record.auxiliary_parent = Some(self.parent);
                record.auxiliary_placement = request.positioner.map(|positioner| NativeAuxiliaryPlacement {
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
            token: window_token(native.id()),
        };
        self.windows.borrow_mut().insert(
            request.view_id,
            AuxiliaryWindow {
                native,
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
    ) -> Result<(), AuxiliaryViewError> {
        self.ensure_owner()?;
        let mut windows = self.windows.borrow_mut();
        let window = windows
            .get_mut(&handle.view_id)
            .filter(|window| {
                window_token(window.native.id()) == handle.token
                    && handle.view_id == request.view_id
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
        let placement = request.positioner.map(|positioner| NativeAuxiliaryPlacement {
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
        self.update_window(handle, request, None)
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
        self.update_window(handle, request, Some(controller))
    }

    fn dispose(&self, handle: AuxiliaryViewHandle) {
        let mut windows = self.windows.borrow_mut();
        if windows
            .get(&handle.view_id)
            .is_some_and(|entry| window_token(entry.native.id()) == handle.token)
            && let Some(window) = windows.remove(&handle.view_id)
        {
            if self.is_live_window(window.native.id()) {
                let _ = window.native.close();
            }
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

fn window_token(id: WindowId) -> u64 {
    (u64::from(id.generation()) << 32) | u64::from(id.index())
}

fn usable_size(size: Size) -> bool {
    size.width.is_finite() && size.height.is_finite() && size.width > 0. && size.height > 0.
}

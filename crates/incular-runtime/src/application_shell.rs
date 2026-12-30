//! Runtime ownership for application-scoped desktop shell resources.

use crate::{request_registry::RequestRegistry, tasks::RuntimeWake};
use incular_platform::{
    ApplicationShellError, ApplicationShellFeature, CapabilitySupport, PlatformCapabilities,
    TaskbarDockState, TrayItemId, TrayItemPresentation,
};
use incular_widgets::internal::PlatformMenuCommandModel;
use incular_widgets::{
    PlatformMenu, PlatformMenuBuildError, PlatformMenuEvent, PlatformMenuSnapshot,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Mutex, RwLock},
};

#[derive(Clone, Debug)]
pub enum NativeApplicationShellOperation {
    CreateTray {
        id: TrayItemId,
        presentation: TrayItemPresentation,
        menu: PlatformMenuSnapshot,
    },
    UpdateTray {
        id: TrayItemId,
        presentation: TrayItemPresentation,
        menu: PlatformMenuSnapshot,
    },
    RemoveTray {
        id: TrayItemId,
    },
    SetTaskbarDockState(TaskbarDockState),
}

impl NativeApplicationShellOperation {
    /// The capability a native backend must provide to apply this operation.
    #[must_use]
    pub fn required_feature(&self) -> ApplicationShellFeature {
        match self {
            Self::CreateTray { .. } | Self::UpdateTray { .. } | Self::RemoveTray { .. } => {
                ApplicationShellFeature::TrayOrStatusItem
            }
            Self::SetTaskbarDockState(state) => state.required_feature(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct NativeApplicationShellRequest {
    pub request_id: ApplicationShellRequestId,
    pub operation: NativeApplicationShellOperation,
}

#[derive(Clone, Debug)]
pub struct NativeApplicationShellCompletion {
    pub request_id: ApplicationShellRequestId,
    pub result: Result<(), ApplicationShellError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ApplicationShellRequestId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeApplicationShellEvent {
    TrayMenu {
        id: TrayItemId,
        event: PlatformMenuEvent,
    },
    TrayActivated {
        id: TrayItemId,
    },
}

struct Slot<T> {
    generation: u32,
    retired: bool,
    value: Option<T>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            generation: 0,
            retired: false,
            value: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResourcePhase {
    Queued,
    Dispatched,
    Live,
    Failed,
}
struct TrayRecord {
    phase: ResourcePhase,
    presentation: TrayItemPresentation,
    menu: Rc<PlatformMenuCommandModel>,
    on_activated: Option<Arc<dyn Fn() + Send + Sync>>,
}

#[derive(Default)]
struct ShellState {
    trays: Vec<Slot<TrayRecord>>,
    requests: VecDeque<NativeApplicationShellRequest>,
    pending: RequestRegistry<ApplicationShellRequestId, Option<TrayItemId>>,
    completions: VecDeque<NativeApplicationShellCompletion>,
    next_request: u64,
    stopped: bool,
}

#[derive(Clone)]
pub struct ApplicationShellService {
    state: Rc<RefCell<ShellState>>,
    capabilities: Arc<RwLock<PlatformCapabilities>>,
    wake: Rc<RefCell<Option<Arc<dyn RuntimeWake>>>>,
}

impl ApplicationShellService {
    pub(crate) fn new(capabilities: Arc<RwLock<PlatformCapabilities>>) -> Self {
        Self {
            state: Rc::new(RefCell::new(ShellState::default())),
            capabilities,
            wake: Rc::new(RefCell::new(None)),
        }
    }

    pub(crate) fn set_wake(&self, wake: Arc<dyn RuntimeWake>) {
        *self.wake.borrow_mut() = Some(wake);
    }

    fn wake(&self) {
        let wake = self.wake.borrow().clone();
        if let Some(wake) = wake {
            wake.wake();
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn new_for_test(capabilities: Arc<RwLock<PlatformCapabilities>>) -> Self {
        Self::new(capabilities)
    }

    #[must_use]
    pub fn capabilities(&self) -> incular_platform::ApplicationServiceCapabilities {
        self.capabilities
            .read()
            .expect("platform capabilities lock")
            .application_services
    }

    pub fn create_tray_item(
        &self,
        presentation: TrayItemPresentation,
        menus: &[PlatformMenu],
    ) -> Result<TrayItemHandle, ApplicationShellError> {
        self.require_support(
            self.capabilities().tray_or_status_item,
            ApplicationShellFeature::TrayOrStatusItem,
        )?;
        let menu = Rc::new(PlatformMenuCommandModel::compile(menus).map_err(menu_build_error)?);
        let mut state = self.state.borrow_mut();
        ensure_running(&state)?;
        let id = reserve_tray(
            &mut state.trays,
            TrayRecord {
                phase: ResourcePhase::Queued,
                presentation: presentation.clone(),
                menu: Rc::clone(&menu),
                on_activated: None,
            },
        );
        enqueue(
            &mut state,
            NativeApplicationShellOperation::CreateTray {
                id,
                presentation,
                menu: menu.snapshot().clone(),
            },
        );
        self.wake();
        Ok(TrayItemHandle {
            id,
            service: self.clone(),
            released: false,
        })
    }

    pub fn set_taskbar_dock_state(
        &self,
        state_value: TaskbarDockState,
    ) -> Result<(), ApplicationShellError> {
        let capabilities = self.capabilities();
        if state_value.progress != incular_platform::TaskbarProgress::None {
            self.require_support(
                capabilities.taskbar_progress,
                ApplicationShellFeature::TaskbarProgress,
            )?;
        }
        if state_value.badge != incular_platform::ApplicationBadge::None {
            self.require_support(
                capabilities.application_badge,
                ApplicationShellFeature::ApplicationBadge,
            )?;
        }
        if state_value.overlay_icon.is_some() {
            self.require_support(
                capabilities.taskbar_overlay_icon,
                ApplicationShellFeature::TaskbarOverlayIcon,
            )?;
        }
        let mut state = self.state.borrow_mut();
        ensure_running(&state)?;
        enqueue(
            &mut state,
            NativeApplicationShellOperation::SetTaskbarDockState(state_value),
        );
        self.wake();
        Ok(())
    }

    fn require_support(
        &self,
        support: CapabilitySupport,
        feature: ApplicationShellFeature,
    ) -> Result<(), ApplicationShellError> {
        if support == CapabilitySupport::Unsupported {
            Err(ApplicationShellError::Unsupported(feature))
        } else {
            Ok(())
        }
    }

    pub(crate) fn take_native_requests(&self) -> Vec<NativeApplicationShellRequest> {
        let mut state = self.state.borrow_mut();
        let requests: Vec<_> = state.requests.drain(..).collect();
        for request in &requests {
            state.pending.dispatch(&request.request_id);
            if let Some(id) = created_tray(&request.operation) {
                set_tray_phase(&mut state, id, ResourcePhase::Dispatched);
            }
        }
        requests
    }

    #[doc(hidden)]
    pub fn take_native_requests_for_test(&self) -> Vec<NativeApplicationShellRequest> {
        self.take_native_requests()
    }

    pub(crate) fn complete(&self, completion: NativeApplicationShellCompletion) {
        let mut state = self.state.borrow_mut();
        if let Ok(tray) = state.pending.complete(&completion.request_id, |_| true) {
            if let Some(id) = tray {
                let phase = if completion.result.is_ok() {
                    ResourcePhase::Live
                } else {
                    ResourcePhase::Failed
                };
                set_tray_phase(&mut state, id, phase);
                if phase == ResourcePhase::Failed {
                    cancel_queued_tray(&mut state, id);
                }
            }
            state.completions.push_back(completion);
        }
    }

    #[doc(hidden)]
    pub fn complete_for_test(&self, completion: NativeApplicationShellCompletion) {
        self.complete(completion);
    }

    #[must_use]
    pub fn take_completions(&self) -> Vec<NativeApplicationShellCompletion> {
        self.state.borrow_mut().completions.drain(..).collect()
    }

    pub(crate) fn handle_native_event(&self, event: NativeApplicationShellEvent) -> bool {
        match event {
            NativeApplicationShellEvent::TrayMenu { id, event } => {
                let callback = {
                    let state = self.state.borrow();
                    tray_record(&state.trays, id).map(|record| Rc::clone(&record.menu))
                };
                callback.is_some_and(|menu| {
                    matches!(
                        menu.dispatch(&event),
                        incular_widgets::MenuDispatchResult::Handled
                    )
                })
            }
            NativeApplicationShellEvent::TrayActivated { id } => {
                let callback = {
                    let state = self.state.borrow();
                    tray_record(&state.trays, id).and_then(|record| record.on_activated.clone())
                };
                callback.is_some_and(|callback| {
                    callback();
                    true
                })
            }
        }
    }

    #[doc(hidden)]
    pub fn handle_native_event_for_test(&self, event: NativeApplicationShellEvent) -> bool {
        self.handle_native_event(event)
    }

    pub(crate) fn stop(&self) {
        let state = &mut *self.state.borrow_mut();
        state.stopped = true;
        state.requests.clear();
        state
            .completions
            .extend(state.pending.drain().map(|(request_id, _)| {
                NativeApplicationShellCompletion {
                    request_id,
                    result: Err(ApplicationShellError::ApplicationStopped),
                }
            }));
        for slot in &mut state.trays {
            retire_slot(slot);
        }
    }
}

/// The tray item a request creates, changes or removes.
fn operation_tray(operation: &NativeApplicationShellOperation) -> Option<TrayItemId> {
    match operation {
        NativeApplicationShellOperation::CreateTray { id, .. }
        | NativeApplicationShellOperation::UpdateTray { id, .. }
        | NativeApplicationShellOperation::RemoveTray { id } => Some(*id),
        NativeApplicationShellOperation::SetTaskbarDockState(_) => None,
    }
}

fn created_tray(operation: &NativeApplicationShellOperation) -> Option<TrayItemId> {
    match operation {
        NativeApplicationShellOperation::CreateTray { id, .. } => Some(*id),
        _ => None,
    }
}

fn set_tray_phase(state: &mut ShellState, id: TrayItemId, phase: ResourcePhase) {
    if let Some(record) = tray_record_mut(&mut state.trays, id) {
        record.phase = phase;
    }
}

fn cancel_queued_tray(state: &mut ShellState, id: TrayItemId) {
    let ids: Vec<_> = state
        .requests
        .iter()
        .filter(|request| operation_tray(&request.operation) == Some(id))
        .map(|request| request.request_id)
        .collect();
    state
        .requests
        .retain(|request| operation_tray(&request.operation) != Some(id));
    for request_id in ids {
        state.pending.remove(&request_id);
        state
            .completions
            .push_back(NativeApplicationShellCompletion {
                request_id,
                result: Err(ApplicationShellError::StaleResource),
            });
    }
}

fn menu_build_error(error: PlatformMenuBuildError) -> ApplicationShellError {
    ApplicationShellError::NativeFailure(error.to_string())
}

fn ensure_running(state: &ShellState) -> Result<(), ApplicationShellError> {
    (!state.stopped)
        .then_some(())
        .ok_or(ApplicationShellError::ApplicationStopped)
}

fn enqueue(state: &mut ShellState, operation: NativeApplicationShellOperation) {
    let request_id = ApplicationShellRequestId(state.next_request);
    state.next_request = state
        .next_request
        .checked_add(1)
        .expect("shell request identity exhausted");
    state.pending.insert(request_id, created_tray(&operation));
    state.requests.push_back(NativeApplicationShellRequest {
        request_id,
        operation,
    });
}

fn reserve_tray(slots: &mut Vec<Slot<TrayRecord>>, value: TrayRecord) -> TrayItemId {
    if let Some((index, slot)) = slots
        .iter_mut()
        .enumerate()
        .find(|(_, slot)| !slot.retired && slot.value.is_none())
    {
        slot.value = Some(value);
        return TrayItemId::from_parts(
            u32::try_from(index).expect("tray index was validated on insertion"),
            slot.generation,
        );
    }
    let index = u32::try_from(slots.len()).expect("tray identity space exhausted");
    slots.push(Slot {
        generation: 0,
        retired: false,
        value: Some(value),
    });
    TrayItemId::from_parts(index, 0)
}

fn tray_record(slots: &[Slot<TrayRecord>], id: TrayItemId) -> Option<&TrayRecord> {
    slots
        .get(id.index() as usize)
        .filter(|slot| slot.generation == id.generation())?
        .value
        .as_ref()
}

fn tray_record_mut(slots: &mut [Slot<TrayRecord>], id: TrayItemId) -> Option<&mut TrayRecord> {
    slots
        .get_mut(id.index() as usize)
        .filter(|slot| slot.generation == id.generation())?
        .value
        .as_mut()
}

fn retire_slot<T>(slot: &mut Slot<T>) {
    if slot.value.take().is_none() {
        return;
    }
    if let Some(next_generation) = slot.generation.checked_add(1) {
        slot.generation = next_generation;
    } else {
        slot.retired = true;
    }
}

pub struct TrayItemHandle {
    id: TrayItemId,
    service: ApplicationShellService,
    released: bool,
}

impl TrayItemHandle {
    #[must_use]
    pub const fn id(&self) -> TrayItemId {
        self.id
    }

    pub fn update(
        &self,
        presentation: TrayItemPresentation,
        menus: &[PlatformMenu],
    ) -> Result<(), ApplicationShellError> {
        self.service.require_support(
            self.service.capabilities().tray_or_status_item,
            ApplicationShellFeature::TrayOrStatusItem,
        )?;
        let menu = Rc::new(PlatformMenuCommandModel::compile(menus).map_err(menu_build_error)?);
        let mut state = self.service.state.borrow_mut();
        ensure_running(&state)?;
        let record = tray_record_mut(&mut state.trays, self.id)
            .ok_or(ApplicationShellError::StaleResource)?;
        if record.phase == ResourcePhase::Failed {
            return Err(ApplicationShellError::StaleResource);
        }
        record.presentation = presentation.clone();
        record.menu = Rc::clone(&menu);
        enqueue(
            &mut state,
            NativeApplicationShellOperation::UpdateTray {
                id: self.id,
                presentation,
                menu: menu.snapshot().clone(),
            },
        );
        drop(state);
        self.service.wake();
        Ok(())
    }

    pub fn on_activated(
        &self,
        callback: impl Fn() + Send + Sync + 'static,
    ) -> Result<(), ApplicationShellError> {
        let mut state = self.service.state.borrow_mut();
        ensure_running(&state)?;
        let record = tray_record_mut(&mut state.trays, self.id)
            .ok_or(ApplicationShellError::StaleResource)?;
        record.on_activated = Some(Arc::new(callback));
        Ok(())
    }

    pub fn remove(mut self) -> Result<(), ApplicationShellError> {
        self.service.remove_tray(self.id)?;
        self.released = true;
        Ok(())
    }
}

impl Drop for TrayItemHandle {
    fn drop(&mut self) {
        if !self.released {
            let _ = self.service.remove_tray(self.id);
        }
    }
}

impl ApplicationShellService {
    fn remove_tray(&self, id: TrayItemId) -> Result<(), ApplicationShellError> {
        let mut state = self.state.borrow_mut();
        ensure_running(&state)?;
        let slot = state
            .trays
            .get_mut(id.index() as usize)
            .filter(|slot| slot.generation == id.generation())
            .ok_or(ApplicationShellError::StaleResource)?;
        let record = slot
            .value
            .take()
            .ok_or(ApplicationShellError::StaleResource)?;
        if let Some(next_generation) = slot.generation.checked_add(1) {
            slot.generation = next_generation;
        } else {
            slot.retired = true;
        }
        cancel_queued_tray(&mut state, id);
        if matches!(
            record.phase,
            ResourcePhase::Dispatched | ResourcePhase::Live
        ) {
            enqueue(
                &mut state,
                NativeApplicationShellOperation::RemoveTray { id },
            );
        }
        drop(state);
        self.wake();
        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct MemoryApplicationShellAdapter {
    operations: Arc<Mutex<Vec<NativeApplicationShellOperation>>>,
}

impl MemoryApplicationShellAdapter {
    pub fn apply(
        &self,
        request: NativeApplicationShellRequest,
    ) -> NativeApplicationShellCompletion {
        self.operations
            .lock()
            .expect("memory shell adapter lock")
            .push(request.operation);
        NativeApplicationShellCompletion {
            request_id: request.request_id,
            result: Ok(()),
        }
    }

    #[must_use]
    pub fn operations(&self) -> Vec<NativeApplicationShellOperation> {
        self.operations
            .lock()
            .expect("memory shell adapter lock")
            .clone()
    }
}

//! An owned-window DirectManipulation viewport recognizes Windows Precision
//! Touchpad input before the fallback Ctrl/wheel emulation. Only a confirmed
//! PT_TOUCHPAD hit test is claimed; mouse, keyboard and touch messages keep
//! their original Winit path. The viewport has no rendered content.
use crate::trackpad_state::{Motion, TrackpadState};
use incular_core::{
    Offset,
    time::{Duration, Instant},
};
use incular_desktop::{NativeTrackpadInput, NativeTrackpadSink};
use raw_window_handle::RawWindowHandle;
use std::{
    cell::Cell,
    mem::MaybeUninit,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::{HWND as ComHwnd, RECT as ComRect},
        Graphics::DirectManipulation::*,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
    },
    core::{Ref, implement},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::Pointer::{GetPointerInfo, GetPointerType, POINTER_FLAG_INCONTACT, POINTER_INFO},
        Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            DM_POINTERHITTEST, GetClientRect, GetCursorPos, IsIconic, IsWindowVisible, KillTimer,
            PT_TOUCHPAD, SetTimer, WM_CANCELMODE, WM_DPICHANGED, WM_KILLFOCUS, WM_NCDESTROY,
            WM_SHOWWINDOW, WM_SIZE, WM_TIMER,
        },
    },
};
use winit::window::Window;

const SUBCLASS: usize = 0x494e_4354;
const TICK_MS: u32 = 16;
const START_GRACE: Duration = Duration::from_millis(250);
static NEXT_STREAM: AtomicU64 = AtomicU64::new(1);

struct ComApartment;
impl ComApartment {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: initializes this window's event-loop apartment only.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        Ok(Self)
    }
}
impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: balances only our successful initialization on this thread;
        // all COM interface fields are dropped before this guard.
        unsafe { CoUninitialize() };
    }
}

struct Shared {
    state: Mutex<TrackpadState>,
    sink: NativeTrackpadSink,
}
impl Shared {
    fn deliver(&self, motion: Option<Motion>) {
        if let Some(Motion { event, valid }) = motion {
            (self.sink)(NativeTrackpadInput::Motion { event, valid });
        }
    }

    fn cancel(&self) {
        let pointer = self.state.lock().ok().and_then(|mut state| state.cancel());
        if let Some(pointer) = pointer {
            (self.sink)(NativeTrackpadInput::Cancel { device: 0, pointer });
        }
    }

    fn finish(&self) {
        let motion = self
            .state
            .lock()
            .ok()
            .and_then(|mut state| state.end(Instant::now()));
        self.deliver(motion);
    }
}

#[implement(IDirectManipulationViewportEventHandler)]
struct GestureHandler {
    shared: Arc<Shared>,
}
impl IDirectManipulationViewportEventHandler_Impl for GestureHandler_Impl {
    fn OnViewportStatusChanged(
        &self,
        viewport: Ref<'_, IDirectManipulationViewport>,
        current: DIRECTMANIPULATION_STATUS,
        previous: DIRECTMANIPULATION_STATUS,
    ) -> windows::core::Result<()> {
        if current == DIRECTMANIPULATION_RUNNING && previous != current {
            // SAFETY: COM supplies a live borrowed viewport for this callback.
            // Only its own content transform is read; user state is never
            // entered from COM. Release the lock before queueing data.
            let content = unsafe {
                viewport
                    .ok()?
                    .GetPrimaryContent::<IDirectManipulationContent>()?
            };
            let mut transform = [0.; 6];
            unsafe { content.GetContentTransform(&mut transform)? };
            let motion = self
                .shared
                .state
                .lock()
                .ok()
                .and_then(|mut state| state.begin(transform, Instant::now()));
            self.shared.deliver(motion);
        } else if previous == DIRECTMANIPULATION_RUNNING && current != previous {
            if matches!(
                current,
                DIRECTMANIPULATION_READY | DIRECTMANIPULATION_ENABLED | DIRECTMANIPULATION_INERTIA
            ) {
                self.shared.finish();
            } else {
                self.shared.cancel();
            }
        }
        Ok(())
    }

    fn OnViewportUpdated(
        &self,
        _viewport: Ref<'_, IDirectManipulationViewport>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnContentUpdated(
        &self,
        _viewport: Ref<'_, IDirectManipulationViewport>,
        content: Ref<'_, IDirectManipulationContent>,
    ) -> windows::core::Result<()> {
        let mut matrix = [0.; 6];
        // SAFETY: the borrowed native content outlives this call and writes
        // exactly six floats into the provided fixed-size slice.
        unsafe { content.ok()?.GetContentTransform(&mut matrix)? };
        let motion = self
            .shared
            .state
            .lock()
            .ok()
            .and_then(|mut state| state.update(matrix, Instant::now()));
        self.shared.deliver(motion);
        Ok(())
    }
}

struct Viewport {
    hwnd: HWND,
    manager: IDirectManipulationManager,
    update: IDirectManipulationUpdateManager,
    viewport: IDirectManipulationViewport,
    handler_cookie: Cell<Option<u32>>,
    shared: Arc<Shared>,
    attached: Cell<bool>,
    retired: Cell<bool>,
    client_size: Cell<Option<(i32, i32)>>,
    failed: Cell<bool>,
    timer: Cell<usize>,
    contact: Cell<Option<(u32, Instant)>>,
    _com: ComApartment,
}

impl Viewport {
    fn create(hwnd: HWND, sink: NativeTrackpadSink) -> windows::core::Result<Rc<Self>> {
        let com = ComApartment::new()?;
        let com_hwnd = ComHwnd(hwnd as *mut _);
        // SAFETY: all interfaces belong to this initialized window apartment.
        let manager: IDirectManipulationManager =
            unsafe { CoCreateInstance(&DirectManipulationManager, None, CLSCTX_INPROC_SERVER)? };
        let update = unsafe { manager.GetUpdateManager()? };
        let viewport = unsafe { manager.CreateViewport(None, com_hwnd)? };
        let shared = Arc::new(Shared {
            state: Mutex::new(TrackpadState::new(
                NEXT_STREAM.fetch_add(1, Ordering::Relaxed),
            )),
            sink,
        });
        let host = Rc::new(Self {
            hwnd,
            manager,
            update,
            viewport,
            handler_cookie: Cell::new(None),
            shared,
            attached: Cell::new(false),
            retired: Cell::new(false),
            client_size: Cell::new(None),
            failed: Cell::new(false),
            timer: Cell::new(0),
            contact: Cell::new(None),
            _com: com,
        });
        let handler: IDirectManipulationViewportEventHandler = GestureHandler {
            shared: host.shared.clone(),
        }
        .into();
        // SAFETY: create one full-client viewport, with no compositor
        // attachment. Do not enable native inertia: the framework's own
        // PanZoomEnd/velocity/physics handle it exactly once.
        unsafe {
            host.viewport.ActivateConfiguration(
                DIRECTMANIPULATION_CONFIGURATION_INTERACTION
                    | DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_X
                    | DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_Y
                    | DIRECTMANIPULATION_CONFIGURATION_SCALING,
            )?;
            host.viewport
                .SetViewportOptions(DIRECTMANIPULATION_VIEWPORT_OPTIONS_MANUALUPDATE)?;
            host.handler_cookie.set(Some(
                host.viewport.AddEventHandler(Some(com_hwnd), &handler)?,
            ));
            host.resize()?;
            host.manager.Activate(com_hwnd)?;
            host.attached.set(true);
            host.viewport.Enable()?;
            host.update.Update(None)?;
        }
        Ok(host)
    }

    fn resize(&self) -> windows::core::Result<()> {
        let Some(rect) = client_rect(self.hwnd) else {
            return Ok(());
        };
        let size = (rect.right - rect.left, rect.bottom - rect.top);
        if self.client_size.get() == Some(size) {
            return Ok(());
        }
        self.stop_interaction();
        // SAFETY: owned live viewport, synchronous borrowed rect.
        unsafe { self.viewport.SetViewportRect(&rect)? };
        self.client_size.set(Some(size));
        Ok(())
    }

    fn hit_test(&self, pointer: u32) {
        if self.failed.get() || !self.attached.get() || !is_touchpad(pointer) {
            return;
        }
        let Some((position, dpi)) = anchor(self.hwnd) else {
            return;
        };
        if self.timer.get() == 0 {
            // SAFETY: owned HWND, no callback or global timer. The timer ID
            // is unique among this window's Incular subclasses.
            let timer = unsafe { SetTimer(self.hwnd, SUBCLASS, TICK_MS, None) };
            if timer == 0 {
                self.fail();
                return;
            }
            self.timer.set(timer);
        }
        let armed = self
            .shared
            .state
            .lock()
            .ok()
            .is_some_and(|mut state| state.arm(position, dpi));
        // SAFETY: the native hit-test message's pointer is confirmed PT_TOUCHPAD.
        // SetContact can synchronously notify the state via COM, so no state
        // lock is held across this request.
        if unsafe { self.viewport.SetContact(pointer) }.is_err() {
            if armed {
                self.stop_interaction();
            }
            return;
        }
        self.contact.set(Some((pointer, Instant::now())));
        if armed {
            (self.shared.sink)(NativeTrackpadInput::StopInertia(position));
        }
    }

    fn tick(&self) {
        if !self.attached.get() || self.failed.get() || self.timer.get() == 0 {
            return;
        }
        // SAFETY: visibility of this HWND only. A parent can hide a popup
        // without delivering a separate WM_SHOWWINDOW.
        if unsafe { IsWindowVisible(self.hwnd) == 0 || IsIconic(self.hwnd) != 0 } {
            self.stop_interaction();
            return;
        }
        // SAFETY: manual-update manager is owned by this apartment. Its
        // callbacks enqueue data only, never re-enter retained UI state.
        let status = unsafe {
            self.update
                .Update(None)
                .and_then(|()| self.viewport.GetStatus())
        };
        let Ok(status) = status else {
            self.fail();
            return;
        };
        if matches!(
            status,
            DIRECTMANIPULATION_RUNNING | DIRECTMANIPULATION_INERTIA
        ) {
            return;
        }
        // A contact may be down but stationary before recognition. Poll
        // only while it is confirmed live (or during a short initial native
        // delivery grace period). This is not an idle animation timer.
        if self.contact.get().is_some_and(|(pointer, started)| {
            Instant::now().saturating_duration_since(started) < START_GRACE
                || pointer_in_contact(pointer)
        }) {
            return;
        }
        self.shared.finish();
        self.stop_timer();
        self.contact.set(None);
        // Reset the cumulative transform only while idle, with no armed
        // stream to receive the synthetic reset.
        // SAFETY: owns the viewport on its apartment and no lock is held.
        if unsafe { self.viewport.ReleaseAllContacts() }
            .and_then(|()| self.reset_transform())
            .is_err()
        {
            self.fail();
        }
    }

    fn reset_transform(&self) -> windows::core::Result<()> {
        let Some(rect) = client_rect(self.hwnd) else {
            return Ok(());
        };
        // SAFETY: valid local viewport rect, no animated reset.
        unsafe {
            self.viewport.ZoomToRect(
                rect.left as f32,
                rect.top as f32,
                rect.right as f32,
                rect.bottom as f32,
                false,
            )
        }
    }

    fn stop_timer(&self) {
        let id = self.timer.replace(0);
        if id != 0 {
            // SAFETY: timer belongs exclusively to this native window.
            unsafe {
                KillTimer(self.hwnd, id);
            }
        }
    }

    fn stop_interaction(&self) {
        self.shared.cancel();
        let was_interacting = self.contact.take().is_some() || self.timer.get() != 0;
        self.stop_timer();
        if self.attached.get() && was_interacting {
            // SAFETY: own viewport, no application locks held. Late callbacks
            // have no armed contact and cannot enqueue the cancelled stream.
            unsafe {
                let _ = self.viewport.ReleaseAllContacts();
                let _ = self.viewport.Stop();
            }
            if !self.retired.get() && self.reset_transform().is_err() {
                self.fail();
            }
        }
    }

    fn fail(&self) {
        if !self.failed.replace(true) {
            self.detach();
            (self.shared.sink)(NativeTrackpadInput::Unavailable);
        }
    }

    fn detach(&self) {
        if self.retired.replace(true) {
            return;
        }
        self.stop_interaction();
        // SAFETY: all interfaces and native handler registration are owned
        // by this apartment. Detach is idempotent, including partial startup.
        unsafe {
            if let Some(cookie) = self.handler_cookie.take() {
                let _ = self.viewport.RemoveEventHandler(cookie);
            }
            let _ = self.viewport.Disable();
            let _ = self.viewport.Abandon();
            if self.attached.replace(false) {
                let _ = self.manager.Deactivate(ComHwnd(self.hwnd as *mut _));
            }
        }
    }
}

impl Drop for Viewport {
    fn drop(&mut self) {
        self.detach();
    }
}

fn hwnd(window: &Window) -> Option<HWND> {
    match incular_desktop::winit_adapter::raw_window_handles(window).window {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

pub(crate) fn install(window: &Window, sink: NativeTrackpadSink) -> bool {
    let Some(window) = hwnd(window) else {
        return false;
    };
    // No duplicate registration if the platform was asked twice.
    let mut data = 0;
    // SAFETY: query an owned HWND on its event-loop thread.
    if unsafe { GetWindowSubclass(window, Some(procedure), SUBCLASS, &mut data) } != 0 {
        return true;
    }
    let Ok(host) = Viewport::create(window, sink) else {
        return false;
    };
    let raw = Rc::into_raw(host);
    // SAFETY: the subclass owns this strong reference until explicit removal
    // or WM_NCDESTROY, both on the same UI thread.
    if unsafe { SetWindowSubclass(window, Some(procedure), SUBCLASS, raw as usize) } == 0 {
        unsafe {
            drop(Rc::from_raw(raw));
        }
        return false;
    }
    true
}

pub(crate) fn uninstall(window: &Window) {
    let Some(window) = hwnd(window) else {
        return;
    };
    let mut data = 0;
    // SAFETY: query only our HWND-local subclass, then release precisely its
    // reference if present.
    if unsafe { GetWindowSubclass(window, Some(procedure), SUBCLASS, &mut data) } != 0 {
        remove(window, data);
    }
}

fn remove(window: HWND, data: usize) {
    // SAFETY: remove exactly the subclass registered with this raw Rc.
    if unsafe { RemoveWindowSubclass(window, Some(procedure), SUBCLASS) } != 0 {
        let host = unsafe { Rc::from_raw(data as *const Viewport) };
        host.detach();
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: a registered subclass holds a strong count; take another so
    // synchronous COM/Win32 reentrancy may remove the registration safely.
    let host = unsafe {
        let ptr = data as *const Viewport;
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let forward = || unsafe { DefSubclassProc(window, message, wparam, lparam) };
    match message {
        DM_POINTERHITTEST => host.hit_test((wparam & 0xffff) as u32),
        WM_TIMER if host.timer.get() == wparam && wparam != 0 => {
            host.tick();
            return 0;
        }
        WM_CANCELMODE | WM_KILLFOCUS => host.stop_interaction(),
        WM_SHOWWINDOW if wparam == 0 => host.stop_interaction(),
        WM_SIZE | WM_DPICHANGED => {
            if message == WM_DPICHANGED {
                host.stop_interaction();
            }
            let result = forward();
            if host.attached.get() && host.resize().is_err() {
                host.fail();
            }
            return result;
        }
        WM_NCDESTROY => remove(window, data),
        _ => {}
    }
    forward()
}

fn client_rect(hwnd: HWND) -> Option<ComRect> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: borrowed valid output and HWND.
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 || rect.right <= 0 || rect.bottom <= 0 {
        return None;
    }
    Some(ComRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

fn anchor(hwnd: HWND) -> Option<(Offset, f32)> {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: native cursor at hit test, translated into this window only.
    if unsafe { GetCursorPos(&mut point) } == 0 || unsafe { ScreenToClient(hwnd, &mut point) } == 0
    {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return None;
    }
    let scale = dpi as f32 / 96.;
    Some((
        Offset::new(point.x as f32 / scale, point.y as f32 / scale),
        scale,
    ))
}

fn is_touchpad(pointer: u32) -> bool {
    let mut kind = 0;
    // SAFETY: the pointer ID comes from an owned window DM_POINTERHITTEST.
    unsafe { GetPointerType(pointer, &mut kind) != 0 && kind == PT_TOUCHPAD }
}

fn pointer_in_contact(pointer: u32) -> bool {
    let mut info = MaybeUninit::<POINTER_INFO>::uninit();
    // SAFETY: only a successful call initializes the result for this native
    // pointer ID. No raw-device input is requested.
    unsafe {
        GetPointerInfo(pointer, info.as_mut_ptr()) != 0
            && info.assume_init().pointerFlags & POINTER_FLAG_INCONTACT != 0
    }
}
